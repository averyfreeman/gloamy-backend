pub mod registry;
pub mod setup;

use crate::config::Config;
use anyhow::Result;

/// Integration status
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum IntegrationStatus {
    /// Fully implemented and ready to use
    Available,
    /// Configured and active
    Active,
}

/// Integration category
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum IntegrationCategory {
    Chat,
    AiModel,
    ToolsAutomation,
    Platform,
}

/// Standard implementation family used by setup UI and backend integration handlers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationType {
    AiProvider,
    CommunicationChannel,
    RemoteService,
    LocalRuntime,
}

/// User-facing setup flows supported by the integration setup dispatcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupCapability {
    #[serde(rename = "oauth_device_code")]
    OAuthDeviceCode,
}

impl IntegrationCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat Providers",
            Self::AiModel => "AI Models",
            Self::ToolsAutomation => "Tools & Automation",
            Self::Platform => "Platforms",
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Chat,
            Self::AiModel,
            Self::ToolsAutomation,
            Self::Platform,
        ]
    }
}

/// A registered integration
pub struct IntegrationEntry {
    /// Stable API identity, independent of the display name.
    pub id: &'static str,
    /// Handler family, independent of the display category.
    pub implementation_type: IntegrationType,
    /// Setup flow advertised only when a matching backend handler exists.
    pub setup_capability: Option<SetupCapability>,
    pub name: &'static str,
    pub description: &'static str,
    pub category: IntegrationCategory,
    pub status_fn: fn(&Config) -> IntegrationStatus,
}

/// Handle the `integrations` CLI command
pub fn handle_command(command: crate::IntegrationCommands, config: &Config) -> Result<()> {
    match command {
        crate::IntegrationCommands::List { category, status } => {
            list_integrations(config, category.as_deref(), status.as_deref())
        }
        crate::IntegrationCommands::Info { name } => show_integration_info(config, &name),
    }
}

fn list_integrations(
    config: &Config,
    category_filter: Option<&str>,
    status_filter: Option<&str>,
) -> Result<()> {
    let entries = registry::all_integrations();
    let cat_q = category_filter.map(|s| s.trim().to_lowercase());
    let status_q = status_filter.map(|s| s.trim().to_lowercase());

    let mut total_shown = 0usize;
    let mut active_count = 0usize;

    println!();
    for category in IntegrationCategory::all() {
        if let Some(ref q) = cat_q {
            if !category.label().to_lowercase().contains(q) {
                continue;
            }
        }
        let matching: Vec<_> = entries
            .iter()
            .filter(|e| e.category == *category)
            .filter_map(|e| {
                let st = (e.status_fn)(config);
                if let Some(ref sq) = status_q {
                    let st_name = match st {
                        IntegrationStatus::Active => "active",
                        IntegrationStatus::Available => "available",
                    };
                    if st_name != sq {
                        return None;
                    }
                }
                Some((e, st))
            })
            .collect();

        if matching.is_empty() {
            continue;
        }

        println!("  {}", category.label());
        for (entry, st) in matching {
            let (icon, label) = match st {
                IntegrationStatus::Active => {
                    active_count += 1;
                    ("✅", "Active")
                }
                IntegrationStatus::Available => ("⚪", "Available"),
            };
            println!(
                "    {} {:<22} [{:<9}] {}",
                icon, entry.name, label, entry.description
            );
            total_shown += 1;
        }
        println!();
    }

    println!(
        "  Total: {} integration(s) ({} active). Run `gloamy integrations info <name>` for details.",
        total_shown, active_count
    );
    println!();
    Ok(())
}

fn show_integration_info(config: &Config, name: &str) -> Result<()> {
    let entries = registry::all_integrations();
    let name_lower = name.to_lowercase();

    let Some(entry) = entries
        .iter()
        .find(|e| e.name.to_lowercase() == name_lower || e.id.to_lowercase() == name_lower)
    else {
        anyhow::bail!(
            "Unknown integration: {name}. Run `gloamy integrations list` to see all supported integrations."
        );
    };

    let status = (entry.status_fn)(config);
    let (icon, label) = match status {
        IntegrationStatus::Active => ("✅", "Active"),
        IntegrationStatus::Available => ("⚪", "Available"),
    };

    println!();
    println!(
        "  {} {} — {}",
        icon,
        console::style(entry.name).white().bold(),
        entry.description
    );
    println!("  Category: {}", entry.category.label());
    println!("  Status:   {label}");
    println!();

    // Show setup hints based on integration
    match entry.name {
        "Telegram" => {
            println!("  Setup:");
            println!("    1. Message @BotFather on Telegram");
            println!("    2. Create a bot and copy the token");
            println!("    3. Run: gloamy onboard --channels-only");
            println!("    4. Start: gloamy channel start");
        }
        "Discord" => {
            println!("  Setup:");
            println!("    1. Go to https://discord.com/developers/applications");
            println!("    2. Create app → Bot → Copy token");
            println!("    3. Enable MESSAGE CONTENT intent");
            println!("    4. Run: gloamy onboard --channels-only");
        }
        "Slack" => {
            println!("  Setup:");
            println!("    1. Go to https://api.slack.com/apps");
            println!("    2. Create app → Bot Token Scopes → Install");
            println!("    3. Run: gloamy onboard --channels-only");
        }
        "OpenRouter" => {
            println!("  Setup:");
            println!("    1. Get API key at https://openrouter.ai/keys");
            println!("    2. Run: gloamy onboard");
            println!("    Access 200+ models with one key.");
        }
        "Ollama" => {
            println!("  Setup:");
            println!("    1. Install: brew install ollama");
            println!("    2. Pull a model: ollama pull synthetic-model-048");
            println!("    3. Set provider to 'ollama' in config.toml");
        }
        "iMessage" => {
            println!("  Setup (macOS only):");
            println!("    Uses AppleScript bridge to send/receive iMessages.");
            println!("    Requires Full Disk Access in System Settings → Privacy.");
        }
        "GitHub" => {
            println!("  Setup:");
            println!("    1. Create a personal access token at https://github.com/settings/tokens");
            println!("    2. Add to config: [integrations.github] token = \"ghp_...\"");
        }
        "Browser" => {
            println!("  Built-in:");
            println!("    Gloamy can control Chrome/Chromium for web tasks.");
            println!("    Uses headless browser automation.");
        }
        "Cron" => {
            println!("  Built-in:");
            println!("    Schedule tasks in ~/.gloamy/workspace/cron/");
            println!("    Run: gloamy cron list");
        }
        "Webhooks" => {
            println!("  Built-in:");
            println!("    HTTP endpoint for external triggers.");
            println!("    Run: gloamy gateway");
        }
        _ => {}
    }

    println!();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integration_category_all_includes_every_variant_once() {
        let all = IntegrationCategory::all();
        assert_eq!(all.len(), 4);

        let labels: Vec<&str> = all.iter().map(|cat| cat.label()).collect();
        assert!(labels.contains(&"Chat Providers"));
        assert!(labels.contains(&"AI Models"));
        assert!(labels.contains(&"Tools & Automation"));
        assert!(labels.contains(&"Platforms"));
    }

    #[test]
    fn handle_command_list_succeeds() {
        let config = Config::default();
        let result = handle_command(
            crate::IntegrationCommands::List {
                category: None,
                status: None,
            },
            &config,
        );
        assert!(result.is_ok());
    }

    #[test]
    fn handle_command_info_is_case_insensitive_for_known_integrations() {
        let config = Config::default();
        let first_name = registry::all_integrations()
            .first()
            .expect("registry should define at least one integration")
            .name
            .to_lowercase();

        let result = handle_command(
            crate::IntegrationCommands::Info { name: first_name },
            &config,
        );

        assert!(result.is_ok());
    }

    #[test]
    fn handle_command_info_returns_error_for_unknown_integration() {
        let config = Config::default();
        let result = handle_command(
            crate::IntegrationCommands::Info {
                name: "definitely-not-a-real-integration".into(),
            },
            &config,
        );

        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("Unknown integration"));
    }
}
