//! Narrow OpenAI API credential operations shared by local and shared gateways.

use crate::config::Config;
use parking_lot::Mutex;
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct CredentialStatus {
    pub(crate) configured: bool,
    pub(crate) source: &'static str,
}

pub(crate) fn status(config: &Config) -> CredentialStatus {
    let source = if config
        .api_key
        .as_deref()
        .is_some_and(|key| !key.trim().is_empty())
    {
        "config"
    } else if ["OPENAI_API_KEY", "GLOAMY_API_KEY", "API_KEY"]
        .into_iter()
        .filter_map(|name| crate::environment::var(name).ok())
        .any(|key| !key.trim().is_empty())
    {
        "environment"
    } else {
        "none"
    };
    CredentialStatus {
        configured: source != "none",
        source,
    }
}

pub(crate) async fn set_key(
    config: &Mutex<Config>,
    update_lock: &tokio::sync::Mutex<()>,
    api_key: Option<String>,
) -> anyhow::Result<(CredentialStatus, bool)> {
    let _update = update_lock.lock().await;
    let current = config.lock().clone();
    let api_key = api_key.map(|value| value.trim().to_owned());
    let changed = current.api_key != api_key;
    if !changed {
        return Ok((status(&current), false));
    }

    let mut updated = current;
    updated.api_key = api_key;
    updated.validate()?;
    updated.save().await?;
    let status = status(&updated);
    *config.lock() = updated;
    Ok((status, true))
}
