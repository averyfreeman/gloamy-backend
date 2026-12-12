use super::{AttachedSkillRef, AudienceScope, BucketId};
use crate::skills::domain_profiles;

impl BucketId {
    pub const ALL: [Self; 9] = [
        Self::EngineeringAnalytics,
        Self::StrategyOperations,
        Self::PeopleProductivity,
        Self::ProductDelivery,
        Self::Finance,
        Self::ResearchIndustry,
        Self::LegalQuality,
        Self::DocumentsPresentation,
        Self::MarketingSales,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::StrategyOperations => "strategy-operations",
            Self::Finance => "finance",
            Self::PeopleProductivity => "people-productivity",
            Self::ProductDelivery => "product-delivery",
            Self::EngineeringAnalytics => "engineering-analytics",
            Self::ResearchIndustry => "research-industry",
            Self::MarketingSales => "marketing-sales",
            Self::LegalQuality => "legal-quality",
            Self::DocumentsPresentation => "documents-presentation",
        }
    }

    pub fn label(self) -> &'static str {
        domain_profiles::get(self.as_str())
            .map(|p| p.name.as_str())
            .unwrap_or(self.as_str())
    }

    pub fn short_label(self) -> &'static str {
        self.label()
    }

    pub fn audience(self) -> AudienceScope {
        match self {
            Self::MarketingSales => AudienceScope::External,
            _ => AudienceScope::Internal,
        }
    }

    /// Canonical role ID matches `domain_profiles.json` 1:1.
    pub fn default_role(self) -> &'static str {
        self.as_str()
    }

    /// Map an explicit user-selected `role_mode` (canonical 9-profile ID or legacy alias)
    /// to its canonical bucket so manual role overrides take hard precedence over heuristics.
    pub fn from_role_mode(role_mode: &str) -> Option<Self> {
        match role_mode.trim().to_ascii_lowercase().as_str() {
            "engineering-analytics"
            | "engineering-lead"
            | "engineering_code"
            | "engineering"
            | "developer"
            | "data-analytics"
            | "product-tech"
            | "product / tech" => Some(Self::EngineeringAnalytics),

            "strategy-operations"
            | "operations-manager"
            | "business_ops"
            | "operations"
            | "strategy"
            | "ops" => Some(Self::StrategyOperations),

            "finance" | "finance-lead" | "financials" => Some(Self::Finance),

            "people-productivity" | "people" | "hr" | "hr-operations" | "productivity" => {
                Some(Self::PeopleProductivity)
            }

            "product-delivery" | "product" | "project-management" | "product-team" => {
                Some(Self::ProductDelivery)
            }

            "research-industry" | "research" | "research-ops" | "market-research" => {
                Some(Self::ResearchIndustry)
            }

            "marketing-sales" | "marketing-director" | "marketing_gtm" | "marketing" | "sales"
            | "sales-success" => Some(Self::MarketingSales),

            "legal-quality" | "legal-compliance" | "legal_compliance" | "legal" | "compliance"
            | "quality" => Some(Self::LegalQuality),

            "documents-presentation" | "documents" | "presentation" | "slides" | "docs" => {
                Some(Self::DocumentsPresentation)
            }

            _ => None,
        }
    }

    /// Dependency-first execution priority (prerequisites run before downstream workstreams).
    pub fn suggested_order(self) -> u8 {
        match self {
            Self::EngineeringAnalytics => 1,
            Self::ResearchIndustry => 2,
            Self::ProductDelivery => 3,
            Self::StrategyOperations => 4,
            Self::PeopleProductivity => 5,
            Self::Finance => 6,
            Self::LegalQuality => 7,
            Self::DocumentsPresentation => 8,
            Self::MarketingSales => 9,
        }
    }

    pub(super) fn cut_reason(self) -> &'static str {
        match self {
            Self::EngineeringAnalytics => {
                "Technical architecture, code review, and analytics run best as a dedicated fact-gathering step before downstream deliverables."
            }
            Self::StrategyOperations => {
                "Internal strategy, vendor operations, and service delivery belong in a dedicated operations step."
            }
            Self::Finance => {
                "Confidential financial projections and pricing models should be computed separately so figures stay verified and private."
            }
            Self::PeopleProductivity => {
                "People operations, team coordination, and workflow handoffs belong in their own focused step."
            }
            Self::ProductDelivery => {
                "Product prioritization, roadmaps, and delivery dependencies should stay scoped to a dedicated product step."
            }
            Self::ResearchIndustry => {
                "Source-grounded literature and market research run best as a dedicated evidence-gathering step."
            }
            Self::MarketingSales => {
                "Customer-facing marketing, campaigns, and sales outreach target an external audience and should stay separate from internal financials."
            }
            Self::LegalQuality => {
                "Legal, contract, and quality compliance checks benefit from a dedicated review step so risks are never missed."
            }
            Self::DocumentsPresentation => {
                "Formatting final documents and slide decks runs best after underlying facts and decisions are finalized."
            }
        }
    }

    pub(super) fn default_skills(self) -> Vec<AttachedSkillRef> {
        if let Some(profile) = domain_profiles::get(self.as_str()) {
            return profile
                .skills
                .iter()
                .take(4)
                .map(|skill| {
                    let domain = skill
                        .id
                        .split('/')
                        .next()
                        .unwrap_or(self.as_str())
                        .to_string();
                    let name = skill
                        .id
                        .split('/')
                        .nth(1)
                        .unwrap_or(&skill.id)
                        .replace('-', " ");
                    AttachedSkillRef {
                        id: skill.id.clone(),
                        name,
                        domain,
                        tokens: 900,
                        has_python_cli: false,
                    }
                })
                .collect();
        }
        Vec::new()
    }

    pub(super) fn default_plugins(self) -> Vec<String> {
        match self {
            Self::StrategyOperations | Self::MarketingSales | Self::DocumentsPresentation => {
                vec!["%owly-office-docs".into()]
            }
            Self::Finance => vec!["%revenue-deck-kit".into()],
            Self::LegalQuality => vec!["%compliance-evidence-pack".into()],
            _ => Vec::new(),
        }
    }

    pub(super) fn default_mcp(self) -> Vec<String> {
        match self {
            Self::EngineeringAnalytics | Self::StrategyOperations | Self::ProductDelivery => {
                vec!["filesystem-docs (read-only)".into()]
            }
            Self::Finance => vec!["stripe-billing-mcp (read-only)".into()],
            Self::LegalQuality => vec!["gdrive-legal-mcp (read-only)".into()],
            _ => Vec::new(),
        }
    }
}
