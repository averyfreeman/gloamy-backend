//! Shared HTTP/WebSocket protocol DTOs and remote client config for `gloamyd` and `gloamy-cli`.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const DEFAULT_GATEWAY_URL: &str = "http://127.0.0.1:42617";

/// Persistent client configuration stored at `~/.gloamy/client.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClientConfig {
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_name: Option<String>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_GATEWAY_URL.to_string(),
            token: None,
            client_name: Some("gloamy-cli".to_string()),
        }
    }
}

impl ClientConfig {
    pub fn default_path() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".gloamy").join("client.toml"))
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        toml::from_str(&raw).map_err(|e| format!("invalid {}: {e}", path.display()))
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(directory)
            .map_err(|e| format!("failed to create {}: {e}", directory.display()))?;
        let encoded = toml::to_string_pretty(self).map_err(|e| format!("serialize error: {e}"))?;
        let mut file = tempfile::NamedTempFile::new_in(directory)
            .map_err(|e| format!("failed to stage {}: {e}", path.display()))?;
        file.write_all(encoded.as_bytes())
            .and_then(|()| file.as_file().sync_all())
            .map_err(|e| format!("failed to write {}: {e}", path.display()))?;
        file.persist(path)
            .map_err(|e| format!("failed to replace {}: {e}", path.display()))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoginRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoginResponse {
    pub paired: bool,
    pub token: String,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    #[serde(default)]
    pub client: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairResponse {
    #[serde(default)]
    pub paired: bool,
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatRequest {
    pub message: String,
    #[serde(
        default,
        rename = "session_id",
        alias = "thread_id",
        skip_serializing_if = "Option::is_none"
    )]
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatResponse {
    #[serde(default)]
    pub response: Option<String>,
    #[serde(default)]
    pub reply: Option<String>,
    #[serde(default)]
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryStoreRequest {
    pub key: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CronAddRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub schedule: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tz: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientFrame {
    Message { content: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerFrame {
    Chunk {
        #[serde(default)]
        content: String,
    },
    ToolCall {
        #[serde(default)]
        name: String,
        #[serde(default)]
        args: serde_json::Value,
    },
    ToolResult {
        #[serde(default)]
        name: String,
        #[serde(default)]
        output: String,
    },
    Done {
        #[serde(default)]
        full_response: Option<String>,
    },
    Error {
        #[serde(default)]
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_config_roundtrip() {
        let dir = std::env::temp_dir().join(format!("gloamy-proto-test-{}", std::process::id()));
        let path = dir.join("client.toml");
        let cfg = ClientConfig {
            base_url: "https://gloamy.example.ts.net".to_string(),
            token: Some("zc_test_token".to_string()),
            client_name: Some("laptop".to_string()),
        };
        cfg.save_to(&path).expect("save client config");
        let loaded = ClientConfig::load_from(&path).expect("load client config");
        assert_eq!(loaded, cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ws_frames_roundtrip() {
        let out = serde_json::to_string(&WsClientFrame::Message {
            content: "hello".into(),
        })
        .unwrap();
        assert_eq!(out, r#"{"type":"message","content":"hello"}"#);

        let chunk: WsServerFrame =
            serde_json::from_str(r#"{"type":"chunk","content":"Hi!"}"#).unwrap();
        assert!(matches!(chunk, WsServerFrame::Chunk { content } if content == "Hi!"));
    }
}

#[cfg(all(test, unix))]
mod credential_file_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn replacing_client_credentials_uses_a_new_private_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("client.toml");
        let prior = root.path().join("previous.toml");
        std::fs::write(&path, "previous").unwrap();
        std::fs::hard_link(&path, &prior).unwrap();

        let config = ClientConfig {
            token: Some("fixture-token".to_owned()),
            ..ClientConfig::default()
        };
        let result = config.save_to(&path);
        let previous_contents = std::fs::read_to_string(&prior).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        let saved = ClientConfig::load_from(&path);

        result.unwrap();
        assert_eq!(previous_contents, "previous");
        assert_eq!(mode, 0o600);
        assert_eq!(saved.unwrap(), config);
    }
}
