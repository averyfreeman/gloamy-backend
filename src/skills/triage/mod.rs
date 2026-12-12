//! Smart 3-Tier Prompt Triage, `"any"` Role Router, Verbatim Partial-Omission Rewriter,
//! Reorderable Chain Compiler (`owly.handoff.batch.v1`), and Deterministic Work Product Ledger
//! (`owly.work_product.v1`).
//!
//! See ADR-0008 for design rationale.

mod buckets;
mod compiler;
mod keywords;
mod spans;
#[cfg(test)]
mod tests;
mod work_product;

use crate::skills::catalog_index::SkillCatalogIndex;
use compiler::{
    compile_step_markdown, is_anchor_framing_sentence, is_meta_conflict_sentence,
    split_verbatim_sentences,
};
use keywords::score_bucket;
use serde::{Deserialize, Serialize};
use spans::build_annotated_spans;
use std::collections::HashMap;

#[cfg(test)]
pub use work_product::WorkProductSchedule;
pub use work_product::{ObservedStepEvent, build_work_product_manifest};

/// Three-tier automated triage outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriageTier {
    AutoRun,
    AutoSplit,
    OverloadTrimRequired,
}

/// Confidentiality / target audience boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudienceScope {
    Internal,
    External,
}

/// Canonical workstream buckets aligned 1:1 with `domain_profiles.json`
/// (with backward-compatible serde aliases for legacy bucket slugs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BucketId {
    #[serde(rename = "engineering-analytics", alias = "engineering_code")]
    EngineeringAnalytics,
    #[serde(rename = "strategy-operations", alias = "business_ops")]
    StrategyOperations,
    #[serde(rename = "finance", alias = "financials")]
    Finance,
    #[serde(rename = "people-productivity")]
    PeopleProductivity,
    #[serde(rename = "product-delivery")]
    ProductDelivery,
    #[serde(rename = "research-industry")]
    ResearchIndustry,
    #[serde(rename = "marketing-sales", alias = "marketing_gtm")]
    MarketingSales,
    #[serde(rename = "legal-quality", alias = "legal_compliance")]
    LegalQuality,
    #[serde(rename = "documents-presentation")]
    DocumentsPresentation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachedSkillRef {
    pub id: String,
    pub name: String,
    pub domain: String,
    pub tokens: usize,
    pub has_python_cli: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageRequest {
    pub prompt: String,
    #[serde(default = "default_role_mode")]
    pub role_mode: String,
    #[serde(default)]
    pub preferred_focus: Option<BucketId>,
    #[serde(default)]
    pub disabled_cut_ids: Vec<String>,
}

fn default_role_mode() -> String {
    "any".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotatedSpan {
    pub index: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub exact_text: String,
    pub bucket: String,
    pub status: String, // "keep" | "cut"
    pub plain_reason: Option<String>,
    pub bucket_label: Option<String>,
    pub audience: Option<AudienceScope>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmissionSpan {
    pub id: String,
    pub span_index: usize,
    pub start_byte: usize,
    pub end_byte: usize,
    pub exact_text: String,
    pub verbatim_verified: bool,
    pub bucket: String,
    pub bucket_label: String,
    pub audience: AudienceScope,
    pub auto_role: String,
    pub plain_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainStepSpec {
    pub id: String,
    pub bucket_id: BucketId,
    pub title: String,
    pub short_label: String,
    pub audience: AudienceScope,
    pub auto_role: String,
    pub enabled: bool,
    pub is_prerequisite: bool,
    pub source_excerpts: Vec<String>,
    pub compiled_prompt_markdown: String,
    pub attached_skills: Vec<AttachedSkillRef>,
    pub attached_plugins: Vec<String>,
    pub attached_mcp: Vec<String>,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BucketSummary {
    pub id: BucketId,
    pub label: String,
    pub short_label: String,
    pub audience: AudienceScope,
    pub auto_role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriageResponse {
    pub schema_version: String,
    pub tier: TriageTier,
    pub headline: String,
    pub subheadline: String,
    pub role_mode_requested: String,
    pub resolved_role: String,
    pub role_confidence: f32,
    pub used_fallback_default: bool,
    pub audience_clash: bool,
    pub active_buckets: Vec<BucketSummary>,
    pub active_focus_bucket: BucketId,
    pub estimated_total_tokens: usize,
    pub token_cap: usize,
    pub overload_reasons: Vec<String>,
    pub spans: Vec<AnnotatedSpan>,
    pub omission_spans: Vec<OmissionSpan>,
    pub trimmed_prompt: String,
    pub suggested_chain: Vec<ChainStepSpec>,
    pub catalog_backed: bool,
}

#[derive(Clone, Copy)]
pub(super) enum SpanTag {
    Anchor,
    MetaConflict,
    Bucket(BucketId),
}

/// Evaluate a raw user prompt into Tier 1 (`auto_run`), Tier 2 (`auto_split`), or
/// Tier 3 (`overload_trim_required`) with verified verbatim omission spans and a
/// dependency-ordered execution chain (`owly.handoff.batch.v1`).
pub fn triage_prompt(req: &TriageRequest, catalog: Option<&SkillCatalogIndex>) -> TriageResponse {
    let raw = req.prompt.as_str();
    let trimmed_raw = raw.trim();
    let role_mode = if req.role_mode.trim().is_empty() {
        "any"
    } else {
        req.role_mode.trim()
    };
    let forced_bucket = if role_mode != "any" {
        BucketId::from_role_mode(role_mode)
    } else {
        None
    };

    let raw_spans = split_verbatim_sentences(raw);
    let mut bucket_totals: HashMap<BucketId, f32> = HashMap::new();
    for b in BucketId::ALL {
        bucket_totals.insert(b, 0.0);
    }

    let mut classified: Vec<(usize, usize, usize, &str, SpanTag)> =
        Vec::with_capacity(raw_spans.len());

    for (idx, (start, end, text)) in raw_spans.into_iter().enumerate() {
        if let Some(fb) = forced_bucket {
            classified.push((idx, start, end, text, SpanTag::Bucket(fb)));
            continue;
        }

        if is_meta_conflict_sentence(text) {
            for b in BucketId::ALL {
                let sc = score_bucket(text, b);
                if sc > 0.0 {
                    *bucket_totals.entry(b).or_insert(0.0) += sc * 0.6;
                }
            }
            classified.push((idx, start, end, text, SpanTag::MetaConflict));
            continue;
        }

        if is_anchor_framing_sentence(text, idx) {
            for b in BucketId::ALL {
                let sc = score_bucket(text, b);
                if sc > 0.0 {
                    *bucket_totals.entry(b).or_insert(0.0) += sc * 0.4;
                }
            }
            classified.push((idx, start, end, text, SpanTag::Anchor));
            continue;
        }

        let mut best_bucket = BucketId::StrategyOperations;
        let mut best_score = 0.0_f32;
        for b in BucketId::ALL {
            let sc = score_bucket(text, b);
            if sc > 0.0 {
                *bucket_totals.entry(b).or_insert(0.0) += sc;
            }
            if sc > best_score {
                best_score = sc;
                best_bucket = b;
            }
        }

        if best_score > 0.0 {
            classified.push((idx, start, end, text, SpanTag::Bucket(best_bucket)));
        } else {
            classified.push((idx, start, end, text, SpanTag::Anchor));
        }
    }

    let mut ranked: Vec<(BucketId, f32)> = BucketId::ALL
        .iter()
        .map(|&b| (b, *bucket_totals.get(&b).unwrap_or(&0.0)))
        .filter(|(_, sc)| *sc >= 1.2)
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));

    let active_bucket_ids: Vec<BucketId> = if let Some(fb) = forced_bucket {
        vec![fb]
    } else if ranked.is_empty() {
        vec![BucketId::StrategyOperations]
    } else {
        ranked.iter().map(|(b, _)| *b).collect()
    };

    let has_internal = active_bucket_ids
        .iter()
        .any(|b| b.audience() == AudienceScope::Internal);
    let has_external = active_bucket_ids
        .iter()
        .any(|b| b.audience() == AudienceScope::External);
    let low_all = trimmed_raw.to_lowercase();
    let explicit_dual_audience = low_all.contains("internal") && low_all.contains("external");
    let audience_clash =
        forced_bucket.is_none() && ((has_internal && has_external) || explicit_dual_audience);

    let mut ordered_buckets = active_bucket_ids.clone();
    ordered_buckets.sort_by_key(|b| b.suggested_order());

    let catalog_backed = catalog
        .and_then(|c| c.skill_count().ok())
        .is_some_and(|n| n > 0);

    let skills_per_bucket = resolve_skills_per_bucket(
        &ordered_buckets,
        &classified,
        trimmed_raw,
        catalog,
        catalog_backed,
    );

    let estimated_total_tokens: usize = ordered_buckets
        .iter()
        .map(|b| {
            skills_per_bucket
                .get(b)
                .map_or(0, |v| v.iter().map(|s| s.tokens).sum())
        })
        .sum();
    let token_cap = 10_000usize;

    let mut overload_reasons = Vec::new();
    if audience_clash {
        overload_reasons.push(
            "Combines private internal planning with public customer-facing content.".to_string(),
        );
    }
    if active_bucket_ids.len() >= 3 {
        let names: Vec<&str> = ordered_buckets.iter().map(|b| b.short_label()).collect();
        overload_reasons.push(format!(
            "Spans {} distinct workstreams ({}).",
            active_bucket_ids.len(),
            names.join(", ")
        ));
    }
    if estimated_total_tokens > token_cap {
        overload_reasons.push(format!(
            "Combined specialist context (~{estimated_total_tokens} tok) exceeds the {token_cap}-tok single-step focus cap."
        ));
    }

    let tier = if forced_bucket.is_some() {
        TriageTier::AutoRun
    } else if active_bucket_ids.len() >= 4
        || (active_bucket_ids.len() >= 3 && audience_clash)
        || estimated_total_tokens > 11_500
        || (explicit_dual_audience && active_bucket_ids.len() >= 2 && trimmed_raw.len() > 320)
    {
        TriageTier::OverloadTrimRequired
    } else if active_bucket_ids.len() >= 2 || audience_clash {
        TriageTier::AutoSplit
    } else {
        TriageTier::AutoRun
    };

    let active_focus_bucket = if let Some(fb) = forced_bucket {
        fb
    } else {
        req.preferred_focus
            .filter(|pf| active_bucket_ids.contains(pf))
            .unwrap_or(ordered_buckets[0])
    };

    let top_score = ranked.first().map_or(0.0, |x| x.1);
    let second_score = ranked.get(1).map_or(0.0, |x| x.1);
    let margin = top_score - second_score;
    let role_confidence = if forced_bucket.is_some() {
        1.0
    } else if top_score > 0.0 {
        (0.55 + (top_score * 0.05).min(0.35) + if margin > 1.5 { 0.08 } else { 0.0 }).min(0.96)
    } else {
        0.45
    };

    let (resolved_role, used_fallback_default) = if let Some(fb) = forced_bucket {
        (fb.default_role().to_string(), false)
    } else if role_mode != "any" {
        (role_mode.to_string(), false)
    } else if role_confidence >= 0.65 || tier != TriageTier::AutoRun {
        (active_focus_bucket.default_role().to_string(), false)
    } else {
        ("strategy-operations".to_string(), true)
    };

    let (spans, omission_spans, trimmed_prompt) = build_annotated_spans(
        raw,
        &classified,
        tier,
        active_focus_bucket,
        &req.disabled_cut_ids,
    );

    let anchor_summary = classified
        .iter()
        .find_map(|(_, _, _, txt, tag)| matches!(tag, SpanTag::Anchor).then_some(*txt))
        .unwrap_or("");

    let suggested_chain: Vec<ChainStepSpec> = ordered_buckets
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            let excerpts: Vec<String> = classified
                .iter()
                .filter_map(|(_, _, _, txt, tag)| match tag {
                    SpanTag::Bucket(tb) if *tb == b => Some((*txt).to_string()),
                    _ => None,
                })
                .collect();
            let attached_skills = skills_per_bucket
                .get(&b)
                .cloned()
                .unwrap_or_else(|| b.default_skills());
            let attached_plugins = b.default_plugins();
            let attached_mcp = b.default_mcp();
            let est_tok: usize = attached_skills.iter().map(|s| s.tokens).sum();
            let prev_title = i.checked_sub(1).map(|p| ordered_buckets[p].label());
            let compiled_prompt_markdown = compile_step_markdown(
                b,
                anchor_summary,
                &excerpts,
                &attached_skills,
                &attached_plugins,
                &attached_mcp,
                prev_title,
                trimmed_raw,
            );
            let source_excerpts = if excerpts.is_empty() {
                vec![trimmed_raw.chars().take(160).collect()]
            } else {
                excerpts
            };
            ChainStepSpec {
                id: format!("chain-{}", b.as_str()),
                bucket_id: b,
                title: b.label().to_string(),
                short_label: b.short_label().to_string(),
                audience: b.audience(),
                auto_role: if forced_bucket.is_some() {
                    b.default_role().to_string()
                } else if role_mode == "any" {
                    b.default_role().to_string()
                } else {
                    role_mode.to_string()
                },
                enabled: true,
                is_prerequisite: b == BucketId::EngineeringAnalytics,
                source_excerpts,
                compiled_prompt_markdown,
                attached_skills,
                attached_plugins,
                attached_mcp,
                estimated_tokens: est_tok,
            }
        })
        .collect();

    let (headline, subheadline) = match tier {
        TriageTier::AutoRun => (
            "Ready to run immediately".to_string(),
            if forced_bucket.is_some() {
                format!(
                    "Role manually set to {} — running with pinned capabilities.",
                    active_focus_bucket.short_label()
                )
            } else {
                "Focused request — Owly selected the right specialist automatically.".to_string()
            },
        ),
        TriageTier::AutoSplit => (
            format!("Recommended sequence: {} focused steps", suggested_chain.len()),
            "Run all steps in order with one click, reorder them, or run just the first step."
                .to_string(),
        ),
        TriageTier::OverloadTrimRequired => (
            format!(
                "This request covers {} separate workstreams — run them as a chain or start with Step 1",
                ordered_buckets.len()
            ),
            "Review the suggested order below (drag or use arrows to reorder), or trim to Step 1 and save the rest for later."
                .to_string(),
        ),
    };

    let active_buckets = ordered_buckets
        .iter()
        .map(|&b| BucketSummary {
            id: b,
            label: b.label().to_string(),
            short_label: b.short_label().to_string(),
            audience: b.audience(),
            auto_role: b.default_role().to_string(),
        })
        .collect();

    TriageResponse {
        schema_version: "owly.handoff.batch.v1".to_string(),
        tier,
        headline,
        subheadline,
        role_mode_requested: role_mode.to_string(),
        resolved_role,
        role_confidence: (role_confidence * 100.0).round() / 100.0,
        used_fallback_default,
        audience_clash,
        active_buckets,
        active_focus_bucket,
        estimated_total_tokens,
        token_cap,
        overload_reasons,
        spans,
        omission_spans,
        trimmed_prompt,
        suggested_chain,
        catalog_backed,
    }
}

fn resolve_skills_per_bucket(
    ordered_buckets: &[BucketId],
    classified: &[(usize, usize, usize, &str, SpanTag)],
    trimmed_raw: &str,
    catalog: Option<&SkillCatalogIndex>,
    catalog_backed: bool,
) -> HashMap<BucketId, Vec<AttachedSkillRef>> {
    let mut skills_per_bucket = HashMap::new();
    for &b in ordered_buckets {
        let query_excerpts: Vec<&str> = classified
            .iter()
            .filter_map(|(_, _, _, txt, tag)| match tag {
                SpanTag::Bucket(tb) if *tb == b => Some(*txt),
                _ => None,
            })
            .collect();
        let search_q = if query_excerpts.is_empty() {
            format!("{} {}", b.label(), trimmed_raw)
        } else {
            query_excerpts.join(" ")
        };

        let mut resolved = Vec::new();
        if let Some(cat) = catalog
            && catalog_backed
            && let Ok(hits) = cat.search(&search_q, None, 3)
        {
            for hit in hits.into_iter().take(2) {
                resolved.push(AttachedSkillRef {
                    id: hit.skill.id,
                    name: hit.skill.name,
                    domain: hit.skill.domain,
                    tokens: hit.skill.estimated_tokens,
                    has_python_cli: hit.skill.has_python_cli,
                });
            }
        }
        if resolved.is_empty() {
            resolved = b.default_skills();
        }
        skills_per_bucket.insert(b, resolved);
    }
    skills_per_bucket
}
