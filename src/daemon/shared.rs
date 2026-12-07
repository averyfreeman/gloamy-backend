//! Shared daemon startup and owner control socket.

use super::control::ControlServer;
use crate::{
    config::Config,
    gateway,
    security::{employee_sessions::EmployeeSessions, owner_access::OwnerAccess},
};
use anyhow::{Context, Result};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tokio::{net::TcpListener, sync::watch};

pub async fn run(config: Config, host: String, port: u16) -> Result<()> {
    let host = if host == "localhost" {
        IpAddr::from([127, 0, 0, 1])
    } else {
        host.parse::<IpAddr>()
            .context("shared gateway requires a loopback IP address")?
    };
    anyhow::ensure!(
        host.is_loopback(),
        "shared gateway must bind to loopback behind a TLS reverse proxy"
    );
    let config_dir = config
        .config_path
        .parent()
        .context("missing shared gateway config directory")?;
    let sessions = Arc::new(EmployeeSessions::open(config_dir)?);
    let owner_access = Arc::new(OwnerAccess::new());
    let listener = TcpListener::bind(SocketAddr::new(host, port))
        .await
        .context("bind shared gateway")?;
    let addr = listener.local_addr()?;
    let (_gateway_addr, gateway_rx) = watch::channel(Some(addr));
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let control = ControlServer::start_shared(
        config_dir,
        sessions.clone(),
        owner_access.clone(),
        gateway_rx,
        shutdown_tx,
    )
    .await?;

    println!("Gloamy shared gateway listening on http://{addr}");
    let result = axum::serve(
        listener,
        gateway::shared::router(sessions, owner_access, config),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = shutdown_rx.wait_for(|requested| *requested) => {}
        }
    })
    .await;
    control.stop().await;
    result.context("serve shared gateway")
}
