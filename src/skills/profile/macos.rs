use super::{PackageStatus, SkillPreview, directory_status, package_status};
use crate::skills::{self, Skill};
use serde::Deserialize;
use sha2::{Digest, Sha256};
#[cfg(target_os = "macos")]
use std::{collections::BTreeSet, process::Command};
use std::{path::Path, sync::LazyLock};

#[derive(Deserialize)]
struct Package {
    id: String,
    #[serde(default)]
    skill_name: Option<String>,
    sha256: String,
    apps: Vec<String>,
}

impl Package {
    fn skill_name(&self) -> &str {
        self.skill_name.as_deref().unwrap_or(&self.id)
    }
}

static PACKAGES: LazyLock<Vec<Package>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../macos_packages.json"))
        .expect("invalid reviewed macOS skill package catalog")
});

pub(super) fn installed_apps() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        let ids: BTreeSet<_> = PACKAGES
            .iter()
            .flat_map(|package| package.apps.iter().cloned())
            .collect();
        let Ok(ids) = serde_json::to_string(&ids) else {
            return Vec::new();
        };
        let script = format!(
            "ObjC.import('AppKit'); const workspace = $.NSWorkspace.sharedWorkspace; const ids = {ids}; ids.filter(id => !workspace.URLForApplicationWithBundleIdentifier(id).isNil()).join('\\n');"
        );
        if let Ok(output) = Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", &script])
            .output()
            && output.status.success()
        {
            return String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(str::to_owned)
                .collect();
        }
    }
    Vec::new()
}

pub(super) fn preview(workspace: &Path, apps: &[String]) -> (Vec<SkillPreview>, u16) {
    let root = skills::skills_dir(workspace);
    let root_status = directory_status(&root);
    let mut mask = 0_u16;
    let skills = PACKAGES
        .iter()
        .enumerate()
        .map(|(index, package)| {
            let app_installed = package.apps.is_empty()
                || package
                    .apps
                    .iter()
                    .any(|app| apps.iter().any(|installed| installed == app));
            let status = if !app_installed {
                PackageStatus::AppMissing
            } else {
                match root_status {
                    PackageStatus::Ready => {
                        package_status(&root.join(&package.id), &package.sha256)
                    }
                    PackageStatus::Missing => PackageStatus::Missing,
                    _ => PackageStatus::Invalid,
                }
            };
            if status == PackageStatus::Ready {
                mask |= 1_u16 << index;
            }
            SkillPreview {
                id: format!("macos/{}", package.skill_name()),
                status,
                optional: true,
                guidance: None,
            }
        })
        .collect();
    (skills, mask)
}

pub(super) fn revision(base_revision: &str, mask: u16) -> String {
    if mask == 0 {
        return base_revision.to_owned();
    }
    let selected: Vec<_> = PACKAGES
        .iter()
        .enumerate()
        .filter(|(index, _)| mask & (1_u16 << index) != 0)
        .map(|(_, package)| (&package.id, package.skill_name(), &package.sha256))
        .collect();
    let mut hasher = Sha256::new();
    hasher.update(base_revision);
    hasher.update(serde_json::to_vec(&selected).expect("package selection is serializable"));
    format!("{}~{mask:04x}", hex::encode(hasher.finalize()))
}

pub(super) fn mask_for_revision(base_revision: &str, selected_revision: &str) -> Option<u16> {
    if selected_revision == base_revision {
        return Some(0);
    }
    let (_, mask) = selected_revision.rsplit_once('~')?;
    let mask = u16::from_str_radix(mask, 16).ok()?;
    if revision(base_revision, mask) == selected_revision {
        Some(mask)
    } else {
        None
    }
}

pub(super) fn load(workspace: &Path, mask: u16) -> anyhow::Result<Vec<Skill>> {
    anyhow::ensure!(
        cfg!(target_os = "macos") || mask == 0,
        "macOS computer-use skills require a macOS daemon"
    );
    load_scope(workspace, mask, &installed_apps())
}

fn load_scope(workspace: &Path, mask: u16, apps: &[String]) -> anyhow::Result<Vec<Skill>> {
    let root = skills::skills_dir(workspace);
    anyhow::ensure!(
        super::directory_status(&root) == PackageStatus::Ready,
        "The macOS skill directory is unavailable"
    );
    let mut skills = Vec::new();
    for (index, package) in PACKAGES.iter().enumerate() {
        if mask & (1_u16 << index) == 0 {
            continue;
        }
        anyhow::ensure!(
            package.apps.is_empty()
                || package
                    .apps
                    .iter()
                    .any(|app| apps.iter().any(|installed| installed == app)),
            "A pinned macOS app is no longer installed"
        );
        let folder = root.join(&package.id);
        anyhow::ensure!(
            package_status(&folder, &package.sha256) == PackageStatus::Ready,
            "Reviewed macOS skill package {} is missing, changed or invalid",
            package.id
        );
        let skill = skills::load_skill_md(&folder.join("SKILL.md"), &folder)?;
        anyhow::ensure!(
            skill.name == package.skill_name(),
            "Unexpected macOS skill name"
        );
        skills.push(skill);
    }
    Ok(skills)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, fs, path::PathBuf};

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let destination = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &destination);
            } else {
                fs::copy(entry.path(), destination).unwrap();
            }
        }
    }

    #[test]
    fn catalog_covers_and_fingerprints_every_contrib_package() {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        let expected: BTreeSet<_> = fs::read_dir(&source)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        let actual: BTreeSet<_> = PACKAGES.iter().map(|package| package.id.clone()).collect();
        assert_eq!(actual, expected);
        for package in PACKAGES.iter() {
            assert_eq!(
                package_status(&source.join(&package.id), &package.sha256),
                PackageStatus::Ready,
                "{}",
                package.id
            );
        }
    }

    #[test]
    fn only_staged_packages_with_installed_apps_are_pinned() {
        let workspace = tempfile::tempdir().unwrap();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for package in PACKAGES.iter() {
            copy_tree(
                &source.join(&package.id),
                &skills::skills_dir(workspace.path()).join(&package.id),
            );
        }
        let (_, generic_mask) = preview(workspace.path(), &[]);
        let generic_ids: Vec<_> = PACKAGES
            .iter()
            .enumerate()
            .filter(|(index, _)| generic_mask & (1_u16 << index) != 0)
            .map(|(_, package)| package.id.as_str())
            .collect();
        assert_eq!(generic_ids, ["automating-mac-apps", "mac_use"]);

        let apps = vec![
            "com.apple.iCal".to_owned(),
            "com.apple.iWork.Numbers".to_owned(),
        ];
        let (preview, mask) = preview(workspace.path(), &apps);
        assert_eq!(preview.len(), 16);
        assert_eq!(preview[0].status, PackageStatus::Ready);
        assert_eq!(preview[1].status, PackageStatus::AppMissing);
        assert_eq!(preview[9].status, PackageStatus::Ready);
        assert_eq!(mask.count_ones(), 4);
    }

    #[test]
    fn pinned_scope_loads_exact_packages_and_rejects_changed_assets() {
        let workspace = tempfile::tempdir().unwrap();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for package in PACKAGES.iter().take(2) {
            copy_tree(
                &source.join(&package.id),
                &skills::skills_dir(workspace.path()).join(&package.id),
            );
        }
        let mask = 0b11;
        let app_ids: Vec<_> = PACKAGES
            .iter()
            .flat_map(|package| package.apps.iter().cloned())
            .collect();
        assert_eq!(
            load_scope(workspace.path(), mask, &app_ids).unwrap().len(),
            2
        );
        fs::write(
            skills::skills_dir(workspace.path()).join("automating-chrome/SKILL.md"),
            "changed",
        )
        .unwrap();
        assert!(load_scope(workspace.path(), mask, &app_ids).is_err());
    }

    #[test]
    fn public_loader_rejects_macos_skills_on_other_platforms() {
        if !cfg!(target_os = "macos") {
            assert!(load(Path::new("."), 1).is_err());
        }
    }

    #[test]
    fn pinned_scope_rechecks_root_and_installed_app_requirements() {
        let workspace = tempfile::tempdir().unwrap();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for package in PACKAGES.iter().take(2) {
            copy_tree(
                &source.join(&package.id),
                &skills::skills_dir(workspace.path()).join(&package.id),
            );
        }
        let app_ids: Vec<_> = PACKAGES
            .iter()
            .flat_map(|package| package.apps.iter().cloned())
            .collect();
        let mask = 0b11;
        assert!(load_scope(workspace.path(), mask, &app_ids).is_ok());
        assert!(load_scope(workspace.path(), mask, &[]).is_err());

        let root = skills::skills_dir(workspace.path());
        let moved = workspace.path().join("skills-moved");
        fs::rename(&root, &moved).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&moved, &root).unwrap();
        assert!(load_scope(workspace.path(), mask, &app_ids).is_err());
    }

    #[test]
    fn revision_encodes_scope_and_rejects_invalid_masks() {
        let base = "domain-revision";
        let revision = revision(base, 0x00a5);
        assert_eq!(mask_for_revision(base, &revision), Some(0x00a5));
        assert_eq!(
            mask_for_revision(base, &revision.replace("~00a5", "~00A5")),
            None
        );
        assert_eq!(mask_for_revision(base, base), Some(0));
        assert_eq!(mask_for_revision(base, "unknown~ffff"), None);
    }
}
