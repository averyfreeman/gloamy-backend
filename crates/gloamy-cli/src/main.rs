//! Thin remote CLI controller (`gloamy-cli`) for `gloamyd` over HTTP/WebSocket.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use futures_util::{SinkExt, StreamExt};
use gloamy_protocol::{
    ChatRequest, ChatResponse, ClientConfig, CronAddRequest, DEFAULT_GATEWAY_URL, LoginRequest,
    LoginResponse, MemoryStoreRequest, PairResponse, WsClientFrame, WsServerFrame,
};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::time::Duration;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

#[derive(Parser, Debug)]
#[command(name = "gloamy")]
#[command(version)]
#[command(about = "Thin remote CLI controller for gloamyd (no local daemon required).")]
struct Cli {
    /// Base URL of the running gloamyd gateway (overrides ~/.gloamy/client.toml & GLOAMY_URL)
    #[arg(long, env = "GLOAMY_URL", global = true)]
    url: Option<String>,

    /// Bearer token for authenticating with gloamyd (overrides ~/.gloamy/client.toml & GLOAMY_TOKEN)
    #[arg(long, env = "GLOAMY_TOKEN", global = true)]
    token: Option<String>,

    /// Client connection profile (defaults to ~/.gloamy/client.toml).
    #[arg(long, global = true)]
    client_config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Pair with a running gloamyd instance and save the session token to ~/.gloamy/client.toml
    Pair {
        /// 6-digit pairing code shown by gloamyd
        #[arg(short, long)]
        code: String,
        /// Client identifier saved on the session
        #[arg(long, default_value = "gloamy-cli")]
        client: String,
        /// Optional token TTL in seconds (uses /api/auth/login when set)
        #[arg(long)]
        ttl_secs: Option<u64>,
    },
    /// Exchange a pairing code for a bounded gateway session.
    Login {
        #[arg(short, long, env = "GLOAMY_PAIRING_CODE", hide_env_values = true)]
        code: String,
        #[arg(long, default_value = "cli")]
        client: String,
        #[arg(long)]
        ttl_secs: Option<u64>,
    },
    /// Revoke the current gateway session and clear the saved client token.
    Logout,
    /// Show remote daemon health and status
    Status,
    /// Chat with the remote daemon over its HTTP API
    Agent {
        /// Single message to send (omit for interactive REPL)
        #[arg(short, long)]
        message: Option<String>,
        /// Resume an existing conversation.
        #[arg(long)]
        thread_id: Option<String>,
        /// Use the legacy local gateway's WebSocket stream instead.
        #[arg(long, conflicts_with = "thread_id")]
        stream: bool,
    },
    /// View remote conversation history
    History,
    /// View a specific session thread
    Session { thread_id: String },
    /// Show remote cost summary
    Cost,
    /// Manage remote memory entries
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    /// Manage remote cron jobs
    Cron {
        #[command(subcommand)]
        action: CronAction,
    },
    /// Inspect or replace the daemon's configuration
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
}

#[derive(Subcommand, Debug)]
enum MemoryAction {
    List {
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        category: Option<String>,
    },
    Set {
        key: String,
        content: String,
        #[arg(long)]
        category: Option<String>,
    },
    Delete {
        key: String,
    },
}

#[derive(Subcommand, Debug)]
enum CronAction {
    List,
    Add {
        schedule: String,
        command: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        tz: Option<String>,
    },
    Delete {
        id: String,
    },
}

#[derive(Subcommand, Debug)]
enum ConfigAction {
    Get,
    /// Replace configuration with TOML from a file, or from stdin when FILE is '-'.
    Set {
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
    },
}

fn resolve_connection(cli: &Cli, config: &ClientConfig) -> (String, Option<String>) {
    let configured_url = config.base_url.trim_end_matches('/');
    let configured_url = if configured_url.is_empty() {
        DEFAULT_GATEWAY_URL
    } else {
        configured_url
    };
    let base_url = cli
        .url
        .as_deref()
        .unwrap_or(configured_url)
        .trim_end_matches('/');
    let base_url = if base_url.is_empty() {
        DEFAULT_GATEWAY_URL
    } else {
        base_url
    };
    let token = cli.token.clone().or_else(|| {
        if base_url == configured_url {
            config.token.clone()
        } else {
            None
        }
    });
    (base_url.to_owned(), token)
}

async fn login_with_code(
    http: &reqwest::Client,
    base_url: &str,
    code: &str,
    client: &str,
    ttl_secs: Option<u64>,
) -> Result<LoginResponse> {
    http.post(format!("{base_url}/api/auth/login"))
        .timeout(Duration::from_secs(15))
        .header("X-Pairing-Code", code.trim())
        .json(&LoginRequest {
            client: Some(client.to_owned()),
            ttl_secs,
        })
        .send()
        .await
        .context("could not reach the gateway for login")?
        .error_for_status()
        .context("gateway login failed")?
        .json()
        .await
        .context("invalid gateway login response")
}

fn authed(req: reqwest::RequestBuilder, token: Option<&str>) -> reqwest::RequestBuilder {
    if let Some(t) = token {
        req.bearer_auth(t)
    } else {
        req
    }
}

async fn run_ws_turn(base_url: &str, token: Option<&str>, prompt: &str) -> Result<String> {
    let ws_base = if let Some(rest) = base_url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base_url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base_url.to_string()
    };
    let mut request = format!("{ws_base}/ws/chat").into_client_request()?;
    if let Some(token) = token {
        request.headers_mut().insert(
            "Authorization",
            format!("Bearer {token}")
                .parse()
                .context("invalid gateway bearer token")?,
        );
    }
    let (mut ws, _) = tokio_tungstenite::connect_async(request)
        .await
        .context("websocket connect failed")?;
    let payload = serde_json::to_string(&WsClientFrame::Message {
        content: prompt.to_string(),
    })?;
    ws.send(Message::Text(payload.into())).await?;

    let mut streamed = String::new();
    while let Some(msg) = ws.next().await {
        let msg = msg?;
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        if let Ok(frame) = serde_json::from_str::<WsServerFrame>(&text) {
            match frame {
                WsServerFrame::Chunk { content } => {
                    print!("{content}");
                    let _ = io::stdout().flush();
                    streamed.push_str(&content);
                }
                WsServerFrame::Done { full_response } => {
                    if streamed.is_empty()
                        && let Some(full) = full_response
                    {
                        println!("{full}");
                        return Ok(full);
                    }
                    if !streamed.is_empty() {
                        println!();
                    }
                    return Ok(streamed);
                }
                WsServerFrame::Error { message } => bail!("{message}"),
                WsServerFrame::ToolCall { .. } | WsServerFrame::ToolResult { .. } => {}
            }
        }
    }
    bail!("WebSocket closed before the chat turn completed")
}

async fn send_chat(
    http: &reqwest::Client,
    base_url: &str,
    token: Option<&str>,
    prompt: &str,
    thread_id: Option<String>,
) -> Result<Option<String>> {
    let resp = authed(http.post(format!("{base_url}/api/chat")), token)
        .json(&ChatRequest {
            message: prompt.to_string(),
            thread_id,
        })
        .send()
        .await?
        .error_for_status()?
        .json::<ChatResponse>()
        .await?;
    let text = resp.response.or(resp.reply).unwrap_or_default();
    println!("{text}");
    Ok(resp.thread_id)
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config_path = cli
        .client_config
        .clone()
        .or_else(ClientConfig::default_path);
    let mut config = match &config_path {
        Some(path) => ClientConfig::load_from(path).map_err(anyhow::Error::msg)?,
        None => ClientConfig::default(),
    };
    let (base_url, token) = resolve_connection(&cli, &config);
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()?;

    match cli.command {
        Commands::Pair {
            code,
            client,
            ttl_secs,
        } => {
            let saved_token = if ttl_secs.is_some() {
                login_with_code(&http, &base_url, &code, &client, ttl_secs)
                    .await?
                    .token
            } else {
                let res = http
                    .post(format!("{base_url}/pair"))
                    .header("X-Pairing-Code", code.trim())
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<PairResponse>()
                    .await?;
                res.token.context("server did not return a pairing token")?
            };

            if let Some(path) = &config_path {
                ClientConfig {
                    base_url: base_url.clone(),
                    token: Some(saved_token),
                    client_name: Some(client),
                }
                .save_to(path)
                .map_err(anyhow::Error::msg)?;
                println!(
                    "Paired with {base_url} and saved credentials to {}",
                    path.display()
                );
            } else {
                println!("Paired with {base_url}");
            }
        }
        Commands::Login {
            code,
            client,
            ttl_secs,
        } => {
            let path = config_path
                .as_deref()
                .context("no client configuration path available")?;
            let session = login_with_code(&http, &base_url, &code, &client, ttl_secs).await?;
            config = ClientConfig {
                base_url: base_url.clone(),
                token: Some(session.token),
                client_name: Some(client),
            };
            config.save_to(path).map_err(anyhow::Error::msg)?;
            println!("Logged in to {base_url}");
        }
        Commands::Logout => {
            let token = token
                .as_deref()
                .context("no gateway session is configured")?;
            let response: serde_json::Value = http
                .post(format!("{base_url}/api/auth/logout"))
                .timeout(Duration::from_secs(15))
                .bearer_auth(token)
                .send()
                .await
                .context("could not reach the gateway for logout")?
                .error_for_status()
                .context("gateway logout failed")?
                .json()
                .await
                .context("invalid gateway logout response")?;
            anyhow::ensure!(
                response["logged_out"] == true,
                "gateway did not confirm logout"
            );
            if let Some(path) = config_path.as_deref().filter(|_| {
                config.base_url.trim_end_matches('/') == base_url
                    && config.token.as_deref() == Some(token)
            }) {
                config.token = None;
                config.save_to(path).map_err(anyhow::Error::msg)?;
            }
            println!("Logged out of {base_url}");
        }
        Commands::Status => {
            let val: serde_json::Value =
                authed(http.get(format!("{base_url}/api/status")), token.as_deref())
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Agent {
            message,
            mut thread_id,
            stream,
        } => {
            if let Some(msg) = message {
                if stream {
                    run_ws_turn(&base_url, token.as_deref(), &msg).await?;
                } else if let Some(id) =
                    send_chat(&http, &base_url, token.as_deref(), &msg, thread_id).await?
                {
                    eprintln!("Thread: {id}");
                }
            } else {
                println!("gloamy interactive mode ({base_url}). Type /quit to exit.");
                let mut line = String::new();
                loop {
                    print!("> ");
                    let _ = io::stdout().flush();
                    line.clear();
                    if io::stdin().read_line(&mut line)? == 0 {
                        break;
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if matches!(trimmed, "/quit" | "/exit") {
                        break;
                    }
                    if stream {
                        run_ws_turn(&base_url, token.as_deref(), trimmed).await?;
                    } else {
                        let returned = send_chat(
                            &http,
                            &base_url,
                            token.as_deref(),
                            trimmed,
                            thread_id.clone(),
                        )
                        .await?;
                        thread_id = returned.or(thread_id);
                    }
                }
            }
        }
        Commands::History => {
            let val: serde_json::Value = authed(
                http.get(format!("{base_url}/api/history")),
                token.as_deref(),
            )
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Session { thread_id } => {
            let val: serde_json::Value = authed(
                http.get(format!("{base_url}/api/session/{thread_id}")),
                token.as_deref(),
            )
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Cost => {
            let val: serde_json::Value =
                authed(http.get(format!("{base_url}/api/cost")), token.as_deref())
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Memory { action } => match action {
            MemoryAction::List { query, category } => {
                let mut req = authed(http.get(format!("{base_url}/api/memory")), token.as_deref());
                if let Some(q) = query {
                    req = req.query(&[("query", q)]);
                }
                if let Some(c) = category {
                    req = req.query(&[("category", c)]);
                }
                let val: serde_json::Value = req.send().await?.error_for_status()?.json().await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
            MemoryAction::Set {
                key,
                content,
                category,
            } => {
                let val: serde_json::Value = authed(
                    http.post(format!("{base_url}/api/memory")),
                    token.as_deref(),
                )
                .json(&MemoryStoreRequest {
                    key,
                    content,
                    category,
                })
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
            MemoryAction::Delete { key } => {
                authed(
                    http.delete(format!("{base_url}/api/memory/{key}")),
                    token.as_deref(),
                )
                .send()
                .await?
                .error_for_status()?;
                println!("Deleted memory key: {key}");
            }
        },
        Commands::Cron { action } => match action {
            CronAction::List => {
                let val: serde_json::Value =
                    authed(http.get(format!("{base_url}/api/cron")), token.as_deref())
                        .send()
                        .await?
                        .error_for_status()?
                        .json()
                        .await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
            CronAction::Add {
                schedule,
                command,
                name,
                tz,
            } => {
                let val: serde_json::Value =
                    authed(http.post(format!("{base_url}/api/cron")), token.as_deref())
                        .json(&CronAddRequest {
                            name,
                            schedule,
                            command,
                            tz,
                        })
                        .send()
                        .await?
                        .error_for_status()?
                        .json()
                        .await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
            CronAction::Delete { id } => {
                authed(
                    http.delete(format!("{base_url}/api/cron/{id}")),
                    token.as_deref(),
                )
                .send()
                .await?
                .error_for_status()?;
                println!("Deleted cron job: {id}");
            }
        },
        Commands::Config { action } => match action {
            ConfigAction::Get => {
                let val: serde_json::Value =
                    authed(http.get(format!("{base_url}/api/config")), token.as_deref())
                        .send()
                        .await?
                        .error_for_status()?
                        .json()
                        .await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
            ConfigAction::Set { file } => {
                let body = if file.as_os_str() == "-" {
                    let mut content = String::new();
                    io::stdin()
                        .read_to_string(&mut content)
                        .context("read TOML from stdin")?;
                    content
                } else {
                    std::fs::read_to_string(&file)
                        .with_context(|| format!("read TOML from {}", file.display()))?
                };
                let val: serde_json::Value = authed(
                    http.put(format!("{base_url}/api/config"))
                        .header(reqwest::header::CONTENT_TYPE, "text/plain; charset=utf-8")
                        .body(body),
                    token.as_deref(),
                )
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
        },
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_set_accepts_a_toml_file() {
        Cli::try_parse_from(["gloamy", "config", "set", "--file", "fixture.toml"])
            .expect("replacement TOML must come from an explicit file or stdin");
    }

    #[test]
    fn exposes_bounded_gateway_login_and_logout() {
        Cli::try_parse_from(["gloamy", "login", "--code", "123456"])
            .expect("login must use the bounded gateway session handshake");
        Cli::try_parse_from(["gloamy", "logout"])
            .expect("logout must revoke the active gateway session");
    }
}
