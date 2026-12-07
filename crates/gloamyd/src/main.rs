//! Headless daemon entrypoint (`gloamyd`) for Gloamy.

use anyhow::Result;
use clap::{Parser, Subcommand};
use gloamy::{
    ChannelCommands, Config, CronCommands, ServiceCommands, daemon::control::ControlRequest,
    environment,
};
use tracing_subscriber::{EnvFilter, fmt};

#[derive(Parser, Debug)]
#[command(name = "gloamyd")]
#[command(version)]
#[command(about = "Gloamy headless daemon (gateway, channels, cron, and OS service manager).")]
struct DaemonCli {
    #[arg(long, global = true)]
    config_dir: Option<String>,

    #[arg(short = 'v', long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: DaemonCommands,
}

#[derive(Subcommand, Debug)]
enum DaemonCommands {
    /// Start the HTTP/WebSocket gateway server
    Gateway {
        #[arg(long)]
        host: Option<String>,
        #[arg(short, long)]
        port: Option<u16>,
    },
    /// Start the full autonomous runtime (gateway + channels + heartbeat + scheduler)
    Daemon {
        #[arg(long)]
        host: Option<String>,
        #[arg(short, long)]
        port: Option<u16>,
        /// Allow the desktop host to manage this daemon's lifecycle.
        #[arg(long, conflicts_with = "shared")]
        desktop_managed: bool,
        /// Start the shared employee enrollment API behind a TLS reverse proxy.
        #[arg(long)]
        shared: bool,
    },
    /// Issue a host-approved invitation for a new employee or another device.
    Invite {
        #[arg(long)]
        employee_id: Option<String>,
    },
    /// Revoke an employee and all their device sessions.
    RevokeEmployee { employee_id: String },
    /// Issue a short-lived owner code for provider settings in a shared daemon.
    OwnerCode,
    /// Manage channels (Telegram, Discord, Slack, etc.)
    Channel {
        #[command(subcommand)]
        channel_command: ChannelCommands,
    },
    /// Configure and manage scheduled tasks
    Cron {
        #[command(subcommand)]
        cron_command: CronCommands,
    },
    /// Manage OS background service (systemd / OpenRC / launchd)
    Service {
        #[arg(long, default_value = "auto")]
        service_init: String,
        #[command(subcommand)]
        service_command: ServiceCommands,
    },
    /// Run diagnostics on daemon config and runtime
    Doctor,
    /// Print desktop sidecar connection settings JSON
    DesktopInfo,
    /// Print Gateway OpenAPI 3.1.0 specification JSON
    Openapi,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = DaemonCli::parse();

    let default_level = if cli.verbose
        || matches!(
            cli.command,
            DaemonCommands::Gateway { .. }
                | DaemonCommands::Daemon { .. }
                | DaemonCommands::Channel { .. }
                | DaemonCommands::Service { .. }
        ) {
        "info"
    } else {
        "error"
    };

    let subscriber = fmt::Subscriber::builder()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level)),
        )
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);

    if let Some(dir) = &cli.config_dir {
        let dir = dir.trim();
        anyhow::ensure!(!dir.is_empty(), "--config-dir cannot be empty");
        environment::set_config_dir_override(Some(std::ffi::OsStr::new(dir)));
    }

    if matches!(cli.command, DaemonCommands::Openapi) {
        println!(
            "{}",
            serde_json::to_string_pretty(&gloamy::gateway::openapi::openapi_document())?
        );
        return Ok(());
    }

    let config = Config::load_or_init().await?;

    match cli.command {
        DaemonCommands::Gateway { host, port } => {
            let host = host.unwrap_or_else(|| config.gateway.host.clone());
            let port = port.unwrap_or(config.gateway.port);
            gloamy::gateway::run_gateway(&host, port, config).await
        }
        DaemonCommands::Daemon {
            host,
            port,
            desktop_managed,
            shared,
        } => {
            let host = host.unwrap_or_else(|| config.gateway.host.clone());
            let port = port.unwrap_or(config.gateway.port);
            if shared {
                gloamy::daemon::shared::run(config, host, port).await
            } else {
                gloamy::daemon::run(config, host, port, desktop_managed).await
            }
        }
        DaemonCommands::Invite { employee_id } => {
            employee_control(&config, ControlRequest::CreateInvitation { employee_id }).await
        }
        DaemonCommands::RevokeEmployee { employee_id } => {
            employee_control(&config, ControlRequest::RevokeEmployee { employee_id }).await
        }
        DaemonCommands::OwnerCode => owner_code(&config).await,
        DaemonCommands::Channel { channel_command } => {
            gloamy::channels::handle_command(channel_command, &config).await
        }
        DaemonCommands::Cron { cron_command } => {
            gloamy::cron::handle_command(cron_command, &config)
        }
        DaemonCommands::Service {
            service_init,
            service_command,
        } => {
            let init_sys = service_init.parse()?;
            gloamy::service::handle_command(&service_command, &config, init_sys)
        }
        DaemonCommands::Doctor => gloamy::doctor::run(&config),
        DaemonCommands::DesktopInfo => {
            let payload = serde_json::json!({
                "gateway_host": config.gateway.host,
                "gateway_port": config.gateway.port,
            });
            println!("{}", serde_json::to_string(&payload)?);
            Ok(())
        }
        DaemonCommands::Openapi => unreachable!(),
    }
}

async fn employee_control(config: &Config, request: ControlRequest) -> Result<()> {
    use anyhow::Context as _;
    let directory = config
        .config_path
        .parent()
        .context("missing shared gateway config directory")?;
    let response = gloamy::daemon::control::request_shared(directory, request).await?;
    if !response.ok {
        anyhow::bail!(
            "{}",
            response
                .error
                .as_deref()
                .unwrap_or("employee control request failed")
        );
    }
    println!("{}", serde_json::to_string(&response)?);
    Ok(())
}

async fn owner_code(config: &Config) -> Result<()> {
    use anyhow::Context as _;
    let directory = config
        .config_path
        .parent()
        .context("missing shared gateway config directory")?;
    let response =
        gloamy::daemon::control::request_shared(directory, ControlRequest::IssueOwnerCode).await?;
    if !response.ok {
        anyhow::bail!(
            "{}",
            response
                .error
                .unwrap_or_else(|| "failed to issue owner code".to_owned())
        );
    }
    let code = response
        .code
        .context("daemon did not return an owner code")?;
    let expires_at = response.expires_at.unwrap_or_else(|| "soon".to_owned());
    println!(
        "Owner code: {code}\nExpires at: {expires_at}\nPaste this code into the Gloamy OpenAI settings screen."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_launcher_can_start_the_daemon_with_its_existing_arguments() {
        let cli = DaemonCli::try_parse_from(["gloamyd", "daemon", "--desktop-managed"])
            .expect("the packaged desktop launcher uses --desktop-managed");
        assert!(matches!(
            cli.command,
            DaemonCommands::Daemon {
                host: None,
                port: None,
                desktop_managed: true,
                shared: false
            },
        ));
    }

    #[test]
    fn host_owner_code_command_is_available_for_shared_settings() {
        let cli = DaemonCli::try_parse_from(["gloamyd", "owner-code"]).unwrap();
        assert!(matches!(cli.command, DaemonCommands::OwnerCode));
    }
}
