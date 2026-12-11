pub mod channels;
pub mod gateway;
pub mod memory;
pub mod provider_migration;
pub mod proxy;
pub mod schema;
pub mod security;
pub mod traits;
pub mod tunnel;

#[allow(unused_imports)]
pub use schema::{
    AgentConfig, AuditConfig, AutonomyConfig, BrowserComputerUseConfig, BrowserConfig,
    BuiltinHooksConfig, ChannelsConfig, ClassificationRule, ClickAtPreflightMode, ComposioConfig,
    Config, CostConfig, CronConfig, DelegateAgentConfig, DiscordConfig, DockerRuntimeConfig,
    EmbeddingRouteConfig, EstopConfig, GatewayConfig, GuiApprovalGate, GuiApprovalThreshold,
    GuiVerificationConfig, HeartbeatConfig, HooksConfig, HttpRequestConfig, IMessageConfig,
    IdentityConfig, IrcConfig, MatrixConfig, MemoryConfig, ModelRouteConfig, MultimodalConfig,
    ObservabilityConfig, OneConfig, OtpConfig, OtpMethod, ProxyConfig, ProxyScope, QdrantConfig,
    QueryClassificationConfig, ReliabilityConfig, ResourceLimitsConfig, RuntimeConfig,
    SandboxBackend, SandboxConfig, SchedulerConfig, SecretsConfig, SecurityConfig, SkillsConfig,
    SkillsPromptInjectionMode, SlackConfig, StorageConfig, StorageProviderConfig,
    StorageProviderSection, StreamMode, TelegramConfig, TranscriptionConfig, TtsConfig,
    TunnelConfig, VoiceReplyMode, WebFetchConfig, WebSearchConfig, WebhookConfig,
    apply_runtime_proxy_to_blocking_builder, apply_runtime_proxy_to_builder,
    build_runtime_proxy_client, build_runtime_proxy_client_with_timeouts, runtime_proxy_config,
    set_runtime_proxy_config,
};

pub fn name_and_presence<T: traits::ChannelConfig>(channel: &Option<T>) -> (&'static str, bool) {
    (T::name(), channel.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reexported_config_default_is_constructible() {
        let config = Config::default();

        assert!(config.default_provider.is_some());
        assert!(config.default_model.is_none());
        assert!(config.default_temperature > 0.0);
    }

    #[test]
    fn reexported_channel_configs_are_constructible() {
        let telegram = TelegramConfig {
            bot_token: "token".into(),
            allowed_users: vec!["alice".into()],
            stream_mode: StreamMode::default(),
            draft_update_interval_ms: 1000,
            interrupt_on_new_message: false,
            mention_only: false,
        };

        let discord = DiscordConfig {
            bot_token: "token".into(),
            guild_id: Some("123".into()),
            allowed_users: vec![],
            listen_to_bots: false,
            mention_only: false,
        };

        assert_eq!(telegram.allowed_users.len(), 1);
        assert_eq!(discord.guild_id.as_deref(), Some("123"));
    }
}
