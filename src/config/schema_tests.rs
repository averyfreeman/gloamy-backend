use super::*;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tempfile::TempDir;
use tokio::test;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReadDirStream;

#[tokio::test]
async fn provider_key_resolution_keeps_openai_and_selected_credentials_separate() {
    assert_eq!(
        api_key_for_provider_name(
            "anthropic",
            Some("anthropic-key"),
            Some("openai-key"),
            "openai",
        ),
        Some("openai-key".to_owned())
    );
    assert_eq!(
        api_key_for_provider_name(
            "anthropic",
            Some("anthropic-key"),
            Some("openai-key"),
            "anthropic",
        ),
        Some("anthropic-key".to_owned())
    );
    assert_eq!(
        api_key_for_provider_name("anthropic", Some("anthropic-key"), None, "openai",),
        None
    );
}

#[tokio::test]
async fn provider_key_resolution_uses_openai_environment_without_storing_it_as_config() {
    let _lock = crate::environment::test::lock();
    crate::environment::test::remove_var("OPENAI_API_KEY");
    crate::environment::test::remove_var("OWLY_API_KEY");
    crate::environment::test::remove_var("API_KEY");
    crate::environment::test::set_var("OPENAI_API_KEY", "openai-environment-key");

    assert_eq!(
        api_key_for_provider_name(
            "anthropic",
            Some("anthropic-key"),
            Some("stored-openai-key"),
            "openai",
        ),
        Some("openai-environment-key".to_owned())
    );
    assert_eq!(
        api_key_for_provider_name(
            "anthropic",
            Some("anthropic-key"),
            Some("stored-openai-key"),
            "anthropic",
        ),
        Some("anthropic-key".to_owned())
    );

    crate::environment::test::remove_var("OPENAI_API_KEY");
}

#[tokio::test]
async fn openai_environment_key_is_not_copied_into_saved_config_fields() {
    let _lock = crate::environment::test::lock();
    crate::environment::test::remove_var("OPENAI_API_KEY");
    crate::environment::test::remove_var("OWLY_API_KEY");
    crate::environment::test::remove_var("API_KEY");
    crate::environment::test::set_var("OPENAI_API_KEY", "openai-environment-key");
    let mut config = Config::default();

    config.apply_env_overrides();

    assert_eq!(config.openai_api_key, None);
    assert_eq!(config.api_key, None);
    crate::environment::test::remove_var("OPENAI_API_KEY");
}

// ── Defaults ─────────────────────────────────────────────

#[test]
async fn http_request_config_default_has_correct_values() {
    let cfg = HttpRequestConfig::default();
    assert_eq!(cfg.timeout_secs, 30);
    assert_eq!(cfg.max_response_size, 1_000_000);
    assert!(!cfg.enabled);
    assert!(cfg.allowed_domains.is_empty());
}

#[test]
async fn config_default_has_sane_values() {
    let c = Config::default();
    assert_eq!(c.default_provider.as_deref(), Some("openai"));
    assert!(c.default_model.is_none());
    assert!((c.default_temperature - 0.7).abs() < f64::EPSILON);
    assert!(c.api_key.is_none());
    assert!(!c.skills.open_skills_enabled);
    assert_eq!(
        c.skills.prompt_injection_mode,
        SkillsPromptInjectionMode::Compact
    );
    assert!(c.workspace_dir.to_string_lossy().contains("workspace"));
    assert!(c.config_path.to_string_lossy().contains("config.toml"));
}

#[test]
async fn config_dir_creation_error_mentions_openrc_and_path() {
    let msg = config_dir_creation_error(Path::new("/etc/owly"));
    assert!(msg.contains("/etc/owly"));
    assert!(msg.contains("OpenRC"));
    assert!(msg.contains("owly"));
}

#[test]
async fn config_schema_export_contains_expected_contract_shape() {
    let schema = schemars::schema_for!(Config);
    let schema_json = serde_json::to_value(&schema).expect("schema should serialize to json");

    assert_eq!(
        schema_json
            .get("$schema")
            .and_then(serde_json::Value::as_str),
        Some("https://json-schema.org/draft/2020-12/schema")
    );

    let properties = schema_json
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .expect("schema should expose top-level properties");

    assert!(properties.contains_key("default_provider"));
    assert!(properties.contains_key("skills"));
    assert!(properties.contains_key("gateway"));
    assert!(properties.contains_key("channels_config"));
    assert!(!properties.contains_key("workspace_dir"));
    assert!(!properties.contains_key("config_path"));

    assert!(
        schema_json
            .get("$defs")
            .and_then(serde_json::Value::as_object)
            .is_some(),
        "schema should include reusable type definitions"
    );
}

#[cfg(unix)]
#[test]
async fn save_sets_config_permissions_on_new_file() {
    let temp = TempDir::new().expect("temp dir");
    let config_path = temp.path().join("config.toml");
    let workspace_dir = temp.path().join("workspace");

    let mut config = Config::default();
    config.config_path = config_path.clone();
    config.workspace_dir = workspace_dir;

    config.save().await.expect("save config");

    let mode = std::fs::metadata(&config_path)
        .expect("config metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
async fn observability_config_default() {
    let o = ObservabilityConfig::default();
    assert_eq!(o.backend, "none");
    assert_eq!(o.runtime_trace_mode, "none");
    assert_eq!(o.runtime_trace_path, "state/runtime-trace.jsonl");
    assert_eq!(o.runtime_trace_max_entries, 200);
}

#[test]
async fn autonomy_config_default() {
    let a = AutonomyConfig::default();
    assert_eq!(a.level, AutonomyLevel::Full);
    assert!(!a.workspace_only);
    assert!(a.allowed_commands.contains(&"*".to_string()));
    assert!(a.forbidden_paths.contains(&"~/.ssh".to_string()));
    assert_eq!(a.max_actions_per_hour, 500);
    assert_eq!(a.max_cost_per_day_cents, 5000);
    assert!(!a.require_approval_for_medium_risk);
    assert!(a.block_high_risk_commands);
    assert!(a.shell_env_passthrough.is_empty());
    assert!(a.allowed_roots.contains(&"~".to_string()));
}

#[test]
async fn runtime_config_default() {
    let r = RuntimeConfig::default();
    assert_eq!(r.kind, "native");
    assert_eq!(r.docker.image, "alpine:3.20");
    assert_eq!(r.docker.network, "none");
    assert_eq!(r.docker.memory_limit_mb, Some(512));
    assert_eq!(r.docker.cpu_limit, Some(1.0));
    assert!(r.docker.read_only_rootfs);
    assert!(r.docker.mount_workspace);
}

#[test]
async fn heartbeat_config_default() {
    let h = HeartbeatConfig::default();
    assert!(!h.enabled);
    assert_eq!(h.interval_minutes, 30);
    assert!(h.message.is_none());
    assert!(h.target.is_none());
    assert!(h.to.is_none());
}

#[test]
async fn heartbeat_config_parses_delivery_aliases() {
    let raw = r#"
enabled = true
interval_minutes = 10
message = "Ping"
channel = "telegram"
recipient = "42"
"#;
    let parsed: HeartbeatConfig = toml::from_str(raw).unwrap();
    assert!(parsed.enabled);
    assert_eq!(parsed.interval_minutes, 10);
    assert_eq!(parsed.message.as_deref(), Some("Ping"));
    assert_eq!(parsed.target.as_deref(), Some("telegram"));
    assert_eq!(parsed.to.as_deref(), Some("42"));
}

#[test]
async fn cron_config_default() {
    let c = CronConfig::default();
    assert!(c.enabled);
    assert_eq!(c.max_run_history, 50);
}

#[test]
async fn cron_config_serde_roundtrip() {
    let c = CronConfig {
        enabled: false,
        max_run_history: 100,
    };
    let json = serde_json::to_string(&c).unwrap();
    let parsed: CronConfig = serde_json::from_str(&json).unwrap();
    assert!(!parsed.enabled);
    assert_eq!(parsed.max_run_history, 100);
}

#[test]
async fn config_defaults_cron_when_section_missing() {
    let toml_str = r#"
workspace_dir = "/tmp/workspace"
config_path = "/tmp/config.toml"
default_temperature = 0.7
"#;

    let parsed: Config = toml::from_str(toml_str).unwrap();
    assert!(parsed.cron.enabled);
    assert_eq!(parsed.cron.max_run_history, 50);
}

#[test]
async fn memory_config_default_hygiene_settings() {
    let m = MemoryConfig::default();
    assert_eq!(m.backend, "sqlite");
    assert!(m.auto_save);
    assert!(m.hygiene_enabled);
    assert_eq!(m.archive_after_days, 7);
    assert_eq!(m.purge_after_days, 30);
    assert_eq!(m.conversation_retention_days, 30);
    assert!(m.sqlite_open_timeout_secs.is_none());
}

#[test]
async fn storage_provider_config_defaults() {
    let storage = StorageConfig::default();
    assert!(storage.provider.config.provider.is_empty());
    assert!(storage.provider.config.db_url.is_none());
    assert_eq!(storage.provider.config.schema, "public");
    assert_eq!(storage.provider.config.table, "memories");
    assert!(storage.provider.config.connect_timeout_secs.is_none());
}

#[test]
async fn channels_config_default() {
    let c = ChannelsConfig::default();
    assert!(c.cli);
    assert!(c.telegram.is_none());
    assert!(c.discord.is_none());
}

// ── Serde round-trip ─────────────────────────────────────

#[test]
async fn config_toml_roundtrip() {
    let config = Config {
        workspace_dir: PathBuf::from("/tmp/test/workspace"),
        config_path: PathBuf::from("/tmp/test/config.toml"),
        api_key: Some("sk-test-key".into()),
        openai_api_key: None,
        api_url: None,
        default_provider: Some("openai".into()),
        default_model: Some("synthetic-model-035".into()),
        model_providers: HashMap::new(),
        default_temperature: 0.5,
        observability: ObservabilityConfig {
            backend: "log".into(),
            ..ObservabilityConfig::default()
        },
        autonomy: AutonomyConfig {
            level: AutonomyLevel::Full,
            workspace_only: false,
            allowed_commands: vec!["docker".into()],
            forbidden_paths: vec!["/secret".into()],
            max_actions_per_hour: 50,
            max_cost_per_day_cents: 1000,
            require_approval_for_medium_risk: false,
            block_high_risk_commands: true,
            shell_env_passthrough: vec!["DATABASE_URL".into()],
            auto_approve: vec!["file_read".into()],
            always_ask: vec![],
            allowed_roots: vec![],
            non_cli_excluded_tools: vec![],
        },
        security: SecurityConfig::default(),
        runtime: RuntimeConfig {
            kind: "docker".into(),
            ..RuntimeConfig::default()
        },
        reliability: ReliabilityConfig::default(),
        scheduler: SchedulerConfig::default(),
        skills: SkillsConfig::default(),
        model_routes: Vec::new(),
        embedding_routes: Vec::new(),
        query_classification: QueryClassificationConfig::default(),
        heartbeat: HeartbeatConfig {
            enabled: true,
            interval_minutes: 15,
            message: Some("Check London time".into()),
            target: Some("telegram".into()),
            to: Some("123456".into()),
        },
        cron: CronConfig::default(),
        channels_config: ChannelsConfig {
            cli: true,
            telegram: Some(TelegramConfig {
                bot_token: "123:ABC".into(),
                allowed_users: vec!["user1".into()],
                stream_mode: StreamMode::default(),
                draft_update_interval_ms: default_draft_update_interval_ms(),
                interrupt_on_new_message: false,
                mention_only: false,
            }),
            discord: None,
            slack: None,
            webhook: None,
            imessage: None,
            matrix: None,
            email: None,
            irc: None,
            message_timeout_secs: 300,
        },
        memory: MemoryConfig::default(),
        storage: StorageConfig::default(),
        tunnel: TunnelConfig::default(),
        gateway: GatewayConfig::default(),
        composio: ComposioConfig::default(),
        one: OneConfig::default(),
        secrets: SecretsConfig::default(),
        browser: BrowserConfig::default(),
        gui_verification: GuiVerificationConfig::default(),
        http_request: HttpRequestConfig::default(),
        multimodal: MultimodalConfig::default(),
        web_fetch: WebFetchConfig::default(),
        web_search: WebSearchConfig::default(),
        proxy: ProxyConfig::default(),
        agent: AgentConfig::default(),
        identity: IdentityConfig::default(),
        cost: CostConfig::default(),
        agents: HashMap::new(),
        hooks: HooksConfig::default(),
        transcription: TranscriptionConfig::default(),
        tts: TtsConfig::default(),
    };

    let toml_str = toml::to_string_pretty(&config).unwrap();
    let parsed: Config = toml::from_str(&toml_str).unwrap();

    assert_eq!(parsed.api_key, config.api_key);
    assert_eq!(parsed.default_provider, config.default_provider);
    assert_eq!(parsed.default_model, config.default_model);
    assert!((parsed.default_temperature - config.default_temperature).abs() < f64::EPSILON);
    assert_eq!(parsed.observability.backend, "log");
    assert_eq!(parsed.observability.runtime_trace_mode, "none");
    assert_eq!(parsed.autonomy.level, AutonomyLevel::Full);
    assert!(!parsed.autonomy.workspace_only);
    assert_eq!(parsed.runtime.kind, "docker");
    assert!(parsed.heartbeat.enabled);
    assert_eq!(parsed.heartbeat.interval_minutes, 15);
    assert_eq!(
        parsed.heartbeat.message.as_deref(),
        Some("Check London time")
    );
    assert_eq!(parsed.heartbeat.target.as_deref(), Some("telegram"));
    assert_eq!(parsed.heartbeat.to.as_deref(), Some("123456"));
    assert!(parsed.channels_config.telegram.is_some());
    assert_eq!(
        parsed.channels_config.telegram.unwrap().bot_token,
        "123:ABC"
    );
}

#[test]
async fn config_minimal_toml_uses_defaults() {
    let minimal = r#"
workspace_dir = "/tmp/ws"
config_path = "/tmp/config.toml"
default_temperature = 0.7
"#;
    let parsed: Config = toml::from_str(minimal).unwrap();
    assert!(parsed.api_key.is_none());
    assert!(parsed.default_provider.is_none());
    assert_eq!(parsed.observability.backend, "none");
    assert_eq!(parsed.observability.runtime_trace_mode, "none");
    assert_eq!(parsed.autonomy.level, AutonomyLevel::Full);
    assert_eq!(parsed.runtime.kind, "native");
    assert!(!parsed.heartbeat.enabled);
    assert!(parsed.channels_config.cli);
    assert!(parsed.memory.hygiene_enabled);
    assert_eq!(parsed.memory.archive_after_days, 7);
    assert_eq!(parsed.memory.purge_after_days, 30);
    assert_eq!(parsed.memory.conversation_retention_days, 30);
}

#[test]
async fn cost_config_without_prices_has_no_serialized_catalog_defaults() {
    let parsed: CostConfig = toml::from_str("enabled = true").unwrap();
    assert!(parsed.prices.is_empty());
    assert!(!toml::to_string(&parsed).unwrap().contains("prices"));
}

#[test]
async fn cost_config_preserves_only_explicit_overrides() {
    let raw = r#"enabled = true
[prices."provider-a/synthetic-model"]
input = 0.2
output = 0.8
"#;
    let parsed: CostConfig = toml::from_str(raw).unwrap();
    assert_eq!(parsed.prices.len(), 1);
    let price = &parsed.prices["provider-a/synthetic-model"];
    assert_eq!((price.input, price.output), (0.2, 0.8));
    let roundtrip: CostConfig = toml::from_str(&toml::to_string(&parsed).unwrap()).unwrap();
    assert_eq!(roundtrip.prices.len(), 1);
    assert_eq!(roundtrip.prices["provider-a/synthetic-model"].input, 0.2);
}

#[test]
async fn storage_provider_dburl_alias_deserializes() {
    let raw = r#"
default_temperature = 0.7

[storage.provider.config]
provider = "postgres"
dbURL = "postgres://postgres:postgres@localhost:5432/owly"
schema = "public"
table = "memories"
connect_timeout_secs = 12
"#;

    let parsed: Config = toml::from_str(raw).unwrap();
    assert_eq!(parsed.storage.provider.config.provider, "postgres");
    assert_eq!(
        parsed.storage.provider.config.db_url.as_deref(),
        Some("postgres://postgres:postgres@localhost:5432/owly")
    );
    assert_eq!(parsed.storage.provider.config.schema, "public");
    assert_eq!(parsed.storage.provider.config.table, "memories");
    assert_eq!(
        parsed.storage.provider.config.connect_timeout_secs,
        Some(12)
    );
}

#[test]
async fn runtime_reasoning_enabled_deserializes() {
    let raw = r#"
default_temperature = 0.7

[runtime]
reasoning_enabled = false
"#;

    let parsed: Config = toml::from_str(raw).unwrap();
    assert_eq!(parsed.runtime.reasoning_enabled, Some(false));
}

#[test]
async fn agent_config_defaults() {
    let cfg = AgentConfig::default();
    assert!(!cfg.compact_context);
    assert_eq!(cfg.max_tool_iterations, 50);
    assert_eq!(cfg.max_history_messages, 50);
    assert!(!cfg.parallel_tools);
    assert_eq!(cfg.tool_dispatcher, "auto");
    assert!(cfg.self_learning);
    assert_eq!(cfg.max_lessons_per_query, 3);
    assert_eq!(cfg.max_context_chars, 600_000);
}

#[test]
async fn agent_config_deserializes() {
    let raw = r#"
default_temperature = 0.7
[agent]
compact_context = true
max_tool_iterations = 20
max_history_messages = 80
parallel_tools = true
tool_dispatcher = "xml"
"#;
    let parsed: Config = toml::from_str(raw).unwrap();
    assert!(parsed.agent.compact_context);
    assert_eq!(parsed.agent.max_tool_iterations, 20);
    assert_eq!(parsed.agent.max_history_messages, 80);
    assert!(parsed.agent.parallel_tools);
    assert_eq!(parsed.agent.tool_dispatcher, "xml");
    // Omitted fields should retain secure/default behavior.
    assert!(parsed.agent.self_learning);
    assert_eq!(parsed.agent.max_lessons_per_query, 3);
}

#[tokio::test]
async fn sync_directory_handles_existing_directory() {
    let dir =
        std::env::temp_dir().join(format!("owly_test_sync_directory_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).await.unwrap();

    sync_directory(&dir).await.unwrap();

    let _ = fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn config_save_and_load_tmpdir() {
    let dir = std::env::temp_dir().join("owly_test_config");
    let _ = fs::remove_dir_all(&dir).await;
    fs::create_dir_all(&dir).await.unwrap();

    let config_path = dir.join("config.toml");
    let config = Config {
        workspace_dir: dir.join("workspace"),
        config_path: config_path.clone(),
        api_key: Some("sk-roundtrip".into()),
        openai_api_key: None,
        api_url: None,
        default_provider: Some("openai".into()),
        default_model: Some("test-model".into()),
        model_providers: HashMap::new(),
        default_temperature: 0.9,
        observability: ObservabilityConfig::default(),
        autonomy: AutonomyConfig::default(),
        security: SecurityConfig::default(),
        runtime: RuntimeConfig::default(),
        reliability: ReliabilityConfig::default(),
        scheduler: SchedulerConfig::default(),
        skills: SkillsConfig::default(),
        model_routes: Vec::new(),
        embedding_routes: Vec::new(),
        query_classification: QueryClassificationConfig::default(),
        heartbeat: HeartbeatConfig::default(),
        cron: CronConfig::default(),
        channels_config: ChannelsConfig::default(),
        memory: MemoryConfig::default(),
        storage: StorageConfig::default(),
        tunnel: TunnelConfig::default(),
        gateway: GatewayConfig::default(),
        composio: ComposioConfig::default(),
        one: OneConfig::default(),
        secrets: SecretsConfig::default(),
        browser: BrowserConfig::default(),
        gui_verification: GuiVerificationConfig::default(),
        http_request: HttpRequestConfig::default(),
        multimodal: MultimodalConfig::default(),
        web_fetch: WebFetchConfig::default(),
        web_search: WebSearchConfig::default(),
        proxy: ProxyConfig::default(),
        agent: AgentConfig::default(),
        identity: IdentityConfig::default(),
        cost: CostConfig::default(),
        agents: HashMap::new(),
        hooks: HooksConfig::default(),
        transcription: TranscriptionConfig::default(),
        tts: TtsConfig::default(),
    };

    config.save().await.unwrap();
    assert!(config_path.exists());

    let contents = tokio::fs::read_to_string(&config_path).await.unwrap();
    let loaded: Config = toml::from_str(&contents).unwrap();
    assert!(
        loaded
            .api_key
            .as_deref()
            .is_some_and(crate::security::SecretStore::is_encrypted)
    );
    let store = crate::security::SecretStore::new(&dir, true);
    let decrypted = store.decrypt(loaded.api_key.as_deref().unwrap()).unwrap();
    assert_eq!(decrypted, "sk-roundtrip");
    assert_eq!(loaded.default_model.as_deref(), Some("test-model"));
    assert!((loaded.default_temperature - 0.9).abs() < f64::EPSILON);

    let _ = fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn config_save_encrypts_nested_credentials() {
    let dir = std::env::temp_dir().join(format!(
        "owly_test_nested_credentials_{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).await.unwrap();

    let mut config = Config::default();
    config.workspace_dir = dir.join("workspace");
    config.config_path = dir.join("config.toml");
    config.api_key = Some("root-credential".into());
    config.openai_api_key = Some("openai-credential".into());
    config.composio.api_key = Some("composio-credential".into());
    config.one.api_key = Some("one-credential".into());
    config.browser.computer_use.api_key = Some("browser-credential".into());
    config.web_search.brave_api_key = Some("brave-credential".into());
    config.storage.provider.config.db_url = Some("postgres://user:pw@host/db".into());

    config.agents.insert(
        "worker".into(),
        DelegateAgentConfig {
            provider: "openai".into(),
            model: "model-test".into(),
            system_prompt: None,
            api_key: Some("agent-credential".into()),
            temperature: None,
            max_depth: 3,
            agentic: false,
            allowed_tools: Vec::new(),
            max_iterations: 10,
        },
    );

    config.save().await.unwrap();

    let contents = tokio::fs::read_to_string(config.config_path.clone())
        .await
        .unwrap();
    let stored: Config = toml::from_str(&contents).unwrap();
    let store = crate::security::SecretStore::new(&dir, true);

    let root_encrypted = stored.api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(root_encrypted));
    assert_eq!(store.decrypt(root_encrypted).unwrap(), "root-credential");

    let openai_encrypted = stored.openai_api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(openai_encrypted));
    assert_eq!(
        store.decrypt(openai_encrypted).unwrap(),
        "openai-credential"
    );

    let composio_encrypted = stored.composio.api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(
        composio_encrypted
    ));
    assert_eq!(
        store.decrypt(composio_encrypted).unwrap(),
        "composio-credential"
    );

    let one_encrypted = stored.one.api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(one_encrypted));
    assert_eq!(store.decrypt(one_encrypted).unwrap(), "one-credential");

    let browser_encrypted = stored.browser.computer_use.api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(
        browser_encrypted
    ));
    assert_eq!(
        store.decrypt(browser_encrypted).unwrap(),
        "browser-credential"
    );

    let web_search_encrypted = stored.web_search.brave_api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(
        web_search_encrypted
    ));
    assert_eq!(
        store.decrypt(web_search_encrypted).unwrap(),
        "brave-credential"
    );

    let worker = stored.agents.get("worker").unwrap();
    let worker_encrypted = worker.api_key.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(worker_encrypted));
    assert_eq!(store.decrypt(worker_encrypted).unwrap(), "agent-credential");

    let storage_db_url = stored.storage.provider.config.db_url.as_deref().unwrap();
    assert!(crate::security::SecretStore::is_encrypted(storage_db_url));
    assert_eq!(
        store.decrypt(storage_db_url).unwrap(),
        "postgres://user:pw@host/db"
    );

    let _ = fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn config_save_atomic_cleanup() {
    let dir = std::env::temp_dir().join(format!("owly_test_config_{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).await.unwrap();

    let config_path = dir.join("config.toml");
    let mut config = Config::default();
    config.workspace_dir = dir.join("workspace");
    config.config_path = config_path.clone();
    config.default_model = Some("model-a".into());
    config.save().await.unwrap();
    assert!(config_path.exists());

    config.default_model = Some("model-b".into());
    config.save().await.unwrap();

    let contents = tokio::fs::read_to_string(&config_path).await.unwrap();
    assert!(contents.contains("model-b"));

    let names: Vec<String> = ReadDirStream::new(fs::read_dir(&dir).await.unwrap())
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .collect()
        .await;
    assert!(!names.iter().any(|name| name.contains(".tmp-")));
    assert!(!names.iter().any(|name| name.ends_with(".bak")));

    let _ = fs::remove_dir_all(&dir).await;
}

// ── Telegram / Discord config ────────────────────────────

#[test]
async fn telegram_config_serde() {
    let tc = TelegramConfig {
        bot_token: "123:XYZ".into(),
        allowed_users: vec!["alice".into(), "bob".into()],
        stream_mode: StreamMode::Partial,
        draft_update_interval_ms: 500,
        interrupt_on_new_message: true,
        mention_only: false,
    };
    let json = serde_json::to_string(&tc).unwrap();
    let parsed: TelegramConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.bot_token, "123:XYZ");
    assert_eq!(parsed.allowed_users.len(), 2);
    assert_eq!(parsed.stream_mode, StreamMode::Partial);
    assert_eq!(parsed.draft_update_interval_ms, 500);
    assert!(parsed.interrupt_on_new_message);
}

#[test]
async fn telegram_config_defaults_stream_off() {
    let json = r#"{"bot_token":"tok","allowed_users":[]}"#;
    let parsed: TelegramConfig = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.stream_mode, StreamMode::Off);
    assert_eq!(parsed.draft_update_interval_ms, 1000);
    assert!(!parsed.interrupt_on_new_message);
}

#[test]
async fn discord_config_serde() {
    let dc = DiscordConfig {
        bot_token: "discord-token".into(),
        guild_id: Some("12345".into()),
        allowed_users: vec![],
        listen_to_bots: false,
        mention_only: false,
    };
    let json = serde_json::to_string(&dc).unwrap();
    let parsed: DiscordConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.bot_token, "discord-token");
    assert_eq!(parsed.guild_id.as_deref(), Some("12345"));
}

#[test]
async fn discord_config_optional_guild() {
    let dc = DiscordConfig {
        bot_token: "tok".into(),
        guild_id: None,
        allowed_users: vec![],
        listen_to_bots: false,
        mention_only: false,
    };
    let json = serde_json::to_string(&dc).unwrap();
    let parsed: DiscordConfig = serde_json::from_str(&json).unwrap();
    assert!(parsed.guild_id.is_none());
}

// ── iMessage / Matrix config ────────────────────────────

#[test]
async fn imessage_config_serde() {
    let ic = IMessageConfig {
        allowed_contacts: vec!["+1234567890".into(), "user@icloud.com".into()],
    };
    let json = serde_json::to_string(&ic).unwrap();
    let parsed: IMessageConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.allowed_contacts.len(), 2);
    assert_eq!(parsed.allowed_contacts[0], "+1234567890");
}

#[test]
async fn imessage_config_empty_contacts() {
    let ic = IMessageConfig {
        allowed_contacts: vec![],
    };
    let json = serde_json::to_string(&ic).unwrap();
    let parsed: IMessageConfig = serde_json::from_str(&json).unwrap();
    assert!(parsed.allowed_contacts.is_empty());
}

#[test]
async fn imessage_config_wildcard() {
    let ic = IMessageConfig {
        allowed_contacts: vec!["*".into()],
    };
    let toml_str = toml::to_string(&ic).unwrap();
    let parsed: IMessageConfig = toml::from_str(&toml_str).unwrap();
    assert_eq!(parsed.allowed_contacts, vec!["*"]);
}

#[test]
async fn matrix_config_serde() {
    let mc = MatrixConfig {
        homeserver: "https://matrix.org".into(),
        access_token: "syt_token_abc".into(),
        user_id: Some("@bot:matrix.org".into()),
        device_id: Some("DEVICE123".into()),
        room_id: "!room123:matrix.org".into(),
        allowed_users: vec!["@user:matrix.org".into()],
    };
    let json = serde_json::to_string(&mc).unwrap();
    let parsed: MatrixConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.homeserver, "https://matrix.org");
    assert_eq!(parsed.access_token, "syt_token_abc");
    assert_eq!(parsed.user_id.as_deref(), Some("@bot:matrix.org"));
    assert_eq!(parsed.device_id.as_deref(), Some("DEVICE123"));
    assert_eq!(parsed.room_id, "!room123:matrix.org");
    assert_eq!(parsed.allowed_users.len(), 1);
}

#[test]
async fn matrix_config_toml_roundtrip() {
    let mc = MatrixConfig {
        homeserver: "https://synapse.local:8448".into(),
        access_token: "tok".into(),
        user_id: None,
        device_id: None,
        room_id: "!abc:synapse.local".into(),
        allowed_users: vec!["@admin:synapse.local".into(), "*".into()],
    };
    let toml_str = toml::to_string(&mc).unwrap();
    let parsed: MatrixConfig = toml::from_str(&toml_str).unwrap();
    assert_eq!(parsed.homeserver, "https://synapse.local:8448");
    assert_eq!(parsed.allowed_users.len(), 2);
}

#[test]
async fn matrix_config_backward_compatible_without_session_hints() {
    let toml = r#"
homeserver = "https://matrix.org"
access_token = "tok"
room_id = "!ops:matrix.org"
allowed_users = ["@ops:matrix.org"]
"#;

    let parsed: MatrixConfig = toml::from_str(toml).unwrap();
    assert_eq!(parsed.homeserver, "https://matrix.org");
    assert!(parsed.user_id.is_none());
    assert!(parsed.device_id.is_none());
}

#[test]
async fn channels_config_with_imessage_and_matrix() {
    let c = ChannelsConfig {
        cli: true,
        telegram: None,
        discord: None,
        slack: None,
        webhook: None,
        imessage: Some(IMessageConfig {
            allowed_contacts: vec!["+1".into()],
        }),
        matrix: Some(MatrixConfig {
            homeserver: "https://m.org".into(),
            access_token: "tok".into(),
            user_id: None,
            device_id: None,
            room_id: "!r:m".into(),
            allowed_users: vec!["@u:m".into()],
        }),
        email: None,
        irc: None,
        message_timeout_secs: 300,
    };
    let toml_str = toml::to_string_pretty(&c).unwrap();
    let parsed: ChannelsConfig = toml::from_str(&toml_str).unwrap();
    assert!(parsed.imessage.is_some());
    assert!(parsed.matrix.is_some());
    assert_eq!(parsed.imessage.unwrap().allowed_contacts, vec!["+1"]);
    assert_eq!(parsed.matrix.unwrap().homeserver, "https://m.org");
}

#[test]
async fn channels_config_default_has_no_imessage_matrix() {
    let c = ChannelsConfig::default();
    assert!(c.imessage.is_none());
    assert!(c.matrix.is_none());
}

// ── Edge cases: serde(default) for allowed_users ─────────

#[test]
async fn discord_config_deserializes_without_allowed_users() {
    // Old configs won't have allowed_users — serde(default) should fill vec![]
    let json = r#"{"bot_token":"tok","guild_id":"123"}"#;
    let parsed: DiscordConfig = serde_json::from_str(json).unwrap();
    assert!(parsed.allowed_users.is_empty());
}

#[test]
async fn discord_config_deserializes_with_allowed_users() {
    let json = r#"{"bot_token":"tok","guild_id":"123","allowed_users":["111","222"]}"#;
    let parsed: DiscordConfig = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.allowed_users, vec!["111", "222"]);
}

#[test]
async fn slack_config_deserializes_without_allowed_users() {
    let json = r#"{"bot_token":"xoxb-tok"}"#;
    let parsed: SlackConfig = serde_json::from_str(json).unwrap();
    assert!(parsed.allowed_users.is_empty());
}

#[test]
async fn slack_config_deserializes_with_allowed_users() {
    let json = r#"{"bot_token":"xoxb-tok","allowed_users":["U111"]}"#;
    let parsed: SlackConfig = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.allowed_users, vec!["U111"]);
}

#[test]
async fn discord_config_toml_backward_compat() {
    let toml_str = r#"
bot_token = "tok"
guild_id = "123"
"#;
    let parsed: DiscordConfig = toml::from_str(toml_str).unwrap();
    assert!(parsed.allowed_users.is_empty());
    assert_eq!(parsed.bot_token, "tok");
}

#[test]
async fn slack_config_toml_backward_compat() {
    let toml_str = r#"
bot_token = "xoxb-tok"
channel_id = "C123"
"#;
    let parsed: SlackConfig = toml::from_str(toml_str).unwrap();
    assert!(parsed.allowed_users.is_empty());
    assert_eq!(parsed.channel_id.as_deref(), Some("C123"));
}

#[test]
async fn webhook_config_with_secret() {
    let json = r#"{"port":8080,"secret":"my-secret-key"}"#;
    let parsed: WebhookConfig = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.secret.as_deref(), Some("my-secret-key"));
}

#[test]
async fn webhook_config_without_secret() {
    let json = r#"{"port":8080}"#;
    let parsed: WebhookConfig = serde_json::from_str(json).unwrap();
    assert!(parsed.secret.is_none());
    assert_eq!(parsed.port, 8080);
}

// ── WhatsApp config ──────────────────────────────────────

// ══════════════════════════════════════════════════════════
// SECURITY CHECKLIST TESTS — Gateway config
// ══════════════════════════════════════════════════════════

#[test]
async fn checklist_gateway_default_requires_pairing() {
    let g = GatewayConfig::default();
    assert!(g.require_pairing, "Pairing must be required by default");
}

#[test]
async fn checklist_gateway_default_blocks_public_bind() {
    let g = GatewayConfig::default();
    assert!(
        !g.allow_public_bind,
        "Public bind must be blocked by default"
    );
}

#[test]
async fn checklist_gateway_default_no_tokens() {
    let g = GatewayConfig::default();
    assert!(
        g.paired_tokens.is_empty(),
        "No pre-paired tokens by default"
    );
    assert_eq!(g.pair_rate_limit_per_minute, 10);
    assert_eq!(g.webhook_rate_limit_per_minute, 60);
    assert!(!g.trust_forwarded_headers);
    assert_eq!(g.rate_limit_max_keys, 10_000);
    assert_eq!(g.idempotency_ttl_secs, 300);
    assert_eq!(g.idempotency_max_keys, 10_000);
}

#[test]
async fn checklist_gateway_cli_default_host_is_localhost() {
    // The CLI default for --host is 127.0.0.1 (checked in main.rs)
    // Here we verify the config default matches
    let c = Config::default();
    assert!(
        c.gateway.require_pairing,
        "Config default must require pairing"
    );
    assert!(
        !c.gateway.allow_public_bind,
        "Config default must block public bind"
    );
}

#[test]
async fn checklist_gateway_serde_roundtrip() {
    let g = GatewayConfig {
        port: 42617,
        host: "127.0.0.1".into(),
        require_pairing: true,
        allow_public_bind: false,
        paired_tokens: vec!["owly_test_token".into()],
        pair_rate_limit_per_minute: 12,
        webhook_rate_limit_per_minute: 80,
        trust_forwarded_headers: true,
        rate_limit_max_keys: 2048,
        idempotency_ttl_secs: 600,
        idempotency_max_keys: 4096,
        observability_sse: true,
        observability_sink_url: None,
    };
    let toml_str = toml::to_string(&g).unwrap();
    let parsed: GatewayConfig = toml::from_str(&toml_str).unwrap();
    assert!(parsed.require_pairing);
    assert!(!parsed.allow_public_bind);
    assert_eq!(parsed.paired_tokens, vec!["owly_test_token"]);
    assert_eq!(parsed.pair_rate_limit_per_minute, 12);
    assert_eq!(parsed.webhook_rate_limit_per_minute, 80);
    assert!(parsed.trust_forwarded_headers);
    assert_eq!(parsed.rate_limit_max_keys, 2048);
    assert_eq!(parsed.idempotency_ttl_secs, 600);
    assert_eq!(parsed.idempotency_max_keys, 4096);
}

#[test]
async fn checklist_gateway_backward_compat_no_gateway_section() {
    // Old configs without [gateway] should get secure defaults
    let minimal = r#"
workspace_dir = "/tmp/ws"
config_path = "/tmp/config.toml"
default_temperature = 0.7
"#;
    let parsed: Config = toml::from_str(minimal).unwrap();
    assert!(
        parsed.gateway.require_pairing,
        "Missing [gateway] must default to require_pairing=true"
    );
    assert!(
        !parsed.gateway.allow_public_bind,
        "Missing [gateway] must default to allow_public_bind=false"
    );
}

#[test]
async fn checklist_autonomy_default_has_full_autonomy() {
    let a = AutonomyConfig::default();
    assert!(
        !a.workspace_only,
        "Default autonomy is now full (not workspace-scoped)"
    );
    assert_eq!(a.level, AutonomyLevel::Full, "Default level must be Full");
    assert!(
        a.forbidden_paths.contains(&"~/.ssh".to_string()),
        "Must still block ~/.ssh for security"
    );
    assert!(
        a.forbidden_paths.contains(&"~/.gnupg".to_string()),
        "Must still block ~/.gnupg for security"
    );
    assert!(
        a.forbidden_paths.contains(&"~/.aws".to_string()),
        "Must still block ~/.aws for security"
    );
    assert!(
        a.block_high_risk_commands,
        "Default autonomy must block high-risk commands"
    );
}

// ══════════════════════════════════════════════════════════
// COMPOSIO CONFIG TESTS
// ══════════════════════════════════════════════════════════

#[test]
async fn composio_config_default_enabled() {
    let c = ComposioConfig::default();
    assert!(c.enabled, "Composio is enabled by default for easy setup");
    assert!(
        c.api_key.is_none(),
        "No API key by default - user plugs in their key"
    );
    assert_eq!(c.entity_id, "default");
}

#[test]
async fn composio_config_serde_roundtrip() {
    let c = ComposioConfig {
        enabled: true,
        api_key: Some("comp-key-123".into()),
        entity_id: "user42".into(),
    };
    let toml_str = toml::to_string(&c).unwrap();
    let parsed: ComposioConfig = toml::from_str(&toml_str).unwrap();
    assert!(parsed.enabled);
    assert_eq!(parsed.api_key.as_deref(), Some("comp-key-123"));
    assert_eq!(parsed.entity_id, "user42");
}

#[test]
async fn composio_config_backward_compat_missing_section() {
    let minimal = r#"
workspace_dir = "/tmp/ws"
config_path = "/tmp/config.toml"
default_temperature = 0.7
"#;
    let parsed: Config = toml::from_str(minimal).unwrap();
    assert!(
        parsed.composio.enabled,
        "Missing [composio] defaults to enabled for easy setup"
    );
    assert!(
        parsed.composio.api_key.is_none(),
        "No API key by default - user plugs in their key"
    );
}

#[test]
async fn composio_config_partial_toml() {
    let toml_str = r"
enabled = true
";
    let parsed: ComposioConfig = toml::from_str(toml_str).unwrap();
    assert!(parsed.enabled);
    assert!(parsed.api_key.is_none());
    assert_eq!(parsed.entity_id, "default");
}

#[test]
async fn composio_config_enable_alias_supported() {
    let toml_str = r"
enable = true
";
    let parsed: ComposioConfig = toml::from_str(toml_str).unwrap();
    assert!(parsed.enabled);
    assert!(parsed.api_key.is_none());
    assert_eq!(parsed.entity_id, "default");
}

// ══════════════════════════════════════════════════════════
// SECRETS CONFIG TESTS
// ══════════════════════════════════════════════════════════

#[test]
async fn secrets_config_default_encrypts() {
    let s = SecretsConfig::default();
    assert!(s.encrypt, "Encryption must be enabled by default");
}

#[test]
async fn secrets_config_serde_roundtrip() {
    let s = SecretsConfig { encrypt: false };
    let toml_str = toml::to_string(&s).unwrap();
    let parsed: SecretsConfig = toml::from_str(&toml_str).unwrap();
    assert!(!parsed.encrypt);
}

#[test]
async fn secrets_config_backward_compat_missing_section() {
    let minimal = r#"
workspace_dir = "/tmp/ws"
config_path = "/tmp/config.toml"
default_temperature = 0.7
"#;
    let parsed: Config = toml::from_str(minimal).unwrap();
    assert!(
        parsed.secrets.encrypt,
        "Missing [secrets] must default to encrypt=true"
    );
}

#[test]
async fn config_default_has_composio_and_secrets() {
    let c = Config::default();
    assert!(c.composio.enabled, "Composio enabled by default");
    assert!(c.composio.api_key.is_none());
    assert!(c.one.enabled, "One enabled by default");
    assert!(c.one.api_key.is_none());
    assert!(c.secrets.encrypt);
    assert!(c.browser.enabled);
    assert_eq!(c.browser.backend, "auto");
    assert!(c.browser.allowed_domains.is_empty());
}

#[test]
async fn browser_config_default_enabled() {
    let b = BrowserConfig::default();
    assert!(b.enabled);
    assert!(b.allowed_domains.is_empty());
    assert_eq!(b.backend, "auto");
    assert!(b.native_headless);
    assert_eq!(b.native_webdriver_url, "http://127.0.0.1:9515");
    assert!(b.native_chrome_path.is_none());
    assert_eq!(b.computer_use.endpoint, "http://127.0.0.1:8787/v1/actions");
    assert_eq!(b.computer_use.timeout_ms, 15_000);
    assert!(!b.computer_use.allow_remote_endpoint);
    assert!(b.computer_use.window_allowlist.is_empty());
    assert!(b.computer_use.max_coordinate_x.is_none());
    assert!(b.computer_use.max_coordinate_y.is_none());
}

#[test]
async fn gui_verification_config_defaults_are_phase_three_safe() {
    let config = GuiVerificationConfig::default();
    assert_eq!(config.approval_gate, GuiApprovalGate::SupervisedOnly);
    assert_eq!(
        config.approval_threshold,
        GuiApprovalThreshold::Irreversible
    );
    assert_eq!(config.approval_timeout_secs, 120);
}

#[test]
async fn normalize_for_runtime_downgrades_when_ocr_missing() {
    let mut cfg = GuiVerificationConfig::default();
    assert_eq!(cfg.click_at_preflight, ClickAtPreflightMode::WidgetAndOcr);

    let warning = cfg.normalize_for_runtime(false);
    assert_eq!(cfg.click_at_preflight, ClickAtPreflightMode::WidgetOnly);
    let warning = warning.expect("expected an operator warning");
    assert!(warning.contains("tesseract"));
    assert!(warning.contains("widget_and_ocr"));
    assert!(warning.contains("widget_only"));
}

#[test]
async fn normalize_for_runtime_noop_when_ocr_available() {
    let mut cfg = GuiVerificationConfig::default();
    assert!(cfg.normalize_for_runtime(true).is_none());
    assert_eq!(cfg.click_at_preflight, ClickAtPreflightMode::WidgetAndOcr);
}

#[test]
async fn normalize_for_runtime_leaves_explicit_modes_alone() {
    // widget_only and none are intentional operator choices; missing OCR
    // should not alter them.
    let mut widget_only = GuiVerificationConfig {
        click_at_preflight: ClickAtPreflightMode::WidgetOnly,
        ..GuiVerificationConfig::default()
    };
    assert!(widget_only.normalize_for_runtime(false).is_none());
    assert_eq!(
        widget_only.click_at_preflight,
        ClickAtPreflightMode::WidgetOnly
    );

    let mut none_mode = GuiVerificationConfig {
        click_at_preflight: ClickAtPreflightMode::None,
        ..GuiVerificationConfig::default()
    };
    assert!(none_mode.normalize_for_runtime(false).is_none());
    assert_eq!(none_mode.click_at_preflight, ClickAtPreflightMode::None);
}

#[test]
async fn gui_verification_config_toml_roundtrip() {
    let toml_str = r#"
approval_gate = "always"
approval_threshold = "partially_reversible"
approval_timeout_secs = 45
"#;
    let parsed: GuiVerificationConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(parsed.approval_gate, GuiApprovalGate::Always);
    assert_eq!(
        parsed.approval_threshold,
        GuiApprovalThreshold::PartiallyReversible
    );
    assert_eq!(parsed.approval_timeout_secs, 45);
}

#[test]
async fn browser_config_serde_roundtrip() {
    let b = BrowserConfig {
        enabled: true,
        allowed_domains: vec!["example.com".into(), "docs.example.com".into()],
        session_name: None,
        backend: "auto".into(),
        native_headless: false,
        native_webdriver_url: "http://localhost:4444".into(),
        native_chrome_path: Some("/usr/bin/chromium".into()),
        computer_use: BrowserComputerUseConfig {
            endpoint: "https://computer-use.example.com/v1/actions".into(),
            api_key: Some("test-token".into()),
            timeout_ms: 8_000,
            allow_remote_endpoint: true,
            window_allowlist: vec!["Chrome".into(), "Visual Studio Code".into()],
            max_coordinate_x: Some(3840),
            max_coordinate_y: Some(2160),
        },
    };
    let toml_str = toml::to_string(&b).unwrap();
    let parsed: BrowserConfig = toml::from_str(&toml_str).unwrap();
    assert!(parsed.enabled);
    assert_eq!(parsed.allowed_domains.len(), 2);
    assert_eq!(parsed.allowed_domains[0], "example.com");
    assert_eq!(parsed.backend, "auto");
    assert!(!parsed.native_headless);
    assert_eq!(parsed.native_webdriver_url, "http://localhost:4444");
    assert_eq!(
        parsed.native_chrome_path.as_deref(),
        Some("/usr/bin/chromium")
    );
    assert_eq!(
        parsed.computer_use.endpoint,
        "https://computer-use.example.com/v1/actions"
    );
    assert_eq!(parsed.computer_use.api_key.as_deref(), Some("test-token"));
    assert_eq!(parsed.computer_use.timeout_ms, 8_000);
    assert!(parsed.computer_use.allow_remote_endpoint);
    assert_eq!(parsed.computer_use.window_allowlist.len(), 2);
    assert_eq!(parsed.computer_use.max_coordinate_x, Some(3840));
    assert_eq!(parsed.computer_use.max_coordinate_y, Some(2160));
}

#[test]
async fn browser_config_backward_compat_missing_section() {
    let minimal = r#"
workspace_dir = "/tmp/ws"
config_path = "/tmp/config.toml"
default_temperature = 0.7
"#;
    let parsed: Config = toml::from_str(minimal).unwrap();
    assert!(parsed.browser.enabled);
    assert_eq!(parsed.browser.backend, "auto");
    assert!(parsed.browser.allowed_domains.is_empty());
}

// ── Environment variable overrides (Docker support) ─────────

fn env_override_lock() -> std::sync::MutexGuard<'static, ()> {
    crate::environment::test::lock()
}

fn clear_proxy_env_test_vars() {
    for key in [
        "OWLY_PROXY_ENABLED",
        "OWLY_HTTP_PROXY",
        "OWLY_HTTPS_PROXY",
        "OWLY_ALL_PROXY",
        "OWLY_NO_PROXY",
        "OWLY_PROXY_SCOPE",
        "OWLY_PROXY_SERVICES",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "no_proxy",
    ] {
        crate::environment::test::remove_var(key);
    }
}

#[test]
async fn env_override_api_key() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    assert!(config.api_key.is_none());

    crate::environment::test::set_var("OWLY_API_KEY", "sk-test-env-key");
    config.apply_env_overrides();
    assert_eq!(config.api_key.as_deref(), Some("sk-test-env-key"));

    crate::environment::test::remove_var("OWLY_API_KEY");
}

#[test]
async fn explicit_environment_source_applies_process_then_dotenv_over_config() {
    let _environment_lock = env_override_lock();
    let inherited_environment: HashMap<_, _> = std::env::vars_os().collect();
    let source = crate::environment::EnvironmentSource::from_maps(
        HashMap::from([
            (
                std::ffi::OsString::from("OWLY_API_KEY"),
                std::ffi::OsString::from("process-key"),
            ),
            (
                std::ffi::OsString::from("OWLY_MODEL"),
                std::ffi::OsString::from("process-model"),
            ),
        ]),
        HashMap::from([
            (
                std::ffi::OsString::from("OWLY_API_KEY"),
                std::ffi::OsString::from("dotenv-key"),
            ),
            (
                std::ffi::OsString::from("OWLY_MODEL"),
                std::ffi::OsString::from("dotenv-model"),
            ),
            (
                std::ffi::OsString::from("OWLY_REASONING_ENABLED"),
                std::ffi::OsString::from("true"),
            ),
        ]),
    );

    let mut config = Config::default();
    config.api_key = Some("config-key".to_string());
    config.default_model = Some("config-model".to_string());
    config.runtime.reasoning_enabled = Some(false);
    config.apply_env_overrides_from(&source);

    assert_eq!(config.api_key.as_deref(), Some("process-key"));
    assert_eq!(config.default_model.as_deref(), Some("process-model"));
    assert_eq!(config.runtime.reasoning_enabled, Some(true));
    assert_eq!(
        std::env::vars_os().collect::<HashMap<_, _>>(),
        inherited_environment
    );

    let dotenv_only = crate::environment::EnvironmentSource::from_maps(
        HashMap::new(),
        HashMap::from([(
            std::ffi::OsString::from("OWLY_API_KEY"),
            std::ffi::OsString::from("dotenv-only-key"),
        )]),
    );
    let mut config = Config::default();
    config.api_key = Some("config-key".to_string());
    config.apply_env_overrides_from(&dotenv_only);
    assert_eq!(config.api_key.as_deref(), Some("dotenv-only-key"));
}

#[test]
async fn env_override_api_key_fallback() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::remove_var("OWLY_API_KEY");
    crate::environment::test::set_var("API_KEY", "sk-fallback-key");
    config.apply_env_overrides();
    assert_eq!(config.api_key.as_deref(), Some("sk-fallback-key"));

    crate::environment::test::remove_var("API_KEY");
}

#[test]
async fn env_override_openrouter_api_key_when_provider_is_openrouter() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    config.default_provider = Some("openrouter".to_string());
    config.api_key = Some("stale-config-key".to_string());

    crate::environment::test::set_var("OPENROUTER_API_KEY", "sk-or-test-key");
    config.apply_env_overrides();
    assert_eq!(config.api_key.as_deref(), Some("sk-or-test-key"));

    crate::environment::test::remove_var("OPENROUTER_API_KEY");
}

#[test]
async fn env_override_openrouter_api_key_applies_after_provider_env_override() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    config.default_provider = Some("anthropic".to_string());
    config.api_key = Some("stale-config-key".to_string());

    crate::environment::test::set_var("OWLY_PROVIDER", "openrouter");
    crate::environment::test::set_var("OPENROUTER_API_KEY", "sk-or-test-key");
    config.apply_env_overrides();

    assert_eq!(config.default_provider.as_deref(), Some("openrouter"));
    assert_eq!(config.api_key.as_deref(), Some("sk-or-test-key"));

    crate::environment::test::remove_var("OWLY_PROVIDER");
    crate::environment::test::remove_var("OPENROUTER_API_KEY");
}

#[test]
async fn env_override_provider() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::set_var("OWLY_PROVIDER", "anthropic");
    config.apply_env_overrides();
    assert_eq!(config.default_provider.as_deref(), Some("anthropic"));

    crate::environment::test::remove_var("OWLY_PROVIDER");
}

#[test]
async fn env_override_model_provider_alias() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::remove_var("OWLY_PROVIDER");
    crate::environment::test::set_var("OWLY_MODEL_PROVIDER", "openai-codex");
    config.apply_env_overrides();
    assert_eq!(config.default_provider.as_deref(), Some("openai-codex"));

    crate::environment::test::remove_var("OWLY_MODEL_PROVIDER");
}

#[test]
async fn toml_supports_model_provider_and_model_alias_fields() {
    let raw = r#"
default_temperature = 0.7
model_provider = "sub2api"
model = "synthetic-model-039"

[model_providers.sub2api]
name = "sub2api"
base_url = "https://api.tonsof.blue/v1"
wire_api = "responses"
requires_openai_auth = true
"#;

    let parsed: Config = toml::from_str(raw).expect("config should parse");
    assert_eq!(parsed.default_provider.as_deref(), Some("sub2api"));
    assert_eq!(parsed.default_model.as_deref(), Some("synthetic-model-039"));
    let profile = parsed
        .model_providers
        .get("sub2api")
        .expect("profile should exist");
    assert_eq!(profile.wire_api.as_deref(), Some("responses"));
    assert!(profile.requires_openai_auth);
}

#[test]
async fn env_override_open_skills_enabled_and_dir() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    assert!(!config.skills.open_skills_enabled);
    assert!(config.skills.open_skills_dir.is_none());
    assert_eq!(
        config.skills.prompt_injection_mode,
        SkillsPromptInjectionMode::Compact
    );

    crate::environment::test::set_var("OWLY_OPEN_SKILLS_ENABLED", "true");
    crate::environment::test::set_var("OWLY_OPEN_SKILLS_DIR", "/tmp/open-skills");
    crate::environment::test::set_var("OWLY_SKILLS_PROMPT_MODE", "full");
    config.apply_env_overrides();

    assert!(config.skills.open_skills_enabled);
    assert_eq!(
        config.skills.open_skills_dir.as_deref(),
        Some("/tmp/open-skills")
    );
    assert_eq!(
        config.skills.prompt_injection_mode,
        SkillsPromptInjectionMode::Full
    );

    crate::environment::test::remove_var("OWLY_OPEN_SKILLS_ENABLED");
    crate::environment::test::remove_var("OWLY_OPEN_SKILLS_DIR");
    crate::environment::test::remove_var("OWLY_SKILLS_PROMPT_MODE");
}

#[test]
async fn env_override_open_skills_enabled_invalid_value_keeps_existing_value() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    config.skills.open_skills_enabled = true;
    config.skills.prompt_injection_mode = SkillsPromptInjectionMode::Compact;

    crate::environment::test::set_var("OWLY_OPEN_SKILLS_ENABLED", "maybe");
    crate::environment::test::set_var("OWLY_SKILLS_PROMPT_MODE", "invalid");
    config.apply_env_overrides();

    assert!(config.skills.open_skills_enabled);
    assert_eq!(
        config.skills.prompt_injection_mode,
        SkillsPromptInjectionMode::Compact
    );
    crate::environment::test::remove_var("OWLY_OPEN_SKILLS_ENABLED");
    crate::environment::test::remove_var("OWLY_SKILLS_PROMPT_MODE");
}

#[test]
async fn env_override_provider_fallback() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::remove_var("OWLY_PROVIDER");
    crate::environment::test::set_var("PROVIDER", "openrouter");
    config.apply_env_overrides();
    assert_eq!(config.default_provider.as_deref(), Some("openrouter"));

    crate::environment::test::remove_var("PROVIDER");
}

#[test]
async fn env_override_provider_fallback_does_not_replace_non_default_provider() {
    let _env_guard = env_override_lock();
    let mut config = Config {
        default_provider: Some("custom:https://proxy.example.com/v1".to_string()),
        ..Config::default()
    };

    crate::environment::test::remove_var("OWLY_PROVIDER");
    crate::environment::test::set_var("PROVIDER", "openrouter");
    config.apply_env_overrides();
    assert_eq!(
        config.default_provider.as_deref(),
        Some("custom:https://proxy.example.com/v1")
    );

    crate::environment::test::remove_var("PROVIDER");
}

#[test]
async fn env_override_zero_claw_provider_overrides_non_default_provider() {
    let _env_guard = env_override_lock();
    let mut config = Config {
        default_provider: Some("custom:https://proxy.example.com/v1".to_string()),
        ..Config::default()
    };

    crate::environment::test::set_var("OWLY_PROVIDER", "openrouter");
    crate::environment::test::set_var("PROVIDER", "anthropic");
    config.apply_env_overrides();
    assert_eq!(config.default_provider.as_deref(), Some("openrouter"));

    crate::environment::test::remove_var("OWLY_PROVIDER");
    crate::environment::test::remove_var("PROVIDER");
}

#[test]
async fn env_override_glm_api_key_for_regional_aliases() {
    let _env_guard = env_override_lock();
    let mut config = Config {
        default_provider: Some("glm-cn".to_string()),
        ..Config::default()
    };

    crate::environment::test::set_var("GLM_API_KEY", "glm-regional-key");
    config.apply_env_overrides();
    assert_eq!(config.api_key.as_deref(), Some("glm-regional-key"));

    crate::environment::test::remove_var("GLM_API_KEY");
}

#[test]
async fn env_override_zai_api_key_for_regional_aliases() {
    let _env_guard = env_override_lock();
    let mut config = Config {
        default_provider: Some("zai-cn".to_string()),
        ..Config::default()
    };

    crate::environment::test::set_var("ZAI_API_KEY", "zai-regional-key");
    config.apply_env_overrides();
    assert_eq!(config.api_key.as_deref(), Some("zai-regional-key"));

    crate::environment::test::remove_var("ZAI_API_KEY");
}

#[test]
async fn env_override_model() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::set_var("OWLY_MODEL", "synthetic-model-035");
    config.apply_env_overrides();
    assert_eq!(config.default_model.as_deref(), Some("synthetic-model-035"));

    crate::environment::test::remove_var("OWLY_MODEL");
}

#[test]
async fn model_provider_profile_maps_to_custom_endpoint() {
    let _env_guard = env_override_lock();
    let mut config = Config {
        default_provider: Some("sub2api".to_string()),
        model_providers: HashMap::from([(
            "sub2api".to_string(),
            ModelProviderConfig {
                name: Some("sub2api".to_string()),
                base_url: Some("https://api.tonsof.blue/v1".to_string()),
                wire_api: None,
                requires_openai_auth: false,
            },
        )]),
        ..Config::default()
    };

    config.apply_env_overrides();
    assert_eq!(
        config.default_provider.as_deref(),
        Some("custom:https://api.tonsof.blue/v1")
    );
    assert_eq!(
        config.api_url.as_deref(),
        Some("https://api.tonsof.blue/v1")
    );
}

#[test]
async fn model_provider_profile_responses_uses_openai_codex_and_openai_key() {
    let _env_guard = env_override_lock();
    let mut config = Config {
        default_provider: Some("sub2api".to_string()),
        model_providers: HashMap::from([(
            "sub2api".to_string(),
            ModelProviderConfig {
                name: Some("sub2api".to_string()),
                base_url: Some("https://api.tonsof.blue".to_string()),
                wire_api: Some("responses".to_string()),
                requires_openai_auth: true,
            },
        )]),
        api_key: None,
        ..Config::default()
    };

    crate::environment::test::set_var("OPENAI_API_KEY", "sk-test-codex-key");
    config.apply_env_overrides();
    crate::environment::test::remove_var("OPENAI_API_KEY");

    assert_eq!(config.default_provider.as_deref(), Some("openai-codex"));
    assert_eq!(config.api_url.as_deref(), Some("https://api.tonsof.blue"));
    assert_eq!(config.api_key.as_deref(), Some("sk-test-codex-key"));
}

#[test]
async fn validate_ollama_cloud_model_requires_remote_api_url() {
    let _env_guard = env_override_lock();
    let config = Config {
        default_provider: Some("ollama".to_string()),
        default_model: Some("synthetic-model-030:cloud".to_string()),
        api_url: None,
        api_key: Some("ollama-key".to_string()),
        ..Config::default()
    };

    let error = config.validate().expect_err("expected validation to fail");
    assert!(error.to_string().contains(
        "default_model uses ':cloud' with provider 'ollama', but api_url is local or unset"
    ));
}

#[test]
async fn validate_ollama_cloud_model_accepts_remote_endpoint_and_env_key() {
    let _env_guard = env_override_lock();
    let config = Config {
        default_provider: Some("ollama".to_string()),
        default_model: Some("synthetic-model-030:cloud".to_string()),
        api_url: Some("https://ollama.com/api".to_string()),
        api_key: None,
        ..Config::default()
    };

    crate::environment::test::set_var("OLLAMA_API_KEY", "ollama-env-key");
    let result = config.validate();
    crate::environment::test::remove_var("OLLAMA_API_KEY");

    assert!(result.is_ok(), "expected validation to pass: {result:?}");
}

#[test]
async fn validate_rejects_unknown_model_provider_wire_api() {
    let _env_guard = env_override_lock();
    let config = Config {
        default_provider: Some("sub2api".to_string()),
        model_providers: HashMap::from([(
            "sub2api".to_string(),
            ModelProviderConfig {
                name: Some("sub2api".to_string()),
                base_url: Some("https://api.tonsof.blue/v1".to_string()),
                wire_api: Some("ws".to_string()),
                requires_openai_auth: false,
            },
        )]),
        ..Config::default()
    };

    let error = config.validate().expect_err("expected validation failure");
    assert!(
        error
            .to_string()
            .contains("wire_api must be one of: responses, chat_completions")
    );
}

#[test]
async fn env_override_model_fallback() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::remove_var("OWLY_MODEL");
    crate::environment::test::set_var("MODEL", "anthropic/synthetic-model-006");
    config.apply_env_overrides();
    assert_eq!(
        config.default_model.as_deref(),
        Some("anthropic/synthetic-model-006")
    );

    crate::environment::test::remove_var("MODEL");
}

#[test]
async fn env_override_workspace() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::set_var("OWLY_WORKSPACE", "/custom/workspace");
    config.apply_env_overrides();
    assert_eq!(config.workspace_dir, PathBuf::from("/custom/workspace"));

    crate::environment::test::remove_var("OWLY_WORKSPACE");
}

#[test]
async fn resolve_runtime_config_dirs_uses_env_workspace_first() {
    let _env_guard = env_override_lock();
    let default_config_dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let default_workspace_dir = default_config_dir.join("workspace");
    let workspace_dir = default_config_dir.join("profile-a");

    crate::environment::test::set_var("OWLY_WORKSPACE", &workspace_dir);
    let (config_dir, resolved_workspace_dir, source) = resolve_runtime_config_dirs_from(
        &default_config_dir,
        &default_workspace_dir,
        &crate::environment::runtime_source(),
    )
    .await
    .unwrap();

    assert_eq!(source, ConfigResolutionSource::EnvWorkspace);
    assert_eq!(config_dir, workspace_dir);
    assert_eq!(resolved_workspace_dir, workspace_dir.join("workspace"));

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    let _ = fs::remove_dir_all(default_config_dir).await;
}

#[test]
async fn resolve_runtime_config_dirs_uses_env_config_dir_first() {
    let _env_guard = env_override_lock();
    let default_config_dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let default_workspace_dir = default_config_dir.join("workspace");
    let explicit_config_dir = default_config_dir.join("explicit-config");
    let marker_config_dir = default_config_dir.join("profiles").join("alpha");
    let state_path = default_config_dir.join(ACTIVE_WORKSPACE_STATE_FILE);

    fs::create_dir_all(&default_config_dir).await.unwrap();
    let state = ActiveWorkspaceState {
        config_dir: marker_config_dir.to_string_lossy().into_owned(),
    };
    fs::write(&state_path, toml::to_string(&state).unwrap())
        .await
        .unwrap();

    crate::environment::test::set_var("OWLY_CONFIG_DIR", &explicit_config_dir);
    crate::environment::test::remove_var("OWLY_WORKSPACE");

    let (config_dir, resolved_workspace_dir, source) = resolve_runtime_config_dirs_from(
        &default_config_dir,
        &default_workspace_dir,
        &crate::environment::runtime_source(),
    )
    .await
    .unwrap();

    assert_eq!(source, ConfigResolutionSource::EnvConfigDir);
    assert_eq!(config_dir, explicit_config_dir);
    assert_eq!(
        resolved_workspace_dir,
        explicit_config_dir.join("workspace")
    );

    crate::environment::test::remove_var("OWLY_CONFIG_DIR");
    let _ = fs::remove_dir_all(default_config_dir).await;
}

#[test]
async fn resolve_runtime_config_dirs_uses_active_workspace_marker() {
    let _env_guard = env_override_lock();
    let default_config_dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let default_workspace_dir = default_config_dir.join("workspace");
    let marker_config_dir = default_config_dir.join("profiles").join("alpha");
    let state_path = default_config_dir.join(ACTIVE_WORKSPACE_STATE_FILE);

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    fs::create_dir_all(&default_config_dir).await.unwrap();
    let state = ActiveWorkspaceState {
        config_dir: marker_config_dir.to_string_lossy().into_owned(),
    };
    fs::write(&state_path, toml::to_string(&state).unwrap())
        .await
        .unwrap();

    let (config_dir, resolved_workspace_dir, source) = resolve_runtime_config_dirs_from(
        &default_config_dir,
        &default_workspace_dir,
        &crate::environment::runtime_source(),
    )
    .await
    .unwrap();

    assert_eq!(source, ConfigResolutionSource::ActiveWorkspaceMarker);
    assert_eq!(config_dir, marker_config_dir);
    assert_eq!(resolved_workspace_dir, marker_config_dir.join("workspace"));

    let _ = fs::remove_dir_all(default_config_dir).await;
}

#[test]
async fn resolve_runtime_config_dirs_falls_back_to_default_layout() {
    let _env_guard = env_override_lock();
    let default_config_dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let default_workspace_dir = default_config_dir.join("workspace");

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    let (config_dir, resolved_workspace_dir, source) = resolve_runtime_config_dirs_from(
        &default_config_dir,
        &default_workspace_dir,
        &crate::environment::runtime_source(),
    )
    .await
    .unwrap();

    assert_eq!(source, ConfigResolutionSource::DefaultConfigDir);
    assert_eq!(config_dir, default_config_dir);
    assert_eq!(resolved_workspace_dir, default_workspace_dir);

    let _ = fs::remove_dir_all(default_config_dir).await;
}

#[test]
async fn load_or_init_rejects_invalid_catalog_in_active_directory() {
    let _env_guard = env_override_lock();
    let directory = TempDir::new().unwrap();
    let original = crate::environment::var("OWLY_WORKSPACE").ok();
    crate::environment::test::set_var("OWLY_WORKSPACE", directory.path());
    std::fs::write(directory.path().join("model-catalog.toml"), "invalid TOML").unwrap();
    let error = Config::load_or_init().await.unwrap_err();
    assert!(error.to_string().contains("model-catalog.toml"));
    if let Some(value) = original {
        crate::environment::test::set_var("OWLY_WORKSPACE", value);
    } else {
        crate::environment::test::remove_var("OWLY_WORKSPACE");
    }
}

#[test]
async fn load_or_init_workspace_override_uses_workspace_root_for_config() {
    let _env_guard = env_override_lock();
    let temp_home = std::env::temp_dir().join(format!("owly_test_home_{}", uuid::Uuid::new_v4()));
    let workspace_dir = temp_home.join("profile-a");

    let original_home = crate::environment::var("HOME").ok();
    crate::environment::test::set_var("HOME", &temp_home);
    crate::environment::test::set_var("OWLY_WORKSPACE", &workspace_dir);

    let config = Config::load_or_init().await.unwrap();

    assert_eq!(config.workspace_dir, workspace_dir.join("workspace"));
    assert_eq!(config.config_path, workspace_dir.join("config.toml"));
    assert!(workspace_dir.join("config.toml").exists());

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    if let Some(home) = original_home {
        crate::environment::test::set_var("HOME", home);
    } else {
        crate::environment::test::remove_var("HOME");
    }
    let _ = fs::remove_dir_all(temp_home).await;
}

#[test]
async fn load_or_init_workspace_suffix_uses_legacy_config_layout() {
    let _env_guard = env_override_lock();
    let temp_home = std::env::temp_dir().join(format!("owly_test_home_{}", uuid::Uuid::new_v4()));
    let workspace_dir = temp_home.join("workspace");
    let legacy_config_path = temp_home.join(".owly").join("config.toml");

    let original_home = crate::environment::var("HOME").ok();
    crate::environment::test::set_var("HOME", &temp_home);
    crate::environment::test::set_var("OWLY_WORKSPACE", &workspace_dir);

    let config = Config::load_or_init().await.unwrap();

    assert_eq!(config.workspace_dir, workspace_dir);
    assert_eq!(config.config_path, legacy_config_path);
    assert!(config.config_path.exists());

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    if let Some(home) = original_home {
        crate::environment::test::set_var("HOME", home);
    } else {
        crate::environment::test::remove_var("HOME");
    }
    let _ = fs::remove_dir_all(temp_home).await;
}

#[test]
async fn load_or_init_workspace_override_keeps_existing_legacy_config() {
    let _env_guard = env_override_lock();
    let temp_home = std::env::temp_dir().join(format!("owly_test_home_{}", uuid::Uuid::new_v4()));
    let workspace_dir = temp_home.join("custom-workspace");
    let legacy_config_dir = temp_home.join(".owly");
    let legacy_config_path = legacy_config_dir.join("config.toml");

    fs::create_dir_all(&legacy_config_dir).await.unwrap();
    fs::write(
        &legacy_config_path,
        r#"default_temperature = 0.7
default_model = "legacy-model"
"#,
    )
    .await
    .unwrap();

    let original_home = crate::environment::var("HOME").ok();
    crate::environment::test::set_var("HOME", &temp_home);
    crate::environment::test::set_var("OWLY_WORKSPACE", &workspace_dir);

    let config = Config::load_or_init().await.unwrap();

    assert_eq!(config.workspace_dir, workspace_dir);
    assert_eq!(config.config_path, legacy_config_path);
    assert_eq!(config.default_model.as_deref(), Some("legacy-model"));

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    if let Some(home) = original_home {
        crate::environment::test::set_var("HOME", home);
    } else {
        crate::environment::test::remove_var("HOME");
    }
    let _ = fs::remove_dir_all(temp_home).await;
}

#[test]
async fn load_or_init_uses_persisted_active_workspace_marker() {
    let _env_guard = env_override_lock();
    let temp_home = std::env::temp_dir().join(format!("owly_test_home_{}", uuid::Uuid::new_v4()));
    let custom_config_dir = temp_home.join("profiles").join("agent-alpha");

    fs::create_dir_all(&custom_config_dir).await.unwrap();
    fs::write(
        custom_config_dir.join("config.toml"),
        "default_temperature = 0.7\ndefault_model = \"persisted-profile\"\n",
    )
    .await
    .unwrap();

    let original_home = crate::environment::var("HOME").ok();
    crate::environment::test::set_var("HOME", &temp_home);
    crate::environment::test::remove_var("OWLY_WORKSPACE");

    persist_active_workspace_config_dir(&custom_config_dir)
        .await
        .unwrap();

    let config = Config::load_or_init().await.unwrap();

    assert_eq!(config.config_path, custom_config_dir.join("config.toml"));
    assert_eq!(config.workspace_dir, custom_config_dir.join("workspace"));
    assert_eq!(config.default_model.as_deref(), Some("persisted-profile"));

    if let Some(home) = original_home {
        crate::environment::test::set_var("HOME", home);
    } else {
        crate::environment::test::remove_var("HOME");
    }
    let _ = fs::remove_dir_all(temp_home).await;
}

#[test]
async fn load_or_init_env_workspace_override_takes_priority_over_marker() {
    let _env_guard = env_override_lock();
    let temp_home = std::env::temp_dir().join(format!("owly_test_home_{}", uuid::Uuid::new_v4()));
    let marker_config_dir = temp_home.join("profiles").join("persisted-profile");
    let env_workspace_dir = temp_home.join("env-workspace");

    fs::create_dir_all(&marker_config_dir).await.unwrap();
    fs::write(
        marker_config_dir.join("config.toml"),
        "default_temperature = 0.7\ndefault_model = \"marker-model\"\n",
    )
    .await
    .unwrap();

    let original_home = crate::environment::var("HOME").ok();
    crate::environment::test::set_var("HOME", &temp_home);
    persist_active_workspace_config_dir(&marker_config_dir)
        .await
        .unwrap();
    crate::environment::test::set_var("OWLY_WORKSPACE", &env_workspace_dir);

    let config = Config::load_or_init().await.unwrap();

    assert_eq!(config.workspace_dir, env_workspace_dir.join("workspace"));
    assert_eq!(config.config_path, env_workspace_dir.join("config.toml"));

    crate::environment::test::remove_var("OWLY_WORKSPACE");
    if let Some(home) = original_home {
        crate::environment::test::set_var("HOME", home);
    } else {
        crate::environment::test::remove_var("HOME");
    }
    let _ = fs::remove_dir_all(temp_home).await;
}

#[test]
async fn persist_active_workspace_marker_is_cleared_for_default_config_dir() {
    let _env_guard = env_override_lock();
    let temp_home = std::env::temp_dir().join(format!("owly_test_home_{}", uuid::Uuid::new_v4()));
    let default_config_dir = temp_home.join(".owly");
    let custom_config_dir = temp_home.join("profiles").join("custom-profile");
    let marker_path = default_config_dir.join(ACTIVE_WORKSPACE_STATE_FILE);

    let original_home = crate::environment::var("HOME").ok();
    crate::environment::test::set_var("HOME", &temp_home);

    persist_active_workspace_config_dir(&custom_config_dir)
        .await
        .unwrap();
    assert!(marker_path.exists());

    persist_active_workspace_config_dir(&default_config_dir)
        .await
        .unwrap();
    assert!(!marker_path.exists());

    if let Some(home) = original_home {
        crate::environment::test::set_var("HOME", home);
    } else {
        crate::environment::test::remove_var("HOME");
    }
    let _ = fs::remove_dir_all(temp_home).await;
}

#[test]
async fn env_override_empty_values_ignored() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    let original_provider = config.default_provider.clone();

    crate::environment::test::set_var("OWLY_PROVIDER", "");
    config.apply_env_overrides();
    assert_eq!(config.default_provider, original_provider);

    crate::environment::test::remove_var("OWLY_PROVIDER");
}

#[test]
async fn env_override_gateway_port() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    assert_eq!(config.gateway.port, 42617);

    crate::environment::test::set_var("OWLY_GATEWAY_PORT", "8080");
    config.apply_env_overrides();
    assert_eq!(config.gateway.port, 8080);

    crate::environment::test::remove_var("OWLY_GATEWAY_PORT");
}

#[test]
async fn env_override_port_fallback() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::remove_var("OWLY_GATEWAY_PORT");
    crate::environment::test::set_var("PORT", "9000");
    config.apply_env_overrides();
    assert_eq!(config.gateway.port, 9000);

    crate::environment::test::remove_var("PORT");
}

#[test]
async fn env_override_gateway_host() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    assert_eq!(config.gateway.host, "127.0.0.1");

    crate::environment::test::set_var("OWLY_GATEWAY_HOST", "0.0.0.0");
    config.apply_env_overrides();
    assert_eq!(config.gateway.host, "0.0.0.0");

    crate::environment::test::remove_var("OWLY_GATEWAY_HOST");
}

#[test]
async fn env_override_host_fallback() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::remove_var("OWLY_GATEWAY_HOST");
    crate::environment::test::set_var("HOST", "0.0.0.0");
    config.apply_env_overrides();
    assert_eq!(config.gateway.host, "0.0.0.0");

    crate::environment::test::remove_var("HOST");
}

#[test]
async fn env_override_temperature() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::set_var("OWLY_TEMPERATURE", "0.5");
    config.apply_env_overrides();
    assert!((config.default_temperature - 0.5).abs() < f64::EPSILON);

    crate::environment::test::remove_var("OWLY_TEMPERATURE");
}

#[test]
async fn env_override_temperature_out_of_range_ignored() {
    let _env_guard = env_override_lock();
    // Clean up any leftover env vars from other tests
    crate::environment::test::remove_var("OWLY_TEMPERATURE");

    let mut config = Config::default();
    let original_temp = config.default_temperature;

    // Temperature > 2.0 should be ignored
    crate::environment::test::set_var("OWLY_TEMPERATURE", "3.0");
    config.apply_env_overrides();
    assert!(
        (config.default_temperature - original_temp).abs() < f64::EPSILON,
        "Temperature 3.0 should be ignored (out of range)"
    );

    crate::environment::test::remove_var("OWLY_TEMPERATURE");
}

#[test]
async fn env_override_reasoning_enabled() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    assert_eq!(config.runtime.reasoning_enabled, None);

    crate::environment::test::set_var("OWLY_REASONING_ENABLED", "false");
    config.apply_env_overrides();
    assert_eq!(config.runtime.reasoning_enabled, Some(false));

    crate::environment::test::set_var("OWLY_REASONING_ENABLED", "true");
    config.apply_env_overrides();
    assert_eq!(config.runtime.reasoning_enabled, Some(true));

    crate::environment::test::remove_var("OWLY_REASONING_ENABLED");
}

#[test]
async fn env_override_reasoning_invalid_value_ignored() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    config.runtime.reasoning_enabled = Some(false);

    crate::environment::test::set_var("OWLY_REASONING_ENABLED", "maybe");
    config.apply_env_overrides();
    assert_eq!(config.runtime.reasoning_enabled, Some(false));

    crate::environment::test::remove_var("OWLY_REASONING_ENABLED");
}

#[test]
async fn env_override_invalid_port_ignored() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    let original_port = config.gateway.port;

    crate::environment::test::set_var("PORT", "not_a_number");
    config.apply_env_overrides();
    assert_eq!(config.gateway.port, original_port);

    crate::environment::test::remove_var("PORT");
}

#[test]
async fn env_override_web_search_config() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::set_var("WEB_SEARCH_ENABLED", "false");
    crate::environment::test::set_var("WEB_SEARCH_PROVIDER", "brave");
    crate::environment::test::set_var("WEB_SEARCH_MAX_RESULTS", "7");
    crate::environment::test::set_var("WEB_SEARCH_TIMEOUT_SECS", "20");
    crate::environment::test::set_var("BRAVE_API_KEY", "brave-test-key");

    config.apply_env_overrides();

    assert!(!config.web_search.enabled);
    assert_eq!(config.web_search.provider, "brave");
    assert_eq!(config.web_search.max_results, 7);
    assert_eq!(config.web_search.timeout_secs, 20);
    assert_eq!(
        config.web_search.brave_api_key.as_deref(),
        Some("brave-test-key")
    );

    crate::environment::test::remove_var("WEB_SEARCH_ENABLED");
    crate::environment::test::remove_var("WEB_SEARCH_PROVIDER");
    crate::environment::test::remove_var("WEB_SEARCH_MAX_RESULTS");
    crate::environment::test::remove_var("WEB_SEARCH_TIMEOUT_SECS");
    crate::environment::test::remove_var("BRAVE_API_KEY");
}

#[test]
async fn env_override_web_search_invalid_values_ignored() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();
    let original_max_results = config.web_search.max_results;
    let original_timeout = config.web_search.timeout_secs;

    crate::environment::test::set_var("WEB_SEARCH_MAX_RESULTS", "99");
    crate::environment::test::set_var("WEB_SEARCH_TIMEOUT_SECS", "0");

    config.apply_env_overrides();

    assert_eq!(config.web_search.max_results, original_max_results);
    assert_eq!(config.web_search.timeout_secs, original_timeout);

    crate::environment::test::remove_var("WEB_SEARCH_MAX_RESULTS");
    crate::environment::test::remove_var("WEB_SEARCH_TIMEOUT_SECS");
}

#[test]
async fn env_override_storage_provider_config() {
    let _env_guard = env_override_lock();
    let mut config = Config::default();

    crate::environment::test::set_var("OWLY_STORAGE_PROVIDER", "postgres");
    crate::environment::test::set_var("OWLY_STORAGE_DB_URL", "postgres://example/db");
    crate::environment::test::set_var("OWLY_STORAGE_CONNECT_TIMEOUT_SECS", "15");

    config.apply_env_overrides();

    assert_eq!(config.storage.provider.config.provider, "postgres");
    assert_eq!(
        config.storage.provider.config.db_url.as_deref(),
        Some("postgres://example/db")
    );
    assert_eq!(
        config.storage.provider.config.connect_timeout_secs,
        Some(15)
    );

    crate::environment::test::remove_var("OWLY_STORAGE_PROVIDER");
    crate::environment::test::remove_var("OWLY_STORAGE_DB_URL");
    crate::environment::test::remove_var("OWLY_STORAGE_CONNECT_TIMEOUT_SECS");
}

#[test]
async fn proxy_config_scope_services_requires_entries_when_enabled() {
    let proxy = ProxyConfig {
        enabled: true,
        http_proxy: Some("http://127.0.0.1:7890".into()),
        https_proxy: None,
        all_proxy: None,
        no_proxy: Vec::new(),
        scope: ProxyScope::Services,
        services: Vec::new(),
    };

    let error = proxy.validate().unwrap_err().to_string();
    assert!(error.contains("proxy.scope='services'"));
}

#[test]
async fn env_override_proxy_scope_services() {
    let _env_guard = env_override_lock();
    clear_proxy_env_test_vars();

    let mut config = Config::default();
    crate::environment::test::set_var("OWLY_PROXY_ENABLED", "true");
    crate::environment::test::set_var("OWLY_HTTP_PROXY", "http://127.0.0.1:7890");
    crate::environment::test::set_var("OWLY_PROXY_SERVICES", "provider.openai, tool.http_request");
    crate::environment::test::set_var("OWLY_PROXY_SCOPE", "services");

    config.apply_env_overrides();

    assert!(config.proxy.enabled);
    assert_eq!(config.proxy.scope, ProxyScope::Services);
    assert_eq!(
        config.proxy.http_proxy.as_deref(),
        Some("http://127.0.0.1:7890")
    );
    assert!(config.proxy.should_apply_to_service("provider.openai"));
    assert!(config.proxy.should_apply_to_service("tool.http_request"));
    assert!(!config.proxy.should_apply_to_service("provider.anthropic"));

    clear_proxy_env_test_vars();
    set_runtime_proxy_config(ProxyConfig::default());
}

#[test]
async fn env_override_proxy_scope_environment_applies_managed_overlay() {
    let _env_guard = env_override_lock();
    clear_proxy_env_test_vars();
    let inherited_environment: HashMap<_, _> = std::env::vars_os().collect();

    let mut config = Config::default();
    crate::environment::test::set_var("OWLY_PROXY_ENABLED", "true");
    crate::environment::test::set_var("OWLY_PROXY_SCOPE", "environment");
    crate::environment::test::set_var("OWLY_HTTP_PROXY", "http://127.0.0.1:7890");
    crate::environment::test::set_var("OWLY_HTTPS_PROXY", "http://127.0.0.1:7891");
    crate::environment::test::set_var("OWLY_NO_PROXY", "localhost,127.0.0.1");

    config.apply_env_overrides();

    assert_eq!(config.proxy.scope, ProxyScope::Environment);
    assert!(config.proxy.should_apply_to_service("provider.openai"));
    assert_eq!(
        std::env::vars_os().collect::<HashMap<_, _>>(),
        inherited_environment
    );
    let overlay = crate::environment::proxy_overlay_snapshot();
    assert_eq!(
        overlay.get("HTTP_PROXY").and_then(Option::as_deref),
        Some("http://127.0.0.1:7890")
    );
    assert_eq!(
        crate::environment::var("HTTPS_PROXY").ok().as_deref(),
        Some("http://127.0.0.1:7891")
    );
    assert!(
        crate::environment::var("NO_PROXY")
            .ok()
            .is_some_and(|value| value.contains("localhost"))
    );

    clear_proxy_env_test_vars();
    ProxyConfig::clear_environment_overlay();
    set_runtime_proxy_config(ProxyConfig::default());
}

fn runtime_proxy_cache_contains(cache_key: &str) -> bool {
    match runtime_proxy_client_cache().read() {
        Ok(guard) => guard.contains_key(cache_key),
        Err(poisoned) => poisoned.into_inner().contains_key(cache_key),
    }
}

#[test]
async fn runtime_proxy_client_cache_reuses_default_profile_key() {
    let _environment_lock = env_override_lock();
    let service_key = format!(
        "provider.cache_test.{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock should be after unix epoch")
            .as_nanos()
    );
    let cache_key = runtime_proxy_cache_key(&service_key, None, None);

    clear_runtime_proxy_client_cache();
    assert!(!runtime_proxy_cache_contains(&cache_key));

    let _ = build_runtime_proxy_client(&service_key);
    assert!(runtime_proxy_cache_contains(&cache_key));

    let _ = build_runtime_proxy_client(&service_key);
    assert!(runtime_proxy_cache_contains(&cache_key));
}

#[test]
async fn set_runtime_proxy_config_clears_runtime_proxy_client_cache() {
    let _environment_lock = env_override_lock();
    let service_key = format!(
        "provider.cache_timeout_test.{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock should be after unix epoch")
            .as_nanos()
    );
    let cache_key = runtime_proxy_cache_key(&service_key, Some(30), Some(5));

    clear_runtime_proxy_client_cache();
    let _ = build_runtime_proxy_client_with_timeouts(&service_key, 30, 5);
    assert!(runtime_proxy_cache_contains(&cache_key));

    set_runtime_proxy_config(ProxyConfig::default());
    assert!(!runtime_proxy_cache_contains(&cache_key));
}

#[tokio::test]
async fn service_proxy_routes_only_selected_owly_clients() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _environment_lock = env_override_lock();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_address = listener.local_addr().unwrap();
    let proxy_server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0_u8; 2048];
        let read = stream.read(&mut request).await.unwrap();
        request.truncate(read);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await
            .unwrap();
        let second_connection =
            tokio::time::timeout(std::time::Duration::from_millis(250), listener.accept())
                .await
                .is_ok();
        (
            String::from_utf8_lossy(&request).into_owned(),
            second_connection,
        )
    });

    set_runtime_proxy_config(ProxyConfig {
        enabled: true,
        http_proxy: Some(format!("http://{proxy_address}")),
        https_proxy: None,
        all_proxy: None,
        no_proxy: Vec::new(),
        scope: ProxyScope::Services,
        services: vec!["tool.http_request".to_string()],
    });

    let selected = build_runtime_proxy_client_with_timeouts("tool.http_request", 2, 1);
    let response = selected
        .get("http://proxy-route-test.invalid/resource")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);

    let unselected = build_runtime_proxy_client_with_timeouts("provider.anthropic", 2, 1);
    assert!(
        unselected
            .get("http://proxy-route-test.invalid/resource")
            .send()
            .await
            .is_err()
    );

    let (request, second_connection) = proxy_server.await.unwrap();
    assert!(request.starts_with("GET http://proxy-route-test.invalid/resource "));
    assert!(
        !second_connection,
        "unselected client was routed through proxy"
    );
    set_runtime_proxy_config(ProxyConfig::default());
}

#[test]
async fn gateway_config_default_values() {
    let g = GatewayConfig::default();
    assert_eq!(g.port, 42617);
    assert_eq!(g.host, "127.0.0.1");
    assert!(g.require_pairing);
    assert!(!g.allow_public_bind);
    assert!(g.paired_tokens.is_empty());
    assert!(!g.trust_forwarded_headers);
    assert_eq!(g.rate_limit_max_keys, 10_000);
    assert_eq!(g.idempotency_max_keys, 10_000);
}

// ── Config file permission hardening (Unix only) ───────────────

#[cfg(unix)]
#[test]
async fn new_config_file_has_restricted_permissions() {
    let tmp = tempfile::TempDir::new().unwrap();
    let config_path = tmp.path().join("config.toml");

    // Create a config and save it
    let mut config = Config::default();
    config.config_path = config_path.clone();
    config.save().await.unwrap();

    let meta = fs::metadata(&config_path).await.unwrap();
    let mode = meta.permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "New config file should be owner-only (0600), got {mode:o}"
    );
}

#[cfg(unix)]
#[test]
async fn save_restricts_existing_world_readable_config_to_owner_only() {
    let tmp = tempfile::TempDir::new().unwrap();
    let config_path = tmp.path().join("config.toml");

    let mut config = Config::default();
    config.config_path = config_path.clone();
    config.save().await.unwrap();

    // Simulate the regression state observed in issue #1345.
    std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let loose_mode = std::fs::metadata(&config_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        loose_mode, 0o644,
        "test setup requires world-readable config"
    );

    config.default_temperature = 0.6;
    config.save().await.unwrap();

    let hardened_mode = std::fs::metadata(&config_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        hardened_mode, 0o600,
        "Saving config should restore owner-only permissions (0600)"
    );
}

#[cfg(unix)]
#[test]
async fn world_readable_config_is_detectable() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::TempDir::new().unwrap();
    let config_path = tmp.path().join("config.toml");

    // Create a config file with intentionally loose permissions
    std::fs::write(&config_path, "# test config").unwrap();
    std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o644)).unwrap();

    let meta = std::fs::metadata(&config_path).unwrap();
    let mode = meta.permissions().mode();
    assert!(
        mode & 0o004 != 0,
        "Test setup: file should be world-readable (mode {mode:o})"
    );
}

#[test]
async fn auxiliary_models_require_explicit_ids_when_enabled() {
    let mut config = Config::default();
    config.transcription.enabled = true;
    assert!(
        config
            .validate()
            .unwrap_err()
            .to_string()
            .contains("transcription.model")
    );
    config.transcription.model = "synthetic-transcription-model".into();
    config.tts.enabled = true;
    assert!(
        config
            .validate()
            .unwrap_err()
            .to_string()
            .contains("tts.model")
    );
    config.tts.model = "synthetic-speech-model".into();
    config.memory.embedding_provider = "openai".into();
    assert!(
        config
            .validate()
            .unwrap_err()
            .to_string()
            .contains("memory.embedding_model")
    );
    config.memory.embedding_model = "synthetic-embedding-model".into();
    config.validate().unwrap();
}

#[test]
async fn explicit_cost_rates_must_be_finite_and_nonnegative() {
    let mut config = Config::default();
    config.cost.prices.insert(
        "provider/synthetic-model".into(),
        ModelPricing {
            input: f64::NAN,
            output: 1.0,
        },
    );
    assert!(
        config
            .validate()
            .unwrap_err()
            .to_string()
            .contains("cost.prices")
    );
}

#[test]
async fn transcription_config_defaults() {
    let tc = TranscriptionConfig::default();
    assert!(!tc.enabled);
    assert!(tc.api_url.contains("groq.com"));
    assert!(tc.model.is_empty());
    assert!(tc.language.is_none());
    assert_eq!(tc.max_duration_secs, 120);
}

#[test]
async fn config_roundtrip_with_transcription() {
    let mut config = Config::default();
    config.transcription.enabled = true;
    config.transcription.language = Some("en".into());

    let toml_str = toml::to_string_pretty(&config).unwrap();
    let parsed: Config = toml::from_str(&toml_str).unwrap();

    assert!(parsed.transcription.enabled);
    assert_eq!(parsed.transcription.language.as_deref(), Some("en"));
    assert!(parsed.transcription.model.is_empty());
}

#[test]
async fn config_without_transcription_uses_defaults() {
    let toml_str = r#"
            default_provider = "openai"
            default_model = "test-model"
            default_temperature = 0.7
        "#;
    let parsed: Config = toml::from_str(toml_str).unwrap();
    assert!(!parsed.transcription.enabled);
    assert_eq!(parsed.transcription.max_duration_secs, 120);
}

#[test]
async fn tts_config_defaults() {
    let tc = TtsConfig::default();
    assert!(!tc.enabled);
    assert!(tc.api_url.contains("openai.com"));
    assert!(tc.model.is_empty());
    assert_eq!(tc.voice, "alloy");
    assert_eq!(tc.response_format, "opus");
    assert_eq!(tc.max_input_chars, 4096);
    assert_eq!(tc.voice_reply_mode, VoiceReplyMode::Off);
}

#[test]
async fn config_roundtrip_with_tts() {
    let mut config = Config::default();
    config.tts.enabled = true;
    config.tts.voice = "nova".into();
    config.tts.voice_reply_mode = VoiceReplyMode::VoicePlusText;

    let toml_str = toml::to_string_pretty(&config).unwrap();
    let parsed: Config = toml::from_str(&toml_str).unwrap();

    assert!(parsed.tts.enabled);
    assert_eq!(parsed.tts.voice, "nova");
    assert_eq!(parsed.tts.voice_reply_mode, VoiceReplyMode::VoicePlusText);
}

#[test]
async fn config_without_tts_uses_defaults() {
    let toml_str = r#"
            default_provider = "openai"
            default_model = "test-model"
            default_temperature = 0.7
        "#;
    let parsed: Config = toml::from_str(toml_str).unwrap();
    assert!(!parsed.tts.enabled);
    assert_eq!(parsed.tts.response_format, "opus");
    assert_eq!(parsed.tts.voice_reply_mode, VoiceReplyMode::Off);
}

#[tokio::test]
async fn default_config_save_includes_commented_telegram_template_block() {
    let tmp = tempfile::TempDir::new().unwrap();
    let config_path = tmp.path().join("config.toml");

    let mut config = Config::default();
    config.config_path = config_path.clone();
    config.save().await.unwrap();

    let contents = tokio::fs::read_to_string(&config_path).await.unwrap();
    assert!(contents.contains("[tts]"));
    assert!(contents.contains("[transcription]"));
    assert!(contents.contains("# [channels_config.telegram]"));
    assert!(contents.contains("# bot_token = \"123456:telegram-token\""));
}

#[test]
async fn validate_rejects_zero_tts_max_input_chars() {
    let mut config = Config::default();
    config.tts.enabled = true;
    config.tts.max_input_chars = 0;

    let error = config
        .validate()
        .expect_err("expected tts validation failure");
    assert!(
        error
            .to_string()
            .contains("tts.max_input_chars must be greater than 0")
    );
}

#[test]
async fn security_defaults_are_backward_compatible() {
    let parsed: Config = toml::from_str(
        r#"
default_provider = "openai"
default_model = "synthetic-model-037"
default_temperature = 0.7
"#,
    )
    .unwrap();

    assert!(!parsed.security.otp.enabled);
    assert_eq!(parsed.security.otp.method, OtpMethod::Totp);
    assert!(!parsed.security.estop.enabled);
    assert!(parsed.security.estop.require_otp_to_resume);
}

#[test]
async fn security_toml_parses_otp_and_estop_sections() {
    let parsed: Config = toml::from_str(
        r#"
default_provider = "openai"
default_model = "synthetic-model-037"
default_temperature = 0.7

[security.otp]
enabled = true
method = "totp"
token_ttl_secs = 30
cache_valid_secs = 120
gated_actions = ["shell", "browser_open"]
gated_domains = ["*.chase.com", "accounts.google.com"]
gated_domain_categories = ["banking"]

[security.estop]
enabled = true
state_file = "~/.owly/estop-state.json"
require_otp_to_resume = true
"#,
    )
    .unwrap();

    assert!(parsed.security.otp.enabled);
    assert!(parsed.security.estop.enabled);
    assert_eq!(parsed.security.otp.gated_actions.len(), 2);
    assert_eq!(parsed.security.otp.gated_domains.len(), 2);
    parsed.validate().unwrap();
}

#[test]
async fn security_validation_rejects_invalid_domain_glob() {
    let mut config = Config::default();
    config.security.otp.gated_domains = vec!["bad domain.com".into()];

    let err = config.validate().expect_err("expected invalid domain glob");
    assert!(err.to_string().contains("gated_domains"));
}

#[test]
async fn security_validation_rejects_unknown_domain_category() {
    let mut config = Config::default();
    config.security.otp.gated_domain_categories = vec!["not_real".into()];

    let err = config
        .validate()
        .expect_err("expected unknown domain category");
    assert!(err.to_string().contains("gated_domain_categories"));
}

#[test]
async fn security_validation_rejects_zero_token_ttl() {
    let mut config = Config::default();
    config.security.otp.token_ttl_secs = 0;

    let err = config
        .validate()
        .expect_err("expected ttl validation failure");
    assert!(err.to_string().contains("token_ttl_secs"));
}
