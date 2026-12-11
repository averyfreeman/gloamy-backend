//! Approved inference provider catalog surfaced by `/api/providers`.

use crate::config::Config;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    Available,
    Active,
}

#[derive(Debug, Clone, Serialize)]
pub struct InferenceProviderView {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub status: ProviderStatus,
    pub connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup_capability: Option<&'static str>,
}

/// Build the live status view of all approved inference providers.
pub fn list_inference_providers(
    config: &Config,
    codex_connected: bool,
) -> Vec<InferenceProviderView> {
    let default_provider = config.default_provider.as_deref().unwrap_or("");
    let canonical = crate::providers::canonical_provider_name(default_provider.trim());
    let openai_configured = crate::gateway::openai_api::status(config).configured;
    let anthropic_configured = canonical == "anthropic"
        || crate::environment::var("ANTHROPIC_API_KEY")
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
    let gemini_configured = canonical == "gemini"
        || crate::environment::var("GEMINI_API_KEY")
            .ok()
            .is_some_and(|v| !v.trim().is_empty());
    let compatible_configured = default_provider.starts_with("custom:")
        || default_provider.starts_with("anthropic-custom:")
        || canonical == "compatible";

    vec![
        InferenceProviderView {
            id: "openai-api",
            name: "OpenAI",
            description: "OpenAI models using an API key",
            status: if openai_configured {
                ProviderStatus::Active
            } else {
                ProviderStatus::Available
            },
            connected: openai_configured,
            setup_capability: None,
        },
        InferenceProviderView {
            id: "openai-codex",
            name: "OpenAI Codex (ChatGPT OAuth)",
            description: "ChatGPT subscription models via OAuth device-code login",
            status: if codex_connected {
                ProviderStatus::Active
            } else {
                ProviderStatus::Available
            },
            connected: codex_connected,
            setup_capability: Some("oauth_device_code"),
        },
        InferenceProviderView {
            id: "anthropic",
            name: "Anthropic",
            description: "Claude models via Anthropic API",
            status: if anthropic_configured {
                ProviderStatus::Active
            } else {
                ProviderStatus::Available
            },
            connected: anthropic_configured,
            setup_capability: None,
        },
        InferenceProviderView {
            id: "gemini",
            name: "Google Gemini",
            description: "Gemini models via Google AI API",
            status: if gemini_configured {
                ProviderStatus::Active
            } else {
                ProviderStatus::Available
            },
            connected: gemini_configured,
            setup_capability: None,
        },
        InferenceProviderView {
            id: "compatible",
            name: "OpenAI-Compatible Endpoint",
            description: "Custom OpenAI-compatible inference server (Ollama, vLLM, local)",
            status: if compatible_configured {
                ProviderStatus::Active
            } else {
                ProviderStatus::Available
            },
            connected: compatible_configured,
            setup_capability: None,
        },
    ]
}
