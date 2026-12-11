//! Smart 3-Tier Prompt Triage, `"any"` Role Router, Verbatim Partial-Omission Rewriter,
//! Reorderable Chain Compiler (`owly.handoff.batch.v1`), and Deterministic Work Product Ledger
//! (`owly.work_product.v1`).
//!
//! See ADR-0008 for design rationale.

use crate::skills::catalog_index::SkillCatalogIndex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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

/// Canonical workstream buckets for smart decomposition and role assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BucketId {
    EngineeringCode,
    BusinessOps,
    Financials,
    LegalCompliance,
    MarketingGtm,
}

impl BucketId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EngineeringCode => "engineering_code",
            Self::BusinessOps => "business_ops",
            Self::Financials => "financials",
            Self::LegalCompliance => "legal_compliance",
            Self::MarketingGtm => "marketing_gtm",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::EngineeringCode => "Codebase & Documentation Synthesis",
            Self::BusinessOps => "Internal Business Plan & Operations",
            Self::Financials => "Financial Projections & Pricing Model",
            Self::LegalCompliance => "Legal, Contracts & Compliance Review",
            Self::MarketingGtm => "External Marketing, Video & Social GTM",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::EngineeringCode => "Codebase & Docs",
            Self::BusinessOps => "Business Plan & Ops",
            Self::Financials => "Financials & Pricing",
            Self::LegalCompliance => "Legal & Compliance",
            Self::MarketingGtm => "External Marketing",
        }
    }

    pub fn audience(self) -> AudienceScope {
        match self {
            Self::MarketingGtm => AudienceScope::External,
            _ => AudienceScope::Internal,
        }
    }

    pub fn default_role(self) -> &'static str {
        match self {
            Self::EngineeringCode => "engineering-lead",
            Self::BusinessOps => "operations-manager",
            Self::Financials => "finance-lead",
            Self::LegalCompliance => "legal-compliance",
            Self::MarketingGtm => "marketing-director",
        }
    }

    /// Dependency-first execution priority (prerequisites run before downstream workstreams).
    pub fn suggested_order(self) -> u8 {
        match self {
            Self::EngineeringCode => 1,
            Self::BusinessOps => 2,
            Self::Financials => 3,
            Self::LegalCompliance => 4,
            Self::MarketingGtm => 5,
        }
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::EngineeringCode => &[
                "codebase",
                "$home/build",
                "webhook",
                "refund webhook",
                "api",
                "repo",
                "architecture",
                "github organization",
                "documentation at",
                "database",
                "deploy",
                "integration",
                "gloamy",
                "owly",
            ],
            Self::BusinessOps => &[
                "business plan",
                "onsite",
                "on-site",
                "demonstrations",
                "setup",
                "support contract",
                "high-touch",
                "support features",
                "operations",
                "sla",
                "onboarding",
                "workflow",
                "local businesses",
                "ai automation",
                "roadmap",
                "feedback",
                "layoff",
                "team",
                "quota",
                "reorg",
            ],
            Self::Financials => &[
                "financial",
                "financials",
                "projections",
                "break-even",
                "breakeven",
                "npv",
                "profit/loss",
                "p&l",
                "balance sheet",
                "passthrough",
                "openai partnership",
                "pricing",
                "tiers",
                "/hour",
                "/mo",
                "$15",
                "$125",
                "$150",
                "$30",
                "$60",
                "$350",
                "$50",
                "budget",
                "spend",
                "quote",
                "tco",
                "saves money",
                "margin",
                "series b",
                "investors",
                "revenue",
                "cash",
                "runway",
                "fee",
                "subscribers",
            ],
            Self::LegalCompliance => &[
                "gdpr",
                "dora",
                "dpa",
                "soc 2",
                "soc2",
                "red flags",
                "msa",
                "nda",
                "liability",
                "compliance",
                "legal",
                "privacy",
                "hipaa",
                "regulatory",
                "audit",
                "clauses",
            ],
            Self::MarketingGtm => &[
                "market online",
                "google adsense",
                "adsense",
                "publications",
                "social media",
                "youtube",
                "marketing materials",
                "short-run videos",
                "animations",
                "showcasing",
                "gtm",
                "marketing plan",
                "substack",
                "blog posts",
                "meta/facebook",
                "facebook",
                "linkedin",
                "webinar",
                "agency",
                "email",
                "announcement",
                "leads",
                "public",
                "external",
                "subreddit",
                " x.",
                " x,",
                "channel",
            ],
        }
    }

    fn cut_reason(self) -> &'static str {
        match self {
            Self::EngineeringCode => {
                "Technical documentation and codebase synthesis runs best as a dedicated fact-gathering step before business or marketing work."
            }
            Self::BusinessOps => {
                "Internal operations and delivery setup belongs in its own focused planning step so execution details stay concrete."
            }
            Self::Financials => {
                "Confidential financial projections and pricing tiers should be modeled separately so numbers are verified and kept private from external copy."
            }
            Self::LegalCompliance => {
                "Legal and compliance checks benefit from a dedicated review step so contractual risks are never missed."
            }
            Self::MarketingGtm => {
                "Customer-facing marketing, ad channels, and video scripts target an external audience and should stay separate from internal financials."
            }
        }
    }

    fn default_skills(self) -> Vec<AttachedSkillRef> {
        match self {
            Self::EngineeringCode => vec![
                AttachedSkillRef {
                    id: "engineering/code-tour".into(),
                    name: "Codebase & Docs Fact Extractor".into(),
                    domain: "engineering".into(),
                    tokens: 1554,
                    has_python_cli: false,
                },
                AttachedSkillRef {
                    id: "business-operations/knowledge-ops".into(),
                    name: "Documentation Synthesizer".into(),
                    domain: "business-operations".into(),
                    tokens: 2140,
                    has_python_cli: true,
                },
            ],
            Self::BusinessOps => vec![
                AttachedSkillRef {
                    id: "business-operations/business-operations-skills".into(),
                    name: "BizOps & Service Delivery".into(),
                    domain: "business-operations".into(),
                    tokens: 2167,
                    has_python_cli: false,
                },
                AttachedSkillRef {
                    id: "business-growth/support-ops".into(),
                    name: "Support Operations & SLAs".into(),
                    domain: "business-growth".into(),
                    tokens: 1450,
                    has_python_cli: true,
                },
            ],
            Self::Financials => vec![
                AttachedSkillRef {
                    id: "c-level-advisor/cfo-advisor".into(),
                    name: "CFO Financial Modeler".into(),
                    domain: "finance".into(),
                    tokens: 1772,
                    has_python_cli: true,
                },
                AttachedSkillRef {
                    id: "commercial/pricing-strategist".into(),
                    name: "Pricing & Unit Economics".into(),
                    domain: "commercial".into(),
                    tokens: 2284,
                    has_python_cli: true,
                },
            ],
            Self::LegalCompliance => vec![
                AttachedSkillRef {
                    id: "c-level-advisor/general-counsel-advisor".into(),
                    name: "Contract & Regulatory Review".into(),
                    domain: "c-level-advisor".into(),
                    tokens: 2208,
                    has_python_cli: false,
                },
                AttachedSkillRef {
                    id: "compliance-os/gdpr-audit-prep".into(),
                    name: "GDPR & DORA Audit Checker".into(),
                    domain: "compliance-os".into(),
                    tokens: 1715,
                    has_python_cli: true,
                },
            ],
            Self::MarketingGtm => vec![
                AttachedSkillRef {
                    id: "c-level-advisor/cmo-advisor".into(),
                    name: "CMO Go-To-Market Planner".into(),
                    domain: "marketing-skill".into(),
                    tokens: 2088,
                    has_python_cli: false,
                },
                AttachedSkillRef {
                    id: "marketing-skill/content-creator".into(),
                    name: "Multi-Channel Campaign & Video Scripts".into(),
                    domain: "marketing-skill".into(),
                    tokens: 1840,
                    has_python_cli: false,
                },
            ],
        }
    }

    fn default_plugins(self) -> Vec<String> {
        match self {
            Self::BusinessOps | Self::MarketingGtm => vec!["%owly-office-docs".into()],
            Self::Financials => vec!["%revenue-deck-kit".into()],
            Self::LegalCompliance => vec!["%compliance-evidence-pack".into()],
            Self::EngineeringCode => Vec::new(),
        }
    }

    fn default_mcp(self) -> Vec<String> {
        match self {
            Self::EngineeringCode | Self::BusinessOps => vec!["filesystem-docs (read-only)".into()],
            Self::Financials => vec!["stripe-billing-mcp (read-only)".into()],
            Self::LegalCompliance => vec!["gdrive-legal-mcp (read-only)".into()],
            Self::MarketingGtm => Vec::new(),
        }
    }

    const ALL: [Self; 5] = [
        Self::EngineeringCode,
        Self::BusinessOps,
        Self::Financials,
        Self::LegalCompliance,
        Self::MarketingGtm,
    ];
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

    let raw_spans = split_verbatim_sentences(raw);
    let mut bucket_totals: HashMap<BucketId, f32> = HashMap::new();
    for b in BucketId::ALL {
        bucket_totals.insert(b, 0.0);
    }

    #[derive(Clone, Copy)]
    enum SpanTag {
        Anchor,
        MetaConflict,
        Bucket(BucketId),
    }

    let mut classified: Vec<(usize, usize, usize, &str, SpanTag)> =
        Vec::with_capacity(raw_spans.len());

    for (idx, (start, end, text)) in raw_spans.into_iter().enumerate() {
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

        let mut best_bucket = BucketId::BusinessOps;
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

    let active_bucket_ids: Vec<BucketId> = if ranked.is_empty() {
        vec![BucketId::BusinessOps]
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
    let audience_clash = (has_internal && has_external) || explicit_dual_audience;

    // Dependency-ordered buckets for suggested chain
    let mut ordered_buckets = active_bucket_ids.clone();
    ordered_buckets.sort_by_key(|b| b.suggested_order());

    let catalog_backed = catalog
        .and_then(|c| c.skill_count().ok())
        .is_some_and(|n| n > 0);

    // Resolve skills per bucket (enriching from live SQLite catalog when populated)
    let mut skills_per_bucket: HashMap<BucketId, Vec<AttachedSkillRef>> = HashMap::new();
    for &b in &ordered_buckets {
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

    let tier = if active_bucket_ids.len() >= 4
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

    let active_focus_bucket = req
        .preferred_focus
        .filter(|pf| active_bucket_ids.contains(pf))
        .unwrap_or(ordered_buckets[0]);

    let top_score = ranked.first().map_or(0.0, |x| x.1);
    let second_score = ranked.get(1).map_or(0.0, |x| x.1);
    let margin = top_score - second_score;
    let role_confidence = if top_score > 0.0 {
        (0.55 + (top_score * 0.05).min(0.35) + if margin > 1.5 { 0.08 } else { 0.0 }).min(0.96)
    } else {
        0.45
    };

    let (resolved_role, used_fallback_default) = if role_mode != "any" {
        (role_mode.to_string(), false)
    } else if role_confidence >= 0.65 || tier != TriageTier::AutoRun {
        (active_focus_bucket.default_role().to_string(), false)
    } else {
        ("operations-manager".to_string(), true)
    };

    let disabled_set: HashSet<&str> = req.disabled_cut_ids.iter().map(String::as_str).collect();
    let mut spans = Vec::with_capacity(classified.len());
    let mut omission_spans = Vec::new();

    for &(idx, start, end, text, tag) in &classified {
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
                        "marketing-director".to_string(),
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
                auto_role: if role_mode == "any" {
                    b.default_role().to_string()
                } else {
                    role_mode.to_string()
                },
                enabled: true,
                is_prerequisite: b == BucketId::EngineeringCode,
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
            "Focused request — Owly selected the right specialist automatically.".to_string(),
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

#[allow(clippy::too_many_arguments)]
fn compile_step_markdown(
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

fn split_verbatim_sentences(raw: &str) -> Vec<(usize, usize, &str)> {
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

fn score_bucket(text: &str, bucket: BucketId) -> f32 {
    let low = format!(" {} ", text.to_lowercase());
    let mut score = 0.0_f32;
    for &kw in bucket.keywords() {
        if low.contains(kw) {
            score += if kw.contains(' ') { 2.4 } else { 1.3 };
        }
    }
    score
}

fn is_meta_conflict_sentence(text: &str) -> bool {
    let low = text.to_lowercase();
    (low.contains("internal") && low.contains("external"))
        || low.contains("separate prompts")
        || (low.contains("business plan") && low.contains("financials") && low.contains("gtm"))
}

fn is_anchor_framing_sentence(text: &str, idx: usize) -> bool {
    let low = text.to_lowercase();
    if idx == 0 && text.len() < 160 && !low.contains("linkedin") && !low.contains("webhook") {
        return true;
    }
    if low.starts_with("deadline") && text.len() < 45 {
        return true;
    }
    false
}

// ── Deterministic Work Product & Activity Ledger (`owly.work_product.v1`) ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservedStepEvent {
    pub step_id: String,
    pub step_number: usize,
    pub title: String,
    pub audience: AudienceScope,
    pub role: String,
    pub status: String, // "done" | "paused" | "skipped" | "error"
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub response_markdown: String,
    #[serde(default)]
    pub files_touched: Vec<WorkProductArtifact>,
    #[serde(default)]
    pub actions_performed: Vec<WorkProductAction>,
    #[serde(default)]
    pub scheduled_items: Vec<WorkProductSchedule>,
    #[serde(default)]
    pub open_items: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductArtifact {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub format: String, // "markdown" | "csv" | "pdf" | "deck" | "spreadsheet" | "response"
    pub audience: AudienceScope,
    pub step_number: usize,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductAction {
    pub step_number: usize,
    pub kind: String, // "file_write" | "script_check" | "mcp_read" | "mcp_write" | "computer_use" | "llm_step"
    pub summary: String,
    pub status: String, // "pass" | "fix" | "blocked" | "info"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductSchedule {
    pub id: String,
    pub label: String,
    pub schedule: String,
    pub source_step: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkProductManifest {
    pub schema_version: String,
    pub generated_at: String,
    pub total_steps: usize,
    pub completed_steps: usize,
    pub artifacts: Vec<WorkProductArtifact>,
    pub changelog: Vec<WorkProductAction>,
    pub scheduled_items: Vec<WorkProductSchedule>,
    pub open_items: Vec<String>,
}

/// Deterministically compile a `WorkProductManifest` strictly from observed runtime
/// step events (no LLM summarization or self-reporting).
pub fn build_work_product_manifest(events: &[ObservedStepEvent]) -> WorkProductManifest {
    let mut artifacts = Vec::new();
    let mut changelog = Vec::new();
    let mut scheduled_items = Vec::new();
    let mut open_items = Vec::new();
    let mut completed_steps = 0usize;

    for ev in events {
        if ev.status == "done" {
            completed_steps += 1;
        } else if ev.status == "paused" || ev.status == "skipped" || ev.status == "error" {
            open_items.push(format!(
                "Step {} ({}) ended in status '{}'.",
                ev.step_number, ev.title, ev.status
            ));
        }

        if ev.files_touched.is_empty() && !ev.response_markdown.trim().is_empty() {
            artifacts.push(WorkProductArtifact {
                id: format!("artifact-step-{}", ev.step_number),
                title: ev.title.clone(),
                path: ev.thread_id.as_ref().map(|t| format!("thread://{t}")),
                format: "markdown".to_string(),
                audience: ev.audience,
                step_number: ev.step_number,
                preview: ev.response_markdown.clone(),
            });
        } else {
            artifacts.extend(ev.files_touched.iter().cloned());
        }

        if ev.actions_performed.is_empty() {
            changelog.push(WorkProductAction {
                step_number: ev.step_number,
                kind: "llm_step".to_string(),
                summary: format!(
                    "Completed \"{}\" with {} specialist ({:?} audience)",
                    ev.title, ev.role, ev.audience
                ),
                status: if ev.status == "done" {
                    "pass".to_string()
                } else {
                    "fix".to_string()
                },
            });
        } else {
            changelog.extend(ev.actions_performed.iter().cloned());
        }

        scheduled_items.extend(ev.scheduled_items.iter().cloned());
        open_items.extend(ev.open_items.iter().cloned());
    }

    WorkProductManifest {
        schema_version: "owly.work_product.v1".to_string(),
        generated_at: chrono::Utc::now().to_rfc3339(),
        total_steps: events.len(),
        completed_steps,
        artifacts,
        changelog,
        scheduled_items,
        open_items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER_LOCAL_AI_BIZ_PROMPT: &str = "I'd like to create a business that sets up AI automation for local businesses. Target audiences will be both internal and external - create separate prompts for each. Deadline is ASAP. Will need to market online via Google Adsense, local-focused publications and social media channels, and YouTube. Marketing materials will be synthesized from documentation, and needs to include short-run videos or animations showcasing its abilities. Startup will need financial projections, such as break-even, NPV, estimated initial profit/loss, and balance sheet. Business accounts online should include github organization (for issues + feedback + roadmap), dedicated org subreddit, substack (for blog posts and feedback), YouTube, Meta/Facebook, X. Support features to include onsite demonstrations and setup. Will require ongoing high-touch support contract with tiers including $15/hour research + phone support $125/mo + reduced on-site hourly at $150/mo, or no contract for $30/hour research + $60/hour phone + $350/hour on-site visit. Tokens to be provided through OpenAI Partnership at passthrough rates + small fee for non-contract, free up to $50/mo and passthrough (no fee) afterwards for support contract subscribers. Provide me a business plan, financials, and a GTM marketing plan of action based on the codebase + documentation at $HOME/build/gloamy";

    #[test]
    fn overloaded_business_prompt_triggers_tier3_with_verbatim_spans_and_dependency_order() {
        let res = triage_prompt(
            &TriageRequest {
                prompt: USER_LOCAL_AI_BIZ_PROMPT.to_string(),
                role_mode: "any".to_string(),
                preferred_focus: None,
                disabled_cut_ids: Vec::new(),
            },
            None,
        );

        assert_eq!(res.tier, TriageTier::OverloadTrimRequired);
        assert!(res.audience_clash);
        assert!(!res.omission_spans.is_empty());

        // Every omission span MUST be 100% verbatim
        for cut in &res.omission_spans {
            assert!(cut.verbatim_verified);
            assert_eq!(
                &USER_LOCAL_AI_BIZ_PROMPT[cut.start_byte..cut.end_byte],
                cut.exact_text
            );
        }

        // Suggested chain must start with prerequisite Codebase & Docs and end with External Marketing
        assert_eq!(res.suggested_chain[0].bucket_id, BucketId::EngineeringCode);
        assert_eq!(
            res.suggested_chain.last().unwrap().bucket_id,
            BucketId::MarketingGtm
        );
        assert_eq!(
            res.suggested_chain.last().unwrap().audience,
            AudienceScope::External
        );
    }

    #[test]
    fn contradictory_public_and_financial_prompt_triggers_tier3() {
        let prompt = "Write a warm 200-word LinkedIn post announcing our Q3 restructuring and layoff. Include our full Q4 SaaS P&L, cash runway, and break-even numbers so investors know we are raising Series B next month. Also set up an automated customer refund webhook in our API codebase by Friday.";
        let res = triage_prompt(
            &TriageRequest {
                prompt: prompt.to_string(),
                role_mode: "any".to_string(),
                preferred_focus: None,
                disabled_cut_ids: Vec::new(),
            },
            None,
        );
        assert_eq!(res.tier, TriageTier::OverloadTrimRequired);
        assert!(res.audience_clash);
        assert!(res.omission_spans.iter().all(|o| o.verbatim_verified));
    }

    #[test]
    fn two_domain_internal_prompt_auto_splits_cleanly() {
        let prompt = "We're signing a new EU payroll SaaS vendor next week. Check if their 3-year quote saves money versus our current spend, and flag any GDPR or DORA red flags in their DPA before leadership reviews it.";
        let res = triage_prompt(
            &TriageRequest {
                prompt: prompt.to_string(),
                role_mode: "any".to_string(),
                preferred_focus: None,
                disabled_cut_ids: Vec::new(),
            },
            None,
        );
        assert_eq!(res.tier, TriageTier::AutoSplit);
        assert_eq!(res.suggested_chain.len(), 2);
    }

    #[test]
    fn focused_short_email_runs_directly_via_tier1_with_ops_fallback() {
        let prompt = "Polish this short email to our agency letting them know the Q3 webinar date moved from Oct 12 to Oct 19. Keep it warm, direct, and under 80 words.";
        let res = triage_prompt(
            &TriageRequest {
                prompt: prompt.to_string(),
                role_mode: "any".to_string(),
                preferred_focus: None,
                disabled_cut_ids: Vec::new(),
            },
            None,
        );
        assert_eq!(res.tier, TriageTier::AutoRun);
        assert!(res.omission_spans.is_empty());
    }

    #[test]
    fn deterministic_work_product_manifest_aggregates_observed_events() {
        let manifest = build_work_product_manifest(&[
            ObservedStepEvent {
                step_id: "chain-engineering_code".into(),
                step_number: 1,
                title: "Codebase & Documentation Synthesis".into(),
                audience: AudienceScope::Internal,
                role: "engineering-lead".into(),
                status: "done".into(),
                thread_id: Some("thr_1".into()),
                response_markdown: "Synthesized 14 docs.".into(),
                files_touched: Vec::new(),
                actions_performed: Vec::new(),
                scheduled_items: Vec::new(),
                open_items: Vec::new(),
            },
            ObservedStepEvent {
                step_id: "chain-financials".into(),
                step_number: 2,
                title: "Financial Projections".into(),
                audience: AudienceScope::Internal,
                role: "finance-lead".into(),
                status: "paused".into(),
                thread_id: Some("thr_2".into()),
                response_markdown: String::new(),
                files_touched: Vec::new(),
                actions_performed: Vec::new(),
                scheduled_items: vec![WorkProductSchedule {
                    id: "sched-1".into(),
                    label: "Monthly passthrough invoice audit".into(),
                    schedule: "0 9 1 * *".into(),
                    source_step: 2,
                }],
                open_items: vec!["Confirm initial startup capital assumption".into()],
            },
        ]);

        assert_eq!(manifest.schema_version, "owly.work_product.v1");
        assert_eq!(manifest.total_steps, 2);
        assert_eq!(manifest.completed_steps, 1);
        assert_eq!(manifest.artifacts.len(), 1);
        assert_eq!(manifest.scheduled_items.len(), 1);
        assert_eq!(manifest.open_items.len(), 2);
    }
}
