use super::{AttachedSkillRef, AudienceScope, BucketId};

#[allow(clippy::too_many_arguments)]
pub(super) fn compile_step_markdown(
    bucket: BucketId,
    anchor_summary: &str,
    excerpts: &[String],
    skills: &[AttachedSkillRef],
    plugins: &[String],
    mcps: &[String],
    preceding_step: Option<&str>,
    fallback_raw: &str,
) -> String {
    let audience_tag = match bucket.audience() {
        AudienceScope::External => "External / Customer-Facing ONLY",
        AudienceScope::Internal => "Internal / Confidential ONLY",
    };

    let mut ctx_parts = Vec::new();
    if !anchor_summary.is_empty() {
        ctx_parts.push(anchor_summary.to_string());
    }
    ctx_parts.extend(excerpts.iter().cloned());
    let scoped_ctx = if ctx_parts.is_empty() {
        fallback_raw.to_string()
    } else {
        ctx_parts.join(" ")
    };

    let mut steps = Vec::new();
    let mut n = 1usize;
    if let Some(prev) = preceding_step {
        steps.push(format!(
            "{n}. [carried_context] Incorporate approved non-sensitive findings from prior step \"{prev}\" without leaking confidential internal data across audience boundaries."
        ));
        n += 1;
    }
    if !mcps.is_empty() {
        steps.push(format!(
            "{n}. [mcp] Read source evidence read-only via {} before drafting.",
            mcps.join(", ")
        ));
        n += 1;
    }
    for sk in skills {
        let cli = if sk.has_python_cli {
            " Run deterministic verification CLI and report structured exit codes (0=PASS, 1=FIX, 2=BLOCKED)."
        } else {
            " Follow playbook structure and guardrails."
        };
        steps.push(format!("{n}. [+{}] Apply {}.{}", sk.id, sk.name, cli));
        n += 1;
    }
    if !plugins.is_empty() {
        steps.push(format!(
            "{n}. [{}] Format final deliverable with structured summary tables and concrete next actions.",
            plugins.join(", ")
        ));
    } else {
        steps.push(format!(
            "{n}. [output] Produce a clear, decision-ready deliverable with explicit assumptions and action items."
        ));
    }

    let pinned_list: Vec<String> = skills.iter().map(|s| format!("+{}", s.id)).collect();
    format!(
        "## Objective\nDeliver \"{}\" ({audience_tag}) grounded in the user's request.\n\n## Scoped User Context\n{scoped_ctx}\n\n## Action Plan\n{}\n\n## Guardrails\n- Audience gate: {audience_tag}.\n- Do not fabricate missing figures or thresholds; pause and ask if a required input is missing.\n- Stay strictly within pinned capabilities ({}).",
        bucket.label(),
        steps.join("\n"),
        pinned_list.join(", ")
    )
}

pub(super) fn split_verbatim_sentences(raw: &str) -> Vec<(usize, usize, &str)> {
    let mut spans = Vec::new();
    let bytes = raw.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        let is_break = b == b'\n'
            || ((b == b'.' || b == b'!' || b == b'?')
                && (i + 1 == bytes.len() || bytes[i + 1].is_ascii_whitespace()));
        if is_break {
            let mut end = if b == b'\n' { i } else { i + 1 };
            while end < bytes.len()
                && (bytes[end] == b'.' || bytes[end] == b'!' || bytes[end] == b'?')
            {
                end += 1;
            }
            push_trimmed_span(raw, start, end, &mut spans);
            start = end;
            i = end;
            continue;
        }
        i += 1;
    }
    if start < bytes.len() {
        push_trimmed_span(raw, start, bytes.len(), &mut spans);
    }
    spans
}

fn push_trimmed_span<'a>(
    raw: &'a str,
    mut start: usize,
    mut end: usize,
    out: &mut Vec<(usize, usize, &'a str)>,
) {
    while start < end && raw.as_bytes()[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && raw.as_bytes()[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if end > start
        && let Some(slice) = raw.get(start..end)
    {
        out.push((start, end, slice));
    }
}

pub(super) fn is_meta_conflict_sentence(text: &str) -> bool {
    let low = text.to_lowercase();
    (low.contains("internal") && low.contains("external"))
        || low.contains("separate prompts")
        || (low.contains("business plan") && low.contains("financials") && low.contains("gtm"))
}

pub(super) fn is_anchor_framing_sentence(text: &str, idx: usize) -> bool {
    let low = text.to_lowercase();
    if idx == 0 && text.len() < 160 && !low.contains("linkedin") && !low.contains("webhook") {
        return true;
    }
    if low.starts_with("deadline") && text.len() < 45 {
        return true;
    }
    false
}
