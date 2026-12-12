//! Local daemon & structured runtime trace log aggregation for `GET /api/logs`.

use crate::config::Config;
use crate::observability::runtime_trace::{
    self, RuntimeTraceEvent, scrub_trace_text, scrub_trace_value,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
pub struct LogsQuery {
    pub limit: Option<usize>,
    pub level: Option<String>,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiLogEntry {
    pub id: String,
    pub timestamp: String,
    pub level: String,
    pub source: String,
    #[serde(rename = "type")]
    pub entry_type: String,
    pub origin: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

/// Strip ANSI escape codes (`\x1b[...m` etc.) from plain-text log lines.
fn strip_ansi(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for seq in chars.by_ref() {
                if ('@'..='~').contains(&seq) {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn detect_log_level(line: &str, default_level: &str) -> &'static str {
    let upper = line.to_ascii_uppercase();
    if upper.contains(" ERROR ") || upper.starts_with("ERROR") {
        "error"
    } else if upper.contains(" WARN ") || upper.starts_with("WARN") {
        "warn"
    } else if upper.contains(" DEBUG ") || upper.starts_with("DEBUG") {
        "debug"
    } else if upper.contains(" TRACE ") || upper.starts_with("TRACE") {
        "debug"
    } else if upper.contains(" INFO ") || upper.starts_with("INFO") {
        "info"
    } else if default_level == "error" {
        "error"
    } else {
        "info"
    }
}

pub(super) fn extract_log_timestamp(line: &str, fallback_ts: &str) -> String {
    let trimmed = line.trim();
    let token = trimmed
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c| c == '[' || c == ']');
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(token) {
        return dt.with_timezone(&Utc).to_rfc3339();
    }
    fallback_ts.to_string()
}

fn read_text_log_entries(
    path: &Path,
    entry_type: &str,
    default_level: &str,
    per_file_limit: usize,
) -> Vec<ApiLogEntry> {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(_) => return Vec::new(),
    };

    let fallback_ts = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .map(chrono::DateTime::<Utc>::from)
        .unwrap_or_else(Utc::now)
        .to_rfc3339();

    let lines: Vec<&str> = content
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let start = lines.len().saturating_sub(per_file_limit);

    lines[start..]
        .iter()
        .enumerate()
        .map(|(idx, line)| {
            let clean = scrub_trace_text(&strip_ansi(line.trim()));
            let level = detect_log_level(&clean, default_level).to_string();
            let timestamp = extract_log_timestamp(&clean, &fallback_ts);
            ApiLogEntry {
                id: format!("{entry_type}-{}", start + idx),
                timestamp,
                level,
                source: "daemon".to_string(),
                entry_type: entry_type.to_string(),
                origin: "daemon".to_string(),
                message: clean,
                details: None,
            }
        })
        .collect()
}

fn trace_event_level(event: &RuntimeTraceEvent) -> &'static str {
    let lower = event.event_type.to_ascii_lowercase();
    if event.success == Some(false) || lower.contains("error") || lower.contains("fail") {
        "error"
    } else if lower.contains("warn") {
        "warn"
    } else if lower.contains("debug") || lower.contains("trace") {
        "debug"
    } else {
        "info"
    }
}

fn trace_event_message(event: &RuntimeTraceEvent) -> String {
    if let Some(msg) = event
        .message
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    {
        return scrub_trace_text(msg);
    }
    let mut parts = vec![event.event_type.clone()];
    if let Some(provider) = event.provider.as_deref() {
        parts.push(format!("provider={provider}"));
    }
    if let Some(model) = event.model.as_deref() {
        parts.push(format!("model={model}"));
    }
    if let Some(ok) = event.success {
        parts.push(format!("success={ok}"));
    }
    scrub_trace_text(&parts.join(" | "))
}

fn read_runtime_trace_entries(path: &Path, per_file_limit: usize) -> Vec<ApiLogEntry> {
    let Ok(mut events) = runtime_trace::load_events(path, per_file_limit, None, None) else {
        return Vec::new();
    };
    // `load_events` returns newest-first; restore chronological order for merging.
    events.reverse();

    events
        .into_iter()
        .map(|event| {
            let level = trace_event_level(&event).to_string();
            let source = event
                .channel
                .clone()
                .or_else(|| event.provider.clone())
                .unwrap_or_else(|| "runtime_trace".to_string());
            let message = trace_event_message(&event);
            let details = match scrub_trace_value(event.payload) {
                Value::Null => None,
                Value::Object(ref map) if map.is_empty() => None,
                other => Some(other),
            };
            ApiLogEntry {
                id: format!("trace-{}", event.id),
                timestamp: event.timestamp,
                level,
                source,
                entry_type: event.event_type,
                origin: "runtime_trace".to_string(),
                message,
                details,
            }
        })
        .collect()
}

fn matches_level_filter(entry: &ApiLogEntry, filter: Option<&str>) -> bool {
    let Some(raw) = filter.map(str::trim).filter(|v| !v.is_empty()) else {
        return true;
    };
    let normalized = raw.to_ascii_lowercase();
    if normalized == "all" {
        return true;
    }
    let target = if normalized == "warning" {
        "warn"
    } else {
        normalized.as_str()
    };
    entry.level == target
}

fn matches_source_filter(entry: &ApiLogEntry, filter: Option<&str>) -> bool {
    let Some(raw) = filter.map(str::trim).filter(|v| !v.is_empty()) else {
        return true;
    };
    let normalized = raw.to_ascii_lowercase();
    if normalized == "all" {
        return true;
    }
    entry.origin.to_ascii_lowercase() == normalized
        || entry.source.to_ascii_lowercase().contains(&normalized)
        || entry.entry_type.to_ascii_lowercase().contains(&normalized)
}

/// Collect, merge, scrub, and filter local daemon logs and structured runtime traces.
pub fn collect_logs(config: &Config, query: &LogsQuery) -> Vec<ApiLogEntry> {
    let limit = query.limit.unwrap_or(200).clamp(1, 1000);
    let per_file_limit = limit;
    let config_dir: PathBuf = config
        .config_path
        .parent()
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    let logs_dir = config_dir.join("logs");

    let mut entries = Vec::new();
    entries.extend(read_text_log_entries(
        &logs_dir.join("daemon.log"),
        "daemon_log",
        "info",
        per_file_limit,
    ));
    entries.extend(read_text_log_entries(
        &logs_dir.join("daemon.stdout.log"),
        "daemon_stdout",
        "info",
        per_file_limit,
    ));
    entries.extend(read_text_log_entries(
        &logs_dir.join("daemon.stderr.log"),
        "daemon_stderr",
        "error",
        per_file_limit,
    ));

    let mut seen_trace_paths = HashSet::new();
    let local_trace_path = runtime_trace::default_local_trace_path(&config_dir);
    if seen_trace_paths.insert(local_trace_path.clone()) {
        entries.extend(read_runtime_trace_entries(
            &local_trace_path,
            per_file_limit,
        ));
    }

    let configured_trace_path =
        runtime_trace::resolve_trace_path(&config.observability, &config.workspace_dir);
    if seen_trace_paths.insert(configured_trace_path.clone()) {
        entries.extend(read_runtime_trace_entries(
            &configured_trace_path,
            per_file_limit,
        ));
    }

    entries.retain(|entry| {
        matches_level_filter(entry, query.level.as_deref())
            && matches_source_filter(entry, query.source.as_deref())
    });

    entries.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then_with(|| a.id.cmp(&b.id)));

    if entries.len() > limit {
        let start = entries.len() - limit;
        entries = entries.split_off(start);
    }

    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(tmp: &Path) -> Config {
        let mut cfg = Config::default();
        cfg.config_path = tmp.join("config.toml");
        cfg.workspace_dir = tmp.join("workspace");
        cfg
    }

    #[test]
    fn collect_logs_merges_daemon_log_and_runtime_trace_with_filters_and_scrubbing() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = test_config(tmp.path());
        let logs_dir = tmp.path().join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();

        std::fs::write(
            logs_dir.join("daemon.log"),
            "\x1b[32m2026-12-12T10:00:01Z INFO owlyd: started with Bearer topsecret99\x1b[0m\n\
             2026-12-12T10:00:02Z DEBUG owly::gateway: debug detail\n",
        )
        .unwrap();

        let trace_line = serde_json::json!({
            "id": "evt-1",
            "timestamp": "2026-12-12T10:00:03Z",
            "event_type": "llm_turn_error",
            "channel": "api_chat",
            "provider": "openai-codex",
            "model": "gpt-5.4",
            "success": false,
            "message": "Upstream error with sk-secret123456789",
            "payload": { "api_key": "raw-secret", "duration_ms": 412 }
        });
        std::fs::write(
            logs_dir.join("runtime_trace.jsonl"),
            format!("{trace_line}\n"),
        )
        .unwrap();

        let all = collect_logs(&cfg, &LogsQuery::default());
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].origin, "daemon");
        assert_eq!(all[0].level, "info");
        assert!(!all[0].message.contains("\x1b["));
        assert!(!all[0].message.contains("topsecret99"));
        assert!(all[0].message.contains("Bearer [REDACTED]"));

        assert_eq!(all[1].level, "debug");
        assert_eq!(all[2].origin, "runtime_trace");
        assert_eq!(all[2].level, "error");
        assert_eq!(all[2].entry_type, "llm_turn_error");
        assert!(!all[2].message.contains("sk-secret123456789"));
        assert_eq!(
            all[2].details.as_ref().unwrap()["api_key"],
            serde_json::json!("[REDACTED]")
        );
        assert_eq!(
            all[2].details.as_ref().unwrap()["duration_ms"],
            serde_json::json!(412)
        );

        let only_errors = collect_logs(
            &cfg,
            &LogsQuery {
                level: Some("error".into()),
                ..Default::default()
            },
        );
        assert_eq!(only_errors.len(), 1);
        assert_eq!(only_errors[0].origin, "runtime_trace");

        let only_daemon = collect_logs(
            &cfg,
            &LogsQuery {
                source: Some("daemon".into()),
                ..Default::default()
            },
        );
        assert_eq!(only_daemon.len(), 2);
        assert!(only_daemon.iter().all(|e| e.origin == "daemon"));
    }
}
