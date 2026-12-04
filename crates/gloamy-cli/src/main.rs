//! Thin remote CLI controller (`gloamy-cli`) for `gloamyd` over HTTP/WebSocket.

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use futures_util::{SinkExt, StreamExt};
use gloamy_protocol::{
    ChatRequest, ChatResponse, ClientConfig, CronAddRequest, DEFAULT_GATEWAY_URL, LoginRequest,
    LoginResponse, MemoryStoreRequest, PairResponse, WsClientFrame, WsServerFrame,
};
use std::io::{self, Write};
use tokio_tungstenite::tungstenite::Message;

#[derive(Parser, Debug)]
#[command(name = "gloamy-cli")]
#[command(version)]
#[command(about = "Thin remote CLI controller for gloamyd (no local daemon required).")]
struct Cli {
    /// Base URL of the running gloamyd gateway (overrides ~/.gloamy/client.toml & GLOAMY_URL)
    #[arg(long, env = "GLOAMY_URL", global = true)]
    url: Option<String>,

    /// Bearer token for authenticating with gloamyd (overrides ~/.gloamy/client.toml & GLOAMY_TOKEN)
    #[arg(long, env = "GLOAMY_TOKEN", global = true)]
    token: Option<String>,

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
    /// Show remote daemon health and status
    Status,
    /// Chat with the remote daemon (/ws/chat with POST /api/chat fallback)
    Agent {
        /// Single message to send (omit for interactive REPL)
        #[arg(short, long)]
        message: Option<String>,
        /// Optional thread_id for HTTP fallback
        #[arg(long)]
        thread_id: Option<String>,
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
    /// Inspect or update remote config JSON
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
    Set { json: String },
}

fn resolve_connection(cli: &Cli) -> Result<(String, Option<String>)> {
    let cfg = match ClientConfig::default_path() {
        Some(p) => ClientConfig::load_from(&p).unwrap_or_default(),
        None => ClientConfig::default(),
    };
    let base_url = cli
        .url
        .clone()
        .unwrap_or(cfg.base_url)
        .trim_end_matches('/')
        .to_string();
    let token = cli.token.clone().or(cfg.token);
    Ok((if base_url.is_empty() { DEFAULT_GATEWAY_URL.to_string() } else { base_url }, token))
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
    let url = match token {
        Some(t) => format!("{ws_base}/ws/chat?token={t}"),
        None => format!("{ws_base}/ws/chat"),
    };

    let (mut ws, _) = tokio_tungstenite::connect_async(&url)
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
                    if streamed.is_empty() {
                        if let Some(full) = full_response {
                            println!("{full}");
                            return Ok(full);
                        }
                    } else {
                        println!();
                    }
                    return Ok(streamed);
                }
                WsServerFrame::Error { message } => bail!("{message}"),
                WsServerFrame::ToolCall { .. } | WsServerFrame::ToolResult { .. } => {}
            }
        }
    }
    Ok(streamed)
}

async fn send_chat(
    http: &reqwest::Client,
    base_url: &str,
    token: Option<&str>,
    prompt: &str,
    thread_id: Option<String>,
) -> Result<()> {
    if thread_id.is_none() && run_ws_turn(base_url, token, prompt).await.is_ok() {
        return Ok(());
    }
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
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let (base_url, token) = resolve_connection(&cli)?;
    let http = reqwest::Client::new();

    match cli.command {
        Commands::Pair {
            code,
            client,
            ttl_secs,
        } => {
            let saved_token = if ttl_secs.is_some() {
                let res = http
                    .post(format!("{base_url}/api/auth/login"))
                    .header("X-Pairing-Code", code.trim())
                    .json(&LoginRequest {
                        client: Some(client.clone()),
                        ttl_secs,
                    })
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<LoginResponse>()
                    .await?;
                res.token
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

            if let Some(path) = ClientConfig::default_path() {
                ClientConfig {
                    base_url: base_url.clone(),
                    token: Some(saved_token),
                    client_name: Some(client),
                }
                .save_to(&path)
                .map_err(anyhow::Error::msg)?;
                println!("Paired with {base_url} and saved credentials to {}", path.display());
            } else {
                println!("Paired with {base_url}");
            }
        }
        Commands::Status => {
            let val: serde_json::Value = authed(http.get(format!("{base_url}/api/status")), token.as_deref())
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Agent { message, thread_id } => {
            if let Some(msg) = message {
                send_chat(&http, &base_url, token.as_deref(), &msg, thread_id).await?;
            } else {
                println!("gloamy-cli interactive mode ({base_url}). Type /quit to exit.");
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
                    send_chat(&http, &base_url, token.as_deref(), trimmed, thread_id.clone()).await?;
                }
            }
        }
        Commands::History => {
            let val: serde_json::Value = authed(http.get(format!("{base_url}/api/history")), token.as_deref())
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Session { thread_id } => {
            let val: serde_json::Value =
                authed(http.get(format!("{base_url}/api/session/{thread_id}")), token.as_deref())
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
            println!("{}", serde_json::to_string_pretty(&val)?);
        }
        Commands::Cost => {
            let val: serde_json::Value = authed(http.get(format!("{base_url}/api/cost")), token.as_deref())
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
                let val: serde_json::Value = authed(http.post(format!("{base_url}/api/memory")), token.as_deref())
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
                authed(http.delete(format!("{base_url}/api/memory/{key}")), token.as_deref())
                    .send()
                    .await?
                    .error_for_status()?;
                println!("Deleted memory key: {key}");
            }
        },
        Commands::Cron { action } => match action {
            CronAction::List => {
                let val: serde_json::Value = authed(http.get(format!("{base_url}/api/cron")), token.as_deref())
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
                let val: serde_json::Value = authed(http.post(format!("{base_url}/api/cron")), token.as_deref())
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
                authed(http.delete(format!("{base_url}/api/cron/{id}")), token.as_deref())
                    .send()
                    .await?
                    .error_for_status()?;
                println!("Deleted cron job: {id}");
            }
        },
        Commands::Config { action } => match action {
            ConfigAction::Get => {
                let val: serde_json::Value = authed(http.get(format!("{base_url}/api/config")), token.as_deref())
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                println!("{}", serde_json::to_string_pretty(&val)?);
            }
            ConfigAction::Set { json } => {
                let body: serde_json::Value = serde_json::from_str(&json)?;
                let val: serde_json::Value = authed(http.put(format!("{base_url}/api/config")), token.as_deref())
                    .json(&body)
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
