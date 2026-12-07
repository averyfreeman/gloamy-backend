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

const CATALOG_REVISION: &str = "2922a22d4e0a98c073a9a8b0455b8a283f37c365aec97e04f2cd27b19d5797cf";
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

const OPTIONAL: [(&str, &str, &str); 3] = [
    (
        "automating-keynote",
        "d5bac85e4e5ff17cbe995ea1521c62f22ecb2c4a68987ad322d338f86ddd4635",
        "com.apple.iWork.Keynote",
    ),
    (
        "automating-numbers",
        "d5aea16ae343626ab14f03219d5f4d27abb06aa00dbd8cce66156868c0f82b5c",
        "com.apple.iWork.Numbers",
    ),
    (
        "automating-pages",
        "e463062126d3413404fb57c02270832c5e32a7825104f65e133596d448ae72e5",
        "com.apple.iWork.Pages",
    ),
];

fn installed_office_apps() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        let result = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-l",
                "JavaScript",
                "-e",
                r#"
                ObjC.import("AppKit");
                const workspace = $.NSWorkspace.sharedWorkspace;
                ["Keynote", "Numbers", "Pages"]
                    .filter(name => ["com.apple." + name, "com.apple.iWork." + name]
                        .some(id => !workspace.URLForApplicationWithBundleIdentifier(id).isNil()))
                    .map(name => "com.apple.iWork." + name)
                    .join("\n");
            "#,
            ])
            .output();
        if let Ok(output) = result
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

fn revision(mask: usize) -> String {
    if mask == 0 {
        return CATALOG_REVISION.to_owned();
    }
    let mut hasher = Sha256::new();
    hasher.update(CATALOG_REVISION);
    for (index, (package, digest, _)) in OPTIONAL.iter().enumerate() {
        if mask & (1 << index) != 0 {
            hasher.update(b"\0");
            hasher.update(package);
            hasher.update(b"\0");
            hasher.update(digest);
        }
    }
    hex::encode(hasher.finalize())
}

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
    if id == OFFICE.id {
        return load_reviewed(workspace, revision);
    }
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

pub(crate) fn preview(workspace: &Path) -> Preview {
    preview_with_apps(workspace, &installed_office_apps())
}

fn preview_with_apps(workspace: &Path, apps: &[String]) -> Preview {
    let root = super::skills_dir(workspace);
    let root_status = directory_status(&root);
    let status_at = |package, expected| match root_status {
        PackageStatus::Ready => package_status(&root.join(package), expected),
        PackageStatus::Missing => PackageStatus::Missing,
        _ => PackageStatus::Invalid,
    };
    let mut skills: Vec<_> = PACKAGES
        .into_iter()
        .map(|(package, expected)| SkillPreview {
            id: format!("macos/{package}"),
            status: status_at(package, expected),
            optional: false,
            guidance: None,
        })
        .collect();
    let host_supported = cfg!(target_os = "macos");
    let ready = host_supported
        && skills
            .iter()
            .all(|skill| skill.status == PackageStatus::Ready);
    let mut mask = 0;
    for (index, (package, digest, app)) in OPTIONAL.into_iter().enumerate() {
        let status = if apps.iter().any(|installed| installed == app) {
            status_at(package, digest)
        } else {
            PackageStatus::AppMissing
        };
        if status == PackageStatus::Ready {
            mask |= 1 << index;
        }
        skills.push(SkillPreview {
            id: format!("macos/{package}"),
            status,
            optional: true,
            guidance: None,
        });
    }
    Preview {
        profile: OFFICE,
        catalog_revision: revision(mask),
        host_supported,
        ready,
        skills,
        domains: None,
        example: None,
        inventory_count: None,
        source_revision: None,
    }
}

/// Load the packages pinned at conversation creation without rediscovering skills.
pub(crate) fn load_reviewed(
    workspace: &Path,
    selected_revision: &str,
) -> anyhow::Result<Vec<super::Skill>> {
    anyhow::ensure!(
        cfg!(target_os = "macos"),
        "This profile requires a macOS daemon"
    );
    let mask = (0..(1 << OPTIONAL.len()))
        .find(|&mask| revision(mask) == selected_revision)
        .ok_or_else(|| anyhow::anyhow!("Unknown office skill revision"))?;
    if mask != 0 {
        let apps = installed_office_apps();
        for (index, (_, _, app)) in OPTIONAL.iter().enumerate() {
            anyhow::ensure!(
                mask & (1 << index) == 0 || apps.iter().any(|installed| installed == app),
                "A pinned Office app is no longer installed"
            );
        }
    }
    let root = super::skills_dir(workspace);
    anyhow::ensure!(
        directory_status(&root) == PackageStatus::Ready,
        "The office skill directory is unavailable"
    );
    let optional = OPTIONAL
        .iter()
        .enumerate()
        .filter_map(|(index, &(name, digest, _))| {
            (mask & (1 << index) != 0).then_some((name, digest))
        });
    PACKAGES
        .into_iter()
        .chain(optional)
        .map(|(name, expected)| {
            let folder = root.join(name);
            anyhow::ensure!(
                package_status(&folder, expected) == PackageStatus::Ready,
                "Reviewed package {name} is missing, changed or invalid"
            );
            let skill = super::load_skill_md(&folder.join("SKILL.md"), &folder)?;
            anyhow::ensure!(skill.name == name, "Unexpected office skill name");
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

    #[test]
    fn pin_matches_contrib_and_preview_excludes_other_skills() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().join("skills");
        fs::create_dir_all(root.join("automating-mail")).unwrap();
        fs::write(root.join("automating-mail/SKILL.md"), "Extra").unwrap();
        let result = preview_with_apps(workspace.path(), &[]);
        assert!(!result.ready);
        assert_eq!(result.skills.len(), 7);
        assert_eq!(result.catalog_revision, CATALOG_REVISION);
        assert!(
            result
                .skills
                .iter()
                .filter(|skill| !skill.optional)
                .all(|skill| skill.status == PackageStatus::Missing)
        );
        assert!(result.skills.iter().all(|skill| !skill.id.contains("mail")));

        let contrib = Path::new(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for (name, expected) in PACKAGES
            .into_iter()
            .chain(OPTIONAL.map(|(name, digest, _)| (name, digest)))
        {
            assert_eq!(
                package_status(&contrib.join(name), expected),
                PackageStatus::Ready,
                "{name}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn old_office_threads_remain_loadable_without_a_public_office_profile() {
        let workspace = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        for (package, _) in PACKAGES {
            let destination = workspace.path().join("skills").join(package);
            fs::create_dir_all(&destination).unwrap();
            for entry in fs::read_dir(source.join(package)).unwrap() {
                let entry = entry.unwrap();
                if entry.file_type().unwrap().is_dir() {
                    copy_profile_tree(&entry.path(), &destination.join(entry.file_name()));
                } else {
                    fs::copy(entry.path(), destination.join(entry.file_name())).unwrap();
                }
            }
        }
        assert!(!exists(OFFICE.id));
        assert_eq!(
            load(workspace.path(), OFFICE.id, CATALOG_REVISION)
                .unwrap()
                .len(),
            4
        );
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

    #[test]
    fn staged_iwork_packages_join_only_when_the_app_is_available() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path().join("skills");
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("contrib/skills-macos");
        fn copy_package(source: &Path, destination: &Path) {
            fs::create_dir_all(destination).unwrap();
            for item in fs::read_dir(source).unwrap() {
                let item = item.unwrap();
                let target = destination.join(item.file_name());
                if item.file_type().unwrap().is_dir() {
                    copy_package(&item.path(), &target);
                } else {
                    fs::copy(item.path(), target).unwrap();
                }
            }
        }
        for (name, _, _) in OPTIONAL {
            copy_package(&source.join(name), &root.join(name));
        }
        let absent = preview_with_apps(workspace.path(), &[]);
        assert_eq!(absent.catalog_revision, CATALOG_REVISION);
        assert_eq!(absent.skills[5].status, PackageStatus::AppMissing);
        let included = preview_with_apps(workspace.path(), &["com.apple.iWork.Numbers".to_owned()]);
        assert_eq!(included.skills[5].status, PackageStatus::Ready);
        assert_eq!(included.skills[6].status, PackageStatus::AppMissing);
        assert_eq!(included.catalog_revision, revision(2));
        assert_ne!(included.catalog_revision, absent.catalog_revision);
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
