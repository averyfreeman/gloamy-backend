//! Profile-scoped skill router for zero-context external skill discovery.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct CatalogEnvelope {
    #[serde(default)]
    skills: Vec<CatalogEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct CatalogEntry {
    pub name: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BundlesEnvelope {
    #[serde(default)]
    bundles: HashMap<String, BundleDef>,
}

#[derive(Debug, Deserialize)]
struct BundleDef {
    #[serde(default)]
    skills: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct RouteMatch {
    pub name: String,
    pub category: String,
    pub path: String,
    pub score: u32,
    pub matched_terms: Vec<String>,
}

fn default_catalog_candidates(workspace_dir: &Path) -> Vec<PathBuf> {
    let mut candidates = vec![workspace_dir.join("skills-index.json")];
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        candidates.push(h.join(".gloamy").join("skills-index.json"));
        candidates.push(
            h.join("build")
                .join("ai-stuff")
                .join("skills")
                .join("Claude-Skills")
                .join(".codex")
                .join("skills-index.json"),
        );
        candidates.push(
            h.join("build")
                .join("ai-stuff")
                .join("skills")
                .join("Claude-Skills")
                .join("skills.json"),
        );
    }
    candidates
}

fn profile_categories(profile: &str) -> Option<&'static [&'static str]> {
    match profile.to_lowercase().as_str() {
        "all" | "*" => None,
        "coding" | "dev" | "engineering" => {
            Some(&["engineering", "workflow", "product-team", "standards"])
        }
        "devops" | "ops" | "infra" => Some(&["engineering", "workflow", "standards"]),
        "research" | "analysis" => Some(&[
            "research",
            "research-ops",
            "data-analytics",
            "documentation",
        ]),
        "finance" => Some(&["finance", "business-growth"]),
        "marketing" | "content" => Some(&["marketing", "business-growth", "sales-success"]),
        _ => None,
    }
}

fn load_bundle_allowlist(catalog_path: &Path, profile: &str) -> Option<HashSet<String>> {
    // Check sibling/parent bundles.json (Claude-Skills layout)
    let mut probe_dirs = Vec::new();
    if let Some(p) = catalog_path.parent() {
        probe_dirs.push(p.to_path_buf());
        if let Some(gp) = p.parent() {
            probe_dirs.push(gp.to_path_buf());
        }
    }
    for dir in probe_dirs {
        let bundles_file = dir.join("bundles.json");
        if let Ok(raw) = std::fs::read(&bundles_file) {
            if let Ok(env) = serde_json::from_slice::<BundlesEnvelope>(&raw) {
                if let Some(bundle) = env.bundles.get(profile) {
                    let set = bundle
                        .skills
                        .iter()
                        .map(|s| s.rsplit('/').next().unwrap_or(s).to_lowercase())
                        .collect();
                    return Some(set);
                }
            }
        }
    }
    None
}

fn tokenize(text: &str) -> Vec<String> {
    const STOPWORDS: &[&str] = &[
        "a", "an", "and", "for", "from", "help", "how", "i", "in", "is", "me", "my", "of", "on",
        "or", "the", "this", "to", "use", "with",
    ];
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|w| w.len() >= 2 && !STOPWORDS.contains(w))
        .map(str::to_string)
        .collect()
}

pub(crate) fn score_entries(
    entries: &[CatalogEntry],
    intent: &str,
    profile: Option<&str>,
    bundle_allowlist: Option<&HashSet<String>>,
    top: usize,
) -> Vec<RouteMatch> {
    let query_terms = tokenize(intent);
    if query_terms.is_empty() {
        return Vec::new();
    }
    let intent_lower = intent.to_lowercase();
    let cat_filter = profile.and_then(profile_categories);

    let mut scored: Vec<RouteMatch> = entries
        .iter()
        .filter(|entry| {
            if let Some(allow) = bundle_allowlist {
                return allow.contains(&entry.name.to_lowercase());
            }
            if let Some(allowed_cats) = cat_filter {
                let cat = entry
                    .category
                    .as_deref()
                    .or(entry.domain.as_deref())
                    .unwrap_or("")
                    .to_lowercase();
                return allowed_cats.iter().any(|c| *c == cat);
            }
            true
        })
        .filter_map(|entry| {
            let name_l = entry.name.to_lowercase();
            let cat_l = entry
                .category
                .as_deref()
                .or(entry.domain.as_deref())
                .unwrap_or("general")
                .to_lowercase();
            let desc_l = entry.description.to_lowercase();
            let tags_l: Vec<String> = entry.tags.iter().map(|t| t.to_lowercase()).collect();

            let mut score = 0u32;
            let mut matched = Vec::new();
            for term in &query_terms {
                let mut hit = false;
                if name_l.contains(term.as_str()) {
                    score += 5;
                    hit = true;
                }
                if cat_l.contains(term.as_str()) || tags_l.iter().any(|t| t.contains(term.as_str()))
                {
                    score += 3;
                    hit = true;
                }
                if desc_l.contains(term.as_str()) {
                    score += 1;
                    hit = true;
                }
                if hit {
                    matched.push(term.clone());
                }
            }

            if name_l == intent_lower || intent_lower.contains(&name_l) {
                score += 10;
            }

            if score == 0 {
                return None;
            }

            let resolved_path = entry
                .source
                .as_deref()
                .or(entry.path.as_deref())
                .unwrap_or(&entry.name)
                .to_string();

            Some(RouteMatch {
                name: entry.name.clone(),
                category: cat_l,
                path: resolved_path,
                score,
                matched_terms: matched,
            })
        })
        .collect();

    scored.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.cmp(&b.name)));
    scored.truncate(top.max(1));
    scored
}

pub(crate) fn run_route(
    workspace_dir: &Path,
    intent_parts: &[String],
    profile: Option<&str>,
    catalog: Option<&Path>,
    top: Option<usize>,
    json_out: bool,
) -> Result<()> {
    let intent = intent_parts.join(" ").trim().to_string();
    if intent.is_empty() {
        bail!("Intent cannot be empty. Example: gloamy skills route \"audit openapi contract\"");
    }

    let catalog_path = match catalog {
        Some(p) => p.to_path_buf(),
        None => default_catalog_candidates(workspace_dir)
            .into_iter()
            .find(|p| p.is_file())
            .context("No skills catalog found. Pass --catalog <skills-index.json>.")?,
    };

    let raw = std::fs::read(&catalog_path)
        .with_context(|| format!("Failed to read catalog at {}", catalog_path.display()))?;
    let env: CatalogEnvelope = serde_json::from_slice(&raw)
        .with_context(|| format!("Invalid skills catalog JSON at {}", catalog_path.display()))?;

    let active_profile = profile.unwrap_or("coding");
    let bundle_allow = load_bundle_allowlist(&catalog_path, active_profile);
    let matches = score_entries(
        &env.skills,
        &intent,
        Some(active_profile),
        bundle_allow.as_ref(),
        top.unwrap_or(5),
    );

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "intent": intent,
                "profile": active_profile,
                "catalog": catalog_path,
                "total_indexed": env.skills.len(),
                "matches": matches,
            }))?
        );
        return Ok(());
    }

    println!();
    println!(
        "Skill Router (profile: {active_profile}, indexed: {} skills)",
        env.skills.len()
    );
    if matches.is_empty() {
        println!("  No strong matches. Try `--profile all` or broader terms.");
    } else {
        for (idx, m) in matches.iter().enumerate() {
            println!(
                "  {}. {} [{}] (score={}) -> {}",
                idx + 1,
                console::style(&m.name).white().bold(),
                m.category,
                m.score,
                m.path
            );
        }
    }
    println!();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<CatalogEntry> {
        vec![
            CatalogEntry {
                name: "api-design-reviewer".into(),
                source: Some("engineering/api-design-reviewer".into()),
                path: None,
                category: Some("engineering".into()),
                domain: None,
                description: "Review OpenAPI contracts and REST endpoint ergonomics".into(),
                tags: vec!["openapi".into(), "rest".into()],
            },
            CatalogEntry {
                name: "paid-ads".into(),
                source: Some("marketing/paid-ads".into()),
                path: None,
                category: Some("marketing".into()),
                domain: None,
                description: "Manage paid ad campaigns and OpenAPI conversion tracking".into(),
                tags: vec!["ads".into()],
            },
        ]
    }

    #[test]
    fn coding_profile_filters_out_marketing_skills() {
        let matches = score_entries(
            &sample_entries(),
            "openapi contract",
            Some("coding"),
            None,
            5,
        );
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "api-design-reviewer");
    }

    #[test]
    fn all_profile_includes_every_category() {
        let matches = score_entries(&sample_entries(), "openapi", Some("all"), None, 5);
        assert_eq!(matches.len(), 2);
    }
}
