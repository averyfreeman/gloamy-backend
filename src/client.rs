//! Zero-boilerplate remote CLI client for a running Gloamy Gateway.
//!
//! Stores session credentials in `~/.gloamy/session.json` (`0600`) after
//! `gloamy login` so subsequent `gloamy ask` / `gloamy logout` calls need no
//! repeated `--url` or `--token` flags.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const DEFAULT_GATEWAY_URL: &str = "http://127.0.0.1:42617";

#[derive(Debug, Serialize, Deserialize)]
struct SavedSession {
    base_url: String,
    token: String,
    expires_at: Option<String>,
}

fn session_path() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("GLOAMY_CONFIG_DIR") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed).join("session.json"));
        }
    }
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .context("HOME environment variable is not set")?;
    Ok(home.join(".gloamy").join("session.json"))
}

fn normalize_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

/// Authenticate once against a running Gloamy Gateway and persist the session token.
pub async fn login(
    url: Option<String>,
    code: Option<String>,
    token: Option<String>,
    ttl_secs: Option<u64>,
) -> Result<()> {
    let base_url = normalize_base_url(url.as_deref().unwrap_or(DEFAULT_GATEWAY_URL));
    let client = reqwest::Client::new();
    let mut req = client
        .post(format!("{base_url}/api/auth/login"))
        .json(&serde_json::json!({
            "client": "cli",
            "ttl_secs": ttl_secs,
        }));

    if let Some(code) = code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        req = req.header("X-Pairing-Code", code);
    }
    if let Some(token) = token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        req = req.bearer_auth(token);
    }

    let resp = req
        .send()
        .await
        .with_context(|| format!("Failed to reach Gloamy gateway at {base_url}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("Login failed ({status}): {text}");
    }

    let payload: serde_json::Value = resp.json().await.context("Invalid login response JSON")?;
    let session_token = payload["token"]
        .as_str()
        .context("Login response missing session token")?
        .to_string();
    let expires_at = payload["expires_at"].as_str().map(str::to_string);

    let path = session_path()?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let saved = SavedSession {
        base_url: base_url.clone(),
        token: session_token,
        expires_at: expires_at.clone(),
    };
    tokio::fs::write(&path, serde_json::to_vec_pretty(&saved)?).await?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }

    println!(
        "Logged in to {base_url} (expires: {}). Session saved to {}",
        expires_at.as_deref().unwrap_or("unknown"),
        path.display()
    );
    Ok(())
}

/// Send a prompt to the logged-in Gloamy Gateway with minimal boilerplate.
pub async fn ask(
    prompt_parts: Vec<String>,
    url: Option<String>,
    model: Option<String>,
    thread_id: Option<String>,
) -> Result<()> {
    let prompt = prompt_parts.join(" ").trim().to_string();
    if prompt.is_empty() {
        bail!("Prompt cannot be empty. Example: gloamy ask \"Summarize system health\"");
    }

    let path = session_path()?;
    let saved: Option<SavedSession> = if path.exists() {
        let raw = tokio::fs::read(&path).await?;
        serde_json::from_slice(&raw).ok()
    } else {
        None
    };

    let base_url = url
        .as_deref()
        .map(normalize_base_url)
        .or_else(|| saved.as_ref().map(|s| s.base_url.clone()))
        .unwrap_or_else(|| DEFAULT_GATEWAY_URL.to_string());

    let client = reqwest::Client::new();
    let mut req = client
        .post(format!("{base_url}/api/chat"))
        .json(&serde_json::json!({
            "message": prompt,
            "model": model,
            "thread_id": thread_id,
        }));

    if let Some(s) = saved.as_ref() {
        req = req.bearer_auth(&s.token);
    }

    let resp = req
        .send()
        .await
        .with_context(|| format!("Failed to reach Gloamy gateway at {base_url}"))?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        bail!(
            "Session unauthorized or expired. Run `gloamy login {base_url} --code <6-digit>` first."
        );
    }
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("Gateway returned {status}: {text}");
    }

    let body: serde_json::Value = resp.json().await.context("Invalid chat response JSON")?;
    if let Some(reply) = body["response"].as_str() {
        println!("{reply}");
    } else {
        println!("{}", serde_json::to_string_pretty(&body)?);
    }
    Ok(())
}

/// Revoke the saved remote session and delete `~/.gloamy/session.json`.
pub async fn logout() -> Result<()> {
    let path = session_path()?;
    if !path.exists() {
        println!("No active CLI session found.");
        return Ok(());
    }
    let raw = tokio::fs::read(&path).await?;
    if let Ok(saved) = serde_json::from_slice::<SavedSession>(&raw) {
        let client = reqwest::Client::new();
        let _ = client
            .post(format!("{}/api/auth/logout", saved.base_url))
            .bearer_auth(&saved.token)
            .send()
            .await;
    }
    tokio::fs::remove_file(&path).await?;
    println!("Logged out and removed {}", path.display());
    Ok(())
}
