//! Headless daemon entrypoint (`gloamyd`) for Gloamy.

use anyhow::Result;
use clap::{Parser, Subcommand};
use gloamy::{ChannelCommands, Config, CronCommands, ServiceCommands};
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
        #[arg(short, long, default_value = "127.0.0.1")]
        host: String,
        #[arg(short, long, default_value_t = 42617)]
        port: u16,
    },
    /// Start the full autonomous runtime (gateway + channels + heartbeat + scheduler)
    Daemon {
        #[arg(short, long, default_value = "127.0.0.1")]
        host: String,
        #[arg(short, long, default_value_t = 42617)]
        port: u16,
    },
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
        // SAFETY: invoked once at startup before spawning worker threads that mutate env.
        unsafe {
            std::env::set_var("GLOAMY_CONFIG_DIR", dir);
        }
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
            gloamy::gateway::run_gateway(&host, port, config).await
        }
        DaemonCommands::Daemon { host, port } => gloamy::daemon::run(config, host, port, false).await,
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
