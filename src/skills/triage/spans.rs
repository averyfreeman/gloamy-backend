use super::{AnnotatedSpan, AudienceScope, BucketId, OmissionSpan, SpanTag, TriageTier};
use std::collections::HashSet;

pub(super) fn build_annotated_spans(
    raw: &str,
    classified: &[(usize, usize, usize, &str, SpanTag)],
    tier: TriageTier,
    active_focus_bucket: BucketId,
    disabled_cut_ids: &[String],
) -> (Vec<AnnotatedSpan>, Vec<OmissionSpan>, String) {
    let disabled_set: HashSet<&str> = disabled_cut_ids.iter().map(String::as_str).collect();
    let mut spans = Vec::with_capacity(classified.len());
    let mut omission_spans = Vec::new();

    for &(idx, start, end, text, tag) in classified {
        let verbatim_ok = raw.get(start..end) == Some(text);
        if tier != TriageTier::OverloadTrimRequired {
            let (bucket_str, label, aud) = match tag {
                SpanTag::Bucket(b) => (
                    b.as_str().to_string(),
                    Some(b.short_label().to_string()),
                    Some(b.audience()),
                ),
                SpanTag::Anchor => ("anchor".to_string(), None, None),
                SpanTag::MetaConflict => ("meta_conflict".to_string(), None, None),
            };
            spans.push(AnnotatedSpan {
                index: idx,
                start_byte: start,
                end_byte: end,
                exact_text: text.to_string(),
                bucket: bucket_str,
                status: "keep".to_string(),
                plain_reason: None,
                bucket_label: label,
                audience: aud,
            });
            continue;
        }

        match tag {
            SpanTag::Anchor => spans.push(AnnotatedSpan {
                index: idx,
                start_byte: start,
                end_byte: end,
                exact_text: text.to_string(),
                bucket: "anchor".to_string(),
                status: "keep".to_string(),
                plain_reason: None,
                bucket_label: Some("Core Goal".to_string()),
                audience: Some(active_focus_bucket.audience()),
            }),
            SpanTag::Bucket(b) if b == active_focus_bucket => spans.push(AnnotatedSpan {
                index: idx,
                start_byte: start,
                end_byte: end,
                exact_text: text.to_string(),
                bucket: b.as_str().to_string(),
                status: "keep".to_string(),
                plain_reason: None,
                bucket_label: Some(b.short_label().to_string()),
                audience: Some(b.audience()),
            }),
            SpanTag::MetaConflict | SpanTag::Bucket(_) => {
                let cut_id = format!("cut-{idx}");
                let (bucket_str, bucket_label, audience, auto_role, reason) = match tag {
                    SpanTag::MetaConflict => (
                        "meta_conflict".to_string(),
                        "Multi-Deliverable Framing".to_string(),
                        AudienceScope::External,
                        "marketing-sales".to_string(),
                        format!(
                            "Separating internal and external deliverables into discrete steps keeps each output focused — starting with \"{}\".",
                            active_focus_bucket.short_label()
                        ),
                    ),
                    SpanTag::Bucket(b) => (
                        b.as_str().to_string(),
                        b.short_label().to_string(),
                        b.audience(),
                        b.default_role().to_string(),
                        b.cut_reason().to_string(),
                    ),
                    SpanTag::Anchor => unreachable!(),
                };

                let status = if disabled_set.contains(cut_id.as_str()) {
                    "keep"
                } else {
                    "cut"
                };

                if status == "cut" {
                    omission_spans.push(OmissionSpan {
                        id: cut_id,
                        span_index: idx,
                        start_byte: start,
                        end_byte: end,
                        exact_text: text.to_string(),
                        verbatim_verified: verbatim_ok,
                        bucket: bucket_str.clone(),
                        bucket_label: bucket_label.clone(),
                        audience,
                        auto_role,
                        plain_reason: reason.clone(),
                    });
                }

                spans.push(AnnotatedSpan {
                    index: idx,
                    start_byte: start,
                    end_byte: end,
                    exact_text: text.to_string(),
                    bucket: bucket_str,
                    status: status.to_string(),
                    plain_reason: Some(reason),
                    bucket_label: Some(bucket_label),
                    audience: Some(audience),
                });
            }
        }
    }

    let kept_parts: Vec<&str> = spans
        .iter()
        .filter(|s| s.status == "keep")
        .map(|s| s.exact_text.as_str())
        .collect();
    let trimmed_prompt = if tier == TriageTier::OverloadTrimRequired {
        let audience_label = match active_focus_bucket.audience() {
            AudienceScope::Internal => "internal audience only",
            AudienceScope::External => "external customer-facing audience only",
        };
        format!(
            "{} Focus exclusively on {} ({}).",
            kept_parts.join(" "),
            active_focus_bucket.label(),
            audience_label
        )
        .trim()
        .to_string()
    } else {
        kept_parts.join(" ").trim().to_string()
    };

    (spans, omission_spans, trimmed_prompt)
}
