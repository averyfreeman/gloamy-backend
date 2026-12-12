//! History and session transcript sanitization, title derivation, and preview formatting.
//!
//! Strips runtime enrichment wrappers (`[Memory context]`, `[Relevant lessons ...]`,
//! `[Task checkpoint]`, and leading `[YYYY-MM-DD HH:MM:SS ...]` timestamp brackets)
//! so `/api/history` and `/api/session/{thread_id}` expose clean human-readable prompts.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ApiHistoryEntry {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub updated_at: String,
    pub created_at: String,
    pub message_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiSessionMessage {
    pub role: String,
    pub content: String,
}

fn is_timestamp_bracket_prefix(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inside = &rest[..end];
    let bytes = inside.as_bytes();
    // Matches `[YYYY-MM-DD HH:MM:SS ...]` timestamps added by `Agent::turn`.
    if bytes.len() >= 19
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit)
        && bytes[10] == b' '
        && bytes[11..13].iter().all(u8::is_ascii_digit)
        && bytes[13] == b':'
        && bytes[14..16].iter().all(u8::is_ascii_digit)
        && bytes[16] == b':'
        && bytes[17..19].iter().all(u8::is_ascii_digit)
    {
        Some(1 + end + 1)
    } else {
        None
    }
}

pub(crate) fn strip_leading_timestamp_bracket(text: &str) -> &str {
    let trimmed = text.trim_start();
    if let Some(len) = is_timestamp_bracket_prefix(trimmed) {
        return trimmed[len..].trim_start();
    }
    trimmed
}

fn find_after_embedded_timestamp_line(text: &str) -> Option<&str> {
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        if offset > 0
            && let Some(ts_len) = is_timestamp_bracket_prefix(line)
        {
            return Some(text[offset + ts_len..].trim_start());
        }
        offset += line.len();
    }
    None
}

fn strip_enrichment_block(text: &str) -> &str {
    // 1. Explicit `[User message]` delimiter takes precedence if present.
    if let Some(idx) = text.find("\n\n[User message]\n") {
        return text[idx + "\n\n[User message]\n".len()..].trim_start();
    }
    if let Some(idx) = text.find("\n[User message]\n") {
        return text[idx + "\n[User message]\n".len()..].trim_start();
    }

    // 2. Enriched blocks produced by `Agent::turn` precede `[YYYY-MM-DD HH:MM:SS ...] prompt`.
    if let Some(after_ts) = find_after_embedded_timestamp_line(text) {
        return after_ts;
    }

    // 3. Fallback when no timestamp bracket is present: skip the `[Header]` line and
    //    bulleted context lines (`- ...` / `* ...`), stopping after the blank-line separator
    //    that precedes the actual user message.
    let after_header = match text.find('\n') {
        Some(nl) => &text[nl + 1..],
        None => return "",
    };

    let mut offset = 0usize;
    let mut saw_blank_after_content = false;
    let mut saw_bullet = false;
    for line in after_header.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if saw_bullet || offset > 0 {
                saw_blank_after_content = true;
            }
            offset += line.len();
            continue;
        }
        if trimmed.starts_with("[Memory context]")
            || trimmed.starts_with("[Relevant lessons")
            || trimmed.starts_with("[Task checkpoint]")
        {
            return after_header[offset..].trim_start();
        }
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            saw_bullet = true;
            saw_blank_after_content = false;
            offset += line.len();
            continue;
        }
        if saw_blank_after_content || !saw_bullet {
            return after_header[offset..].trim_start();
        }
        // Continuation line of a bullet item before any blank separator.
        offset += line.len();
    }
    ""
}

/// Remove runtime enrichment wrappers (`[Task checkpoint]`, `[Memory context]`,
/// `[Relevant lessons ...]`, and leading timestamp brackets) from persisted user messages.
pub(crate) fn clean_persisted_user_message(raw: &str) -> String {
    let mut text = raw.trim();
    for _ in 0..6 {
        let before = text;
        if text.starts_with("[Task checkpoint]")
            || text.starts_with("[Memory context]")
            || text.starts_with("[Relevant lessons")
        {
            text = strip_enrichment_block(text);
        }
        text = strip_leading_timestamp_bracket(text);
        if text == before || text.is_empty() {
            break;
        }
    }
    text.trim().to_string()
}

/// Extract the human-readable user intent from a cleaned message.
/// For compiled Planner prompts (`## Objective ... ## Scoped User Context`),
/// returns the `## Scoped User Context` section so history titles reflect what the user asked.
fn extract_display_prompt(cleaned: &str) -> &str {
    let trimmed = cleaned.trim();
    if trimmed.starts_with("## Objective")
        && let Some(idx) = trimmed.find("## Scoped User Context")
    {
        let after_heading = &trimmed[idx + "## Scoped User Context".len()..];
        let body = after_heading.trim_start_matches(['\r', '\n', ' ', '\t']);
        let end = body.find("\n## ").unwrap_or(body.len());
        let scoped = body[..end].trim();
        if !scoped.is_empty() {
            return scoped;
        }
    }
    trimmed
}

fn truncate_on_word_boundary(input: &str, max_chars: usize) -> String {
    let collapsed = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let cutoff = max_chars.saturating_sub(3);
    let prefix: String = collapsed.chars().take(cutoff).collect();
    let trimmed = match prefix.rfind(' ') {
        Some(space_idx) if space_idx >= cutoff / 2 => &prefix[..space_idx],
        _ => prefix.trim_end(),
    };
    format!("{}...", trimmed.trim_end_matches([',', '.', ':', ';', '-']))
}

pub(crate) fn derive_history_title(cleaned_user_msg: &str) -> String {
    let source = extract_display_prompt(cleaned_user_msg);
    let first_line = source
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    let without_heading = first_line.trim_start_matches('#').trim();
    let title = truncate_on_word_boundary(without_heading, 64);
    if title.is_empty() {
        "New Conversation".to_string()
    } else {
        title
    }
}

pub(crate) fn derive_history_preview(messages: &[ApiSessionMessage]) -> String {
    let mut lines: Vec<String> = Vec::new();

    if let Some(first_user) = messages.iter().find(|m| m.role == "user") {
        let prompt = extract_display_prompt(&first_user.content);
        let excerpt = truncate_on_word_boundary(prompt, 180);
        if !excerpt.is_empty() {
            lines.push(excerpt);
        }
    }

    if let Some(first_assistant) = messages.iter().find(|m| m.role == "assistant") {
        let reply = truncate_on_word_boundary(&first_assistant.content, 140);
        if !reply.is_empty() {
            lines.push(format!("Assistant: {reply}"));
        }
    } else if let Some(second_user) = messages.iter().filter(|m| m.role == "user").nth(1) {
        let follow_up =
            truncate_on_word_boundary(extract_display_prompt(&second_user.content), 140);
        if !follow_up.is_empty() {
            lines.push(format!("Follow-up: {follow_up}"));
        }
    }

    lines.join("\n")
}

pub(crate) fn clean_session_messages_from_record(
    record: &crate::agent::task_store::TaskRecord,
) -> Vec<ApiSessionMessage> {
    let source: &[crate::providers::ChatMessage] = if !record.resumable_history.is_empty() {
        &record.resumable_history
    } else {
        &record.execution_history
    };

    source
        .iter()
        .filter_map(|msg| match msg.role.as_str() {
            "user" => {
                let cleaned = clean_persisted_user_message(&msg.content);
                if cleaned.is_empty() {
                    None
                } else {
                    Some(ApiSessionMessage {
                        role: "user".to_string(),
                        content: cleaned,
                    })
                }
            }
            "assistant" => {
                let cleaned = msg.content.trim().to_string();
                if cleaned.is_empty() {
                    None
                } else {
                    Some(ApiSessionMessage {
                        role: "assistant".to_string(),
                        content: cleaned,
                    })
                }
            }
            _ => None,
        })
        .collect()
}

pub(crate) fn build_history_entries(
    records: Vec<crate::agent::TaskRecord>,
) -> Vec<ApiHistoryEntry> {
    records
        .into_iter()
        .map(|rec| {
            let messages = clean_session_messages_from_record(&rec);
            let title = messages
                .iter()
                .find(|m| m.role == "user")
                .map(|m| derive_history_title(&m.content))
                .unwrap_or_else(|| "New Conversation".to_string());
            let preview = derive_history_preview(&messages);
            let message_count = messages.len();

            ApiHistoryEntry {
                id: rec.thread_id,
                title,
                preview,
                updated_at: rec.updated_at,
                created_at: rec.created_at,
                message_count,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::task_store::{TaskRecord, TaskStatus};
    use crate::providers::ChatMessage;

    #[test]
    fn strips_memory_context_without_timestamp_bracket() {
        let raw = "[Memory context]\n- user_pref: prefers Rust over Python\n- project: Gmail to SMS connector\n\nHelp me design the Gmail polling worker.";
        assert_eq!(
            clean_persisted_user_message(raw),
            "Help me design the Gmail polling worker."
        );
    }

    #[test]
    fn strips_memory_context_with_multiline_entry_and_timestamp() {
        let raw = "[Memory context]\n- user_msg: ## Objective\nDeliver brief.\n\n## Guardrails\n- Stay focused\n\n[2026-12-11 15:54:41 -08:00] ## Objective\nDeliver brief.\n\n## Scoped User Context\nTell me which roles you are capable of emulating by default\n\n## Action Plan\n1. List roles";
        let cleaned = clean_persisted_user_message(raw);
        assert!(cleaned.starts_with("## Objective"));
        assert!(!cleaned.contains("[Memory context]"));
        assert_eq!(
            derive_history_title(&cleaned),
            "Tell me which roles you are capable of emulating by default"
        );
    }

    #[test]
    fn strips_relevant_lessons_and_task_checkpoint_chains() {
        let raw = "[Task checkpoint]\nStep 1 ok\n\n[User message]\n[Relevant lessons]\n- lesson_1: verify before claiming\n\n[Memory context]\n- key: val\n\n[2026-11-13 10:15:00 UTC] summarize release notes";
        assert_eq!(clean_persisted_user_message(raw), "summarize release notes");
    }

    #[test]
    fn memory_context_only_never_leaks_as_title() {
        let raw = "[Memory context]\n- orphan_key: some value";
        assert_eq!(clean_persisted_user_message(raw), "");
        assert_eq!(derive_history_title(""), "New Conversation");
    }

    #[test]
    fn build_history_entries_produces_clean_title_and_multiline_preview() {
        let record = TaskRecord {
            task_id: "t-1".into(),
            thread_id: "thread-1".into(),
            channel: "gateway".into(),
            provider: "openai-codex".into(),
            model: "gpt-5".into(),
            status: TaskStatus::Completed,
            execution_history: vec![
                ChatMessage::system("sys"),
                ChatMessage::user(
                    "[Memory context]\n- pref: terse\n\nBuild a Gmail to SMS connector in Rust with keyword rules.",
                ),
                ChatMessage::assistant(
                    "Sure — here is a minimal Rust architecture using IMAP IDLE and an SMS webhook.",
                ),
            ],
            resumable_history: vec![],
            latest_checkpoint_note: None,
            checkpoint_count: 0,
            final_response: None,
            last_error: None,
            created_at: "2026-12-11T10:00:00Z".into(),
            updated_at: "2026-12-11T10:05:00Z".into(),
            completed_at: None,
            checkpoints: vec![],
        };

        let entries = build_history_entries(vec![record]);
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].title.contains("[Memory context]"));
        assert_eq!(
            entries[0].title,
            "Build a Gmail to SMS connector in Rust with keyword rules."
        );
        assert!(
            entries[0]
                .preview
                .contains("Build a Gmail to SMS connector")
        );
        assert!(entries[0].preview.contains("Assistant: Sure"));
        assert_eq!(entries[0].message_count, 2);
    }
}
