//! Narrow OpenAI API credential operations shared by local and shared gateways.

use crate::config::Config;
use parking_lot::Mutex;
use serde::Serialize;
use std::time::Duration;

const OPENAI_MODELS_ENDPOINT: &str = "https://api.openai.com/v1";

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct CredentialStatus {
    pub(crate) configured: bool,
    pub(crate) source: &'static str,
    pub(crate) selected: bool,
    pub(crate) stored: bool,
}

pub(crate) fn status(config: &Config) -> CredentialStatus {
    let (_, source) = resolve_credential(config);
    let selected = is_openai_selected(config);
    CredentialStatus {
        configured: source != "none",
        source,
        selected,
        stored: has_configured_key(config, selected),
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CredentialVerificationStatus {
    NotConfigured,
    Verified,
    InvalidCredential,
    InsufficientPermissions,
    Unavailable,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct CredentialVerification {
    pub(crate) status: CredentialVerificationStatus,
    pub(crate) source: &'static str,
    pub(crate) selected: bool,
}

pub(crate) async fn verify(config: &Config) -> CredentialVerification {
    let (credential, source) = resolve_credential(config);
    let verification_status = match credential {
        Some(credential) => verify_key_at(OPENAI_MODELS_ENDPOINT, &credential).await,
        None => CredentialVerificationStatus::NotConfigured,
    };
    CredentialVerification {
        status: verification_status,
        source,
        selected: status(config).selected,
    }
}

fn resolve_credential(config: &Config) -> (Option<String>, &'static str) {
    if let Ok(credential) = crate::environment::var("OPENAI_API_KEY") {
        let credential = credential.trim();
        if !credential.is_empty() {
            return (Some(credential.to_owned()), "environment");
        }
    }

    let selected_openai = is_openai_selected(config);
    if selected_openai {
        for name in ["GLOAMY_API_KEY", "API_KEY"] {
            if let Ok(credential) = crate::environment::var(name) {
                let credential = credential.trim();
                if !credential.is_empty() {
                    return (Some(credential.to_owned()), "environment");
                }
            }
        }
    }

    if let Some(credential) = config
        .openai_api_key
        .as_deref()
        .map(str::trim)
        .filter(|credential| !credential.is_empty())
    {
        return (Some(credential.to_owned()), "config");
    }

    if selected_openai {
        if let Some(credential) = config
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|credential| !credential.is_empty())
        {
            return (Some(credential.to_owned()), "config");
        }
    }

    (None, "none")
}

fn is_openai_selected(config: &Config) -> bool {
    config.default_provider.as_deref().is_none_or(|provider| {
        crate::providers::canonical_provider_name(provider.trim()).eq_ignore_ascii_case("openai")
    })
}

fn has_configured_key(config: &Config, selected_openai: bool) -> bool {
    config
        .openai_api_key
        .as_deref()
        .is_some_and(|key| !key.trim().is_empty())
        || (selected_openai
            && config
                .api_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty()))
}

async fn verify_key_at(base_url: &str, credential: &str) -> CredentialVerificationStatus {
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return CredentialVerificationStatus::Unavailable;
    };
    let response = client
        .get(format!("{}/models", base_url.trim_end_matches('/')))
        .header(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {credential}"),
        )
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => CredentialVerificationStatus::Verified,
        Ok(response) if response.status() == reqwest::StatusCode::UNAUTHORIZED => {
            CredentialVerificationStatus::InvalidCredential
        }
        Ok(response) if response.status() == reqwest::StatusCode::FORBIDDEN => {
            CredentialVerificationStatus::InsufficientPermissions
        }
        _ => CredentialVerificationStatus::Unavailable,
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
    let clear_legacy_key = api_key.is_none()
        && is_openai_selected(&current)
        && current
            .api_key
            .as_deref()
            .is_some_and(|key| !key.trim().is_empty());
    let changed = current.openai_api_key != api_key || clear_legacy_key;
    if !changed {
        return Ok((status(&current), false));
    }

    let mut updated = current;
    updated.openai_api_key = api_key.clone();
    if api_key.is_none() && is_openai_selected(&updated) {
        updated.api_key = None;
    }
    updated.validate()?;
    updated.save().await?;
    let status = status(&updated);
    *config.lock() = updated;
    Ok((status, true))
}

#[cfg(test)]
mod tests {
    use super::{CredentialVerificationStatus, status, verify_key_at};
    use crate::config::Config;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn verification_accepts_a_key_when_the_models_endpoint_accepts_it() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .and(header(
                "authorization",
                "Bearer sk-fixture-verification-key",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": []})))
            .mount(&server)
            .await;

        let result = verify_key_at(&server.uri(), "sk-fixture-verification-key").await;

        assert_eq!(result, CredentialVerificationStatus::Verified);
    }

    #[tokio::test]
    async fn verification_marks_rejected_credentials_invalid_without_returning_provider_body() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_string("invalid key: sk-fixture-verification-key"),
            )
            .mount(&server)
            .await;

        let result = verify_key_at(&server.uri(), "sk-fixture-verification-key").await;

        assert_eq!(result, CredentialVerificationStatus::InvalidCredential);
        assert!(
            !serde_json::to_string(&result)
                .unwrap()
                .contains("sk-fixture-verification-key")
        );
    }

    #[tokio::test]
    async fn verification_reports_forbidden_models_access_as_insufficient_permissions() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(ResponseTemplate::new(403).set_body_string("model access denied"))
            .mount(&server)
            .await;

        let result = verify_key_at(&server.uri(), "sk-fixture-verification-key").await;

        assert_eq!(
            result,
            CredentialVerificationStatus::InsufficientPermissions
        );
    }

    #[tokio::test]
    async fn verification_reports_service_errors_as_unavailable() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/models"))
            .respond_with(ResponseTemplate::new(503).set_body_string("upstream unavailable"))
            .mount(&server)
            .await;

        let result = verify_key_at(&server.uri(), "sk-fixture-verification-key").await;

        assert_eq!(result, CredentialVerificationStatus::Unavailable);
    }

    #[test]
    fn status_marks_openai_api_key_selected_only_when_openai_is_the_default_provider() {
        let mut config = Config::default();
        config.default_provider = Some("openai".to_owned());
        assert!(status(&config).selected);

        config.default_provider = Some("openai-codex".to_owned());
        assert!(!status(&config).selected);
    }

    #[test]
    fn a_non_openai_provider_key_is_not_resolved_as_an_openai_credential() {
        let mut config = Config::default();
        config.default_provider = Some("anthropic".to_owned());
        config.api_key = Some("fixture-anthropic-secret".to_owned());

        let (credential, source) = super::resolve_credential(&config);

        assert_ne!(credential.as_deref(), Some("fixture-anthropic-secret"));
        assert_ne!(source, "config");
    }

    #[tokio::test]
    async fn status_reports_environment_source_and_stored_config_independently() {
        let _env_lock = crate::environment::test::lock();
        crate::environment::test::remove_var("OPENAI_API_KEY");
        crate::environment::test::remove_var("GLOAMY_API_KEY");
        crate::environment::test::remove_var("API_KEY");
        crate::environment::test::set_var("OPENAI_API_KEY", "environment-openai-key");
        let mut config = Config::default();
        config.default_provider = Some("anthropic".to_owned());
        config.api_key = Some("anthropic-key".to_owned());
        config.openai_api_key = Some("stored-openai-key".to_owned());

        let status = status(&config);

        assert!(status.configured);
        assert_eq!(status.source, "environment");
        assert!(!status.selected);
        assert!(status.stored);
    }

    #[tokio::test]
    async fn clearing_legacy_openai_key_does_not_keep_reporting_it_as_configured() {
        let _env_lock = crate::environment::test::lock();
        crate::environment::test::remove_var("OPENAI_API_KEY");
        crate::environment::test::remove_var("GLOAMY_API_KEY");
        crate::environment::test::remove_var("API_KEY");
        let temp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.config_path = temp.path().join("config.toml");
        config.workspace_dir = temp.path().to_path_buf();
        config.default_provider = Some("openai".to_owned());
        config.api_key = Some("legacy-openai-key".to_owned());
        let config = parking_lot::Mutex::new(config);
        let update_lock = tokio::sync::Mutex::new(());

        let (status, changed) = super::set_key(&config, &update_lock, None).await.unwrap();

        assert!(changed);
        assert!(!status.configured);
        assert!(!status.stored);
        assert_eq!(config.lock().api_key, None);
    }

    #[tokio::test]
    async fn setting_openai_key_preserves_generic_provider_key_in_a_separate_field() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.config_path = temp.path().join("config.toml");
        config.workspace_dir = temp.path().to_path_buf();
        config.secrets.encrypt = true;
        config.default_provider = Some("anthropic".to_owned());
        config.api_key = Some("fixture-anthropic-secret".to_owned());
        let config = parking_lot::Mutex::new(config);
        let update_lock = tokio::sync::Mutex::new(());

        super::set_key(
            &config,
            &update_lock,
            Some("fixture-openai-secret".to_owned()),
        )
        .await
        .unwrap();

        let updated = config.lock();
        assert_eq!(updated.api_key.as_deref(), Some("fixture-anthropic-secret"));
        assert_eq!(
            updated.openai_api_key.as_deref(),
            Some("fixture-openai-secret")
        );
        assert_eq!(
            updated.api_key_for_provider("openai"),
            Some("fixture-openai-secret".to_owned())
        );
        assert_eq!(
            updated.api_key_for_provider("anthropic"),
            Some("fixture-anthropic-secret".to_owned())
        );
        let saved = std::fs::read_to_string(&updated.config_path).unwrap();
        assert!(!saved.contains("fixture-openai-secret"));
    }

    #[tokio::test]
    async fn clearing_openai_key_preserves_the_selected_provider_credential() {
        let _env_lock = crate::environment::test::lock();
        crate::environment::test::remove_var("OPENAI_API_KEY");
        crate::environment::test::remove_var("GLOAMY_API_KEY");
        crate::environment::test::remove_var("API_KEY");
        let temp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.config_path = temp.path().join("config.toml");
        config.workspace_dir = temp.path().to_path_buf();
        config.default_provider = Some("anthropic".to_owned());
        config.api_key = Some("fixture-anthropic-secret".to_owned());
        config.openai_api_key = Some("fixture-openai-secret".to_owned());
        let config = parking_lot::Mutex::new(config);
        let update_lock = tokio::sync::Mutex::new(());

        let (status, changed) = super::set_key(&config, &update_lock, None).await.unwrap();

        assert!(changed);
        assert!(!status.configured);
        assert!(!status.stored);
        let updated = config.lock();
        assert_eq!(updated.openai_api_key, None);
        assert_eq!(updated.api_key.as_deref(), Some("fixture-anthropic-secret"));
    }
}
