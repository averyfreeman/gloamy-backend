//! Reviewed portable domain profiles with a shared macOS skill layer.

use super::domain_profiles;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
};

mod macos;

#[derive(Serialize)]
pub(crate) struct Summary {
    pub id: &'static str,
    pub name: &'static str,
    pub platform: &'static str,
}

#[derive(Serialize)]
pub(crate) struct Preview {
    #[serde(flatten)]
    profile: Summary,
    pub(crate) catalog_revision: String,
    host_supported: bool,
    pub(crate) ready: bool,
    skills: Vec<SkillPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    domains: Option<&'static [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    example: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inventory_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_revision: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum PackageStatus {
    Ready,
    Missing,
    Invalid,
    Changed,
    AppMissing,
}

#[derive(Serialize)]
struct SkillPreview {
    id: String,
    status: PackageStatus,
    optional: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    guidance: Option<&'static str>,
}

fn summary(profile: &'static domain_profiles::DomainProfile) -> Summary {
    Summary {
        id: &profile.id,
        name: &profile.name,
        platform: "any",
    }
}

pub(crate) fn summaries() -> Vec<Summary> {
    domain_profiles::profiles().iter().map(summary).collect()
}

pub(crate) fn exists(id: &str) -> bool {
    domain_profiles::get(id).is_some()
}

pub(crate) fn inspect(workspace: &Path, id: &str) -> Option<Preview> {
    let profile = domain_profiles::get(id)?;
    let (mut macos_skills, macos_mask) = if cfg!(target_os = "macos") {
        macos::preview(workspace, &macos::installed_apps())
    } else {
        (Vec::new(), 0)
    };
    let mut skills: Vec<_> = profile
        .skills
        .iter()
        .map(|skill| SkillPreview {
            id: skill.id.clone(),
            status: PackageStatus::Ready,
            optional: false,
            guidance: Some(&skill.guidance),
        })
        .collect();
    skills.append(&mut macos_skills);
    Some(Preview {
        profile: summary(profile),
        catalog_revision: macos::revision(&profile.revision(), macos_mask),
        host_supported: true,
        ready: true,
        skills,
        domains: Some(&profile.domains),
        example: Some(&profile.example),
        inventory_count: Some(profile.inventory_count),
        source_revision: Some(profile.source_revision()),
    })
}

pub(crate) fn load(
    workspace: &Path,
    id: &str,
    revision: &str,
) -> anyhow::Result<Vec<super::Skill>> {
    let profile =
        domain_profiles::get(id).ok_or_else(|| anyhow::anyhow!("Unknown skill profile"))?;
    let legacy_revision = profile.revision();
    if revision == legacy_revision {
        return profile.load(revision);
    }
    let mask = macos::mask_for_revision(&legacy_revision, revision)
        .ok_or_else(|| anyhow::anyhow!("Reviewed profile revision is unavailable"))?;
    let mut skills = profile.load(&legacy_revision)?;
    skills.extend(macos::load(workspace, mask)?);
    Ok(skills)
}

fn directory_status(path: &Path) -> PackageStatus {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_dir() => PackageStatus::Ready,
        Err(error) if error.kind() == io::ErrorKind::NotFound => PackageStatus::Missing,
        _ => PackageStatus::Invalid,
    }
}

fn package_status(root: &Path, expected: &str) -> PackageStatus {
    match directory_status(root) {
        PackageStatus::Ready => {}
        status => return status,
    }
    match root.join("SKILL.md").symlink_metadata() {
        Ok(meta) if meta.is_file() => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return PackageStatus::Missing,
        _ => return PackageStatus::Invalid,
    }
    match fingerprint(root) {
        Ok(digest) if digest == expected => PackageStatus::Ready,
        Ok(_) => PackageStatus::Changed,
        Err(_) => PackageStatus::Invalid,
    }
}

fn fingerprint(root: &Path) -> anyhow::Result<String> {
    let root = root.canonicalize()?;
    let mut remaining_bytes = 16 * 1024 * 1024;
    let mut remaining_entries = 512;
    let mut files = BTreeMap::new();
    let mut dirs = vec![root.clone()];
    while let Some(directory) = dirs.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            anyhow::ensure!(remaining_entries > 0, "too many profile assets");
            remaining_entries -= 1;
            let kind = entry.file_type()?;
            anyhow::ensure!(!kind.is_symlink(), "symlink in profile assets");
            let path = entry.path().canonicalize()?;
            let relative = path.strip_prefix(&root)?;
            let name = relative
                .to_str()
                .ok_or_else(|| anyhow::anyhow!("non-UTF-8 profile asset"))?;
            if kind.is_dir() {
                dirs.push(path);
            } else {
                anyhow::ensure!(kind.is_file(), "unsupported profile asset");
                let mut data = Vec::new();
                fs::File::open(path.clone())?
                    .take(remaining_bytes + 1)
                    .read_to_end(&mut data)?;
                anyhow::ensure!(
                    data.len() as u64 <= remaining_bytes,
                    "profile assets exceed size limit"
                );
                remaining_bytes -= data.len() as u64;
                files.insert(
                    name.replace(std::path::MAIN_SEPARATOR, "/"),
                    hex::encode(Sha256::digest(data)),
                );
            }
        }
    }
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&files)?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_nine_domain_profiles_are_public_and_labels_are_plain() {
        let profiles = summaries();
        assert_eq!(profiles.len(), 9);
        assert!(
            profiles
                .iter()
                .all(|profile| profile.id != "office-assistant")
        );
        assert!(profiles.iter().all(|profile| {
            profile
                .id
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
                && profile
                    .name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == ' ')
        }));
    }

    #[test]
    fn preexisting_domain_revision_keeps_its_original_skill_scope() {
        let workspace = tempfile::tempdir().unwrap();
        let profile = domain_profiles::get("finance").unwrap();
        let loaded = load(workspace.path(), "finance", &profile.revision()).unwrap();
        assert_eq!(loaded.len(), 2);
        assert!(
            loaded
                .iter()
                .all(|skill| !skill.name.starts_with("automating-"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn domain_profile_includes_staged_shared_macos_skills() {
        let workspace = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for package in ["automating-mac-apps", "mac_use"] {
            let destination = workspace.path().join("skills").join(package);
            fs::create_dir_all(&destination).unwrap();
            for entry in fs::read_dir(source.join(package)).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_file() {
                    fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
                }
            }
        }

        let preview = inspect(workspace.path(), "finance").unwrap();
        let ids: Vec<_> = preview
            .skills
            .iter()
            .map(|skill| skill.id.as_str())
            .collect();
        assert!(ids.contains(&"macos/automating-mac-apps"));
        assert!(ids.contains(&"macos/mac-use"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn preview_revision_loads_the_exact_shared_macos_scope() {
        let workspace = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for package in fs::read_dir(&source).unwrap() {
            let package = package.unwrap();
            if package.file_type().unwrap().is_dir() {
                copy_profile_tree(
                    &package.path(),
                    &workspace.path().join("skills").join(package.file_name()),
                );
            }
        }
        let preview = inspect(workspace.path(), "finance").unwrap();
        let expected = preview
            .skills
            .iter()
            .filter(|skill| skill.status == PackageStatus::Ready)
            .count();
        let loaded = load(workspace.path(), "finance", &preview.catalog_revision).unwrap();
        assert_eq!(loaded.len(), expected);
    }

    #[cfg(target_os = "macos")]
    fn copy_profile_tree(source: &Path, destination: &Path) {
        fs::create_dir_all(destination).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let target = destination.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_profile_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }
}
