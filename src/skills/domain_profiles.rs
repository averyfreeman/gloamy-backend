//! Reviewed inline guidance for broad profiles based on Claude-Skills.

use super::Skill;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("domain_profiles.json")).expect("invalid embedded catalog")
});
#[derive(Deserialize)]
struct Catalog {
    source_revision: String,
    profiles: Vec<DomainProfile>,
}
#[derive(Deserialize)]
pub(super) struct DomainProfile {
    pub id: String,
    pub name: String,
    pub domains: Vec<String>,
    pub example: String,
    pub inventory_count: usize,
    pub skills: Vec<ReviewedSkill>,
}
#[derive(Deserialize, Serialize)]
pub(super) struct ReviewedSkill {
    pub id: String,
    pub source_path: String,
    pub source_sha256: String,
    pub guidance: String,
}

impl DomainProfile {
    pub fn source_revision(&self) -> &'static str {
        &CATALOG.source_revision
    }

    pub fn revision(&self) -> String {
        // Example prompts and inventory counts do not change an active scope.
        let selection = serde_json::to_vec(&(&self.id, &self.domains, &self.skills))
            .expect("domain selection is serializable");
        hex::encode(Sha256::digest(selection))
    }

    pub fn load(&self, expected_revision: &str) -> anyhow::Result<Vec<Skill>> {
        anyhow::ensure!(
            self.revision() == expected_revision,
            "Reviewed profile revision is unavailable"
        );
        Ok(self
            .skills
            .iter()
            .map(|skill| Skill {
                name: skill.id.clone(),
                description: format!(
                    "Reviewed guidance adapted from Claude-Skills/{}",
                    skill.source_path
                ),
                version: skill.source_sha256.clone(),
                author: None,
                tags: vec![super::INLINE_PROFILE_GUIDANCE.to_owned()],
                tools: Vec::new(),
                prompts: vec![skill.guidance.clone()],
                location: None,
            })
            .collect())
    }
}

pub(super) fn profiles() -> &'static [DomainProfile] {
    &CATALOG.profiles
}

pub(super) fn get(id: &str) -> Option<&'static DomainProfile> {
    profiles().iter().find(|profile| profile.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn catalog_has_disjoint_domains_and_reviewed_inline_skills() {
        let mut ids = BTreeSet::new();
        let mut domains = BTreeSet::new();
        let mut skills = BTreeSet::new();
        assert_eq!(profiles().len(), 9);
        assert_eq!(CATALOG.source_revision.len(), 40);
        assert_eq!(
            profiles()
                .iter()
                .map(|profile| profile.inventory_count)
                .sum::<usize>(),
            411
        );
        for profile in profiles() {
            assert!(ids.insert(&profile.id));
            assert!(!profile.example.trim().is_empty());
            let loaded = profile.load(&profile.revision()).unwrap();
            assert_eq!(loaded.len(), profile.skills.len());
            assert!(profile.load("previous-catalog").is_err());
            for domain in &profile.domains {
                assert!(domains.insert(domain));
                assert_eq!(
                    profile
                        .skills
                        .iter()
                        .filter(|skill| skill.id.starts_with(&format!("{domain}/")))
                        .count(),
                    2
                );
            }
            for (entry, skill) in profile.skills.iter().zip(loaded) {
                assert!(skills.insert(&entry.id));
                assert_eq!(entry.source_sha256.len(), 64);
                assert!(entry.source_path.ends_with("/SKILL.md"));
                assert!(skill.tools.is_empty() && skill.location.is_none());
                assert_eq!(skill.prompts, [entry.guidance.clone()]);
            }
        }
        assert_eq!(domains.len(), 21);
        assert_eq!(skills.len(), 42);
        assert!(
            get("finance")
                .unwrap()
                .load(&get("people-productivity").unwrap().revision())
                .is_err()
        );
        assert!(get("../finance").is_none());
    }
}
