//! Reviewed macOS office skill catalog and workspace preview.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::Path,
};

pub(crate) const CATALOG_REVISION: &str =
    "2922a22d4e0a98c073a9a8b0455b8a283f37c365aec97e04f2cd27b19d5797cf";
const PACKAGES: [(&str, &str); 4] = [
    (
        "automating-calendar",
        "a510c8909f9be1963478d6bf9b95932ea21e32eb29743ed80a9dd7580d353d85",
    ),
    (
        "automating-mac-apps",
        "ccb710d7f5123acf344d1b3052bb721092da64a514ee839450f94ee0639d6517",
    ),
    (
        "automating-notes",
        "e6cf4e7c54a6abc2469376c86e6d9bb365eab4a8453b575797483cb412427363",
    ),
    (
        "automating-reminders",
        "9fbb0844363efdd91f5a9f3caf6edcac2111a29864bb7bf0f245719d3aec5026",
    ),
];

#[derive(Serialize)]
pub(crate) struct Summary {
    pub id: &'static str,
    pub name: &'static str,
    pub platform: &'static str,
}

pub(crate) const OFFICE: Summary = Summary {
    id: "office-assistant",
    name: "Office assistant",
    platform: "macos",
};

#[derive(Serialize)]
pub(crate) struct Preview {
    #[serde(flatten)]
    profile: Summary,
    catalog_revision: &'static str,
    host_supported: bool,
    pub(crate) ready: bool,
    skills: Vec<SkillPreview>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum PackageStatus {
    Ready,
    Missing,
    Invalid,
    Changed,
}

#[derive(Serialize)]
struct SkillPreview {
    id: String,
    status: PackageStatus,
}

pub(crate) fn preview(workspace: &Path) -> Preview {
    let root = super::skills_dir(workspace);
    let root_status = directory_status(&root);
    let skills: Vec<_> = PACKAGES
        .into_iter()
        .map(|(package, expected)| {
            let status = match root_status {
                PackageStatus::Ready => package_status(&root.join(package), expected),
                PackageStatus::Missing => PackageStatus::Missing,
                _ => PackageStatus::Invalid,
            };
            SkillPreview {
                id: format!("macos/{package}"),
                status,
            }
        })
        .collect();
    let host_supported = cfg!(target_os = "macos");
    Preview {
        profile: OFFICE,
        catalog_revision: CATALOG_REVISION,
        host_supported,
        ready: host_supported
            && skills
                .iter()
                .all(|skill| skill.status == PackageStatus::Ready),
        skills,
    }
}

/// Resolve only the four reviewed packages, without invoking any other loader.
pub(crate) fn load_reviewed(workspace: &Path) -> anyhow::Result<Vec<super::Skill>> {
    anyhow::ensure!(
        cfg!(target_os = "macos"),
        "This profile requires a macOS daemon"
    );
    let root = super::skills_dir(workspace);
    anyhow::ensure!(
        directory_status(&root) == PackageStatus::Ready,
        "The office skill directory is unavailable"
    );
    PACKAGES
        .iter()
        .map(|(name, expected)| {
            let folder = root.join(name);
            anyhow::ensure!(
                package_status(&folder, expected) == PackageStatus::Ready,
                "Reviewed package {name} is missing, changed or invalid"
            );
            let skill = super::load_skill_md(&folder.join("SKILL.md"), &folder)?;
            anyhow::ensure!(skill.name == *name, "Unexpected office skill name");
            Ok(skill)
        })
        .collect()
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
    fn pin_matches_contrib_and_preview_excludes_other_skills() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().join("skills");
        fs::create_dir_all(root.join("automating-mail")).unwrap();
        fs::write(root.join("automating-mail/SKILL.md"), "Extra").unwrap();
        let result = preview(workspace.path());
        assert!(!result.ready);
        assert_eq!(result.skills.len(), 4);
        assert!(
            result
                .skills
                .iter()
                .all(|skill| skill.status == PackageStatus::Missing)
        );
        assert!(result.skills.iter().all(|skill| !skill.id.contains("mail")));

        let contrib = Path::new(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for (name, expected) in PACKAGES {
            assert_eq!(
                package_status(&contrib.join(name), expected),
                PackageStatus::Ready,
                "{name}"
            );
        }
    }

    #[test]
    fn distinguishes_changed_and_invalid_packages() {
        let workspace = tempfile::tempdir().unwrap();
        let package = workspace.path().join("skills/automating-calendar");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("SKILL.md"), "different").unwrap();
        assert_eq!(
            preview(workspace.path()).skills[0].status,
            PackageStatus::Changed
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(package.join("SKILL.md"), package.join("alias")).unwrap();
            assert_eq!(
                preview(workspace.path()).skills[0].status,
                PackageStatus::Invalid
            );
        }
    }
}
