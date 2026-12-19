//! Both the compiler and the standalone packager publish only into owned directories.
use crate::request::{OutputError, OutputManifest, ProductShape};
use forge_project::{auth::is_reparse_or_symlink, model::sha256_hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

const RECEIPT: &str = "published-files.json";
const DATA: &str = "app_data.json";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Receipt {
    project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    publisher_id: Option<String>,
    product: Option<String>,
    shape: ProductShape,
    // Directory entries are included so that even an added empty folder blocks replacement.
    files: BTreeMap<String, Option<String>>,
}

fn unsafe_target(path: &Path) -> OutputError {
    OutputError::UnsafeTarget(path.to_path_buf())
}

fn reject_link(path: &Path) -> Result<(), OutputError> {
    if is_reparse_or_symlink(path).map_err(|_| unsafe_target(path))? {
        return Err(unsafe_target(path));
    }
    Ok(())
}

/// Check ancestors before creating missing parents. The project may contain dist/,
/// but a project root or one of its ancestors may never be the output itself.
pub fn validate_output_path(path: &Path, project: &Path) -> Result<(), OutputError> {
    if path.file_name().is_none() || path.components().any(|c| c == Component::ParentDir) {
        return Err(unsafe_target(path));
    }
    for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        reject_link(part)?;
    }
    if path.try_exists()? {
        if !path.is_dir() || project.canonicalize()?.starts_with(path.canonicalize()?) {
            return Err(unsafe_target(path));
        }
        if fs::read_dir(path)?.next().transpose()?.is_some() && !path.join(RECEIPT).is_file() {
            return Err(unsafe_target(path));
        }
    }
    Ok(())
}

fn inventory(
    root: &Path,
    mutable_data: bool,
) -> Result<BTreeMap<String, Option<String>>, OutputError> {
    let mut files = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            reject_link(&path)?;
            let rel = path
                .strip_prefix(root)
                .expect("child of inventory root")
                .to_str()
                .ok_or_else(|| unsafe_target(&path))?
                .replace('\\', "/");
            let ty = entry.file_type()?;
            let hash = if ty.is_dir() {
                stack.push(path);
                None
            } else if ty.is_file() {
                if rel == RECEIPT || (mutable_data && rel == DATA) {
                    continue;
                }
                let mut digest = Sha256::new();
                std::io::copy(&mut fs::File::open(&path)?, &mut digest)?;
                Some(format!("{:x}", digest.finalize()))
            } else {
                return Err(unsafe_target(&path));
            };
            if files.insert(rel, hash).is_some() {
                return Err(unsafe_target(root));
            }
        }
    }
    Ok(files)
}

/// The exclusive directory is a lock only. Never recursively delete a lock or
/// a previous export on the strength of a predictable temporary filename.
struct Lock(PathBuf);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

pub(crate) fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(crate) fn publish(
    stage: &Path,
    dest: &Path,
    manifest: &OutputManifest,
    product: Option<&str>,
    cancelled: impl Fn() -> bool,
) -> Result<(), OutputError> {
    let parent = parent(dest);
    let leaf = dest.file_name().ok_or_else(|| unsafe_target(dest))?;
    let id = sha256_hex(leaf.to_string_lossy().to_lowercase().as_bytes());
    let lock = parent.join(format!(".forge-publish-{}.lock", &id[..16]));
    fs::create_dir(&lock)?;
    let _lock = Lock(lock);
    reject_link(dest)?;
    let mutable_data = product.is_some() && manifest.shape == ProductShape::WidgetApp;
    let receipt = Receipt {
        project: manifest.project_id.clone(),
        publisher_id: manifest.publisher_id.clone(),
        product: product.map(str::to_owned),
        shape: manifest.shape,
        files: inventory(stage, mutable_data)?,
    };
    let exists = dest.try_exists()?;
    let previous = if exists && fs::read_dir(dest)?.next().transpose()?.is_some() {
        let record = dest.join(RECEIPT);
        reject_link(&record)?;
        let prior: Receipt = fs::read(&record)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or_else(|| unsafe_target(dest))?;
        let required = if product.is_some() {
            "bundle-manifest.json"
        } else {
            "output-manifest.json"
        };
        if prior.publisher_id.is_none()
            || prior.publisher_id != receipt.publisher_id
            || prior.project != receipt.project
            || prior.product != receipt.product
            || prior.shape != receipt.shape
            || !dest.join(required).is_file()
        {
            return Err(unsafe_target(dest));
        }
        Some(prior)
    } else {
        None
    };
    fs::write(stage.join(RECEIPT), serde_json::to_vec_pretty(&receipt)?)?;
    // The final check is the commit boundary. A request arriving after this
    // point must be reported as the actual result of the swap.
    if cancelled() {
        return Err(OutputError::Cancelled);
    }
    if !exists {
        return Ok(fs::rename(stage, dest)?);
    }
    let backup = tempfile::Builder::new()
        .prefix(".forge-publish-backup-")
        .tempdir_in(parent)?;
    let old = backup.path().join("previous");
    fs::rename(dest, &old)?;
    // Inspect the *actual* detached tree. A file added between the preflight
    // and rename must also stop promotion. Copy user state only at this point.
    let promote = || -> Result<(), OutputError> {
        reject_link(&old)?;
        if let Some(prior) = previous {
            if inventory(&old, mutable_data)? != prior.files {
                return Err(unsafe_target(dest));
            }
            if mutable_data && old.join(DATA).is_file() {
                fs::copy(old.join(DATA), stage.join(DATA))?;
            }
        } else if fs::read_dir(&old)?.next().transpose()?.is_some() {
            return Err(unsafe_target(dest));
        }
        fs::rename(stage, dest)?;
        Ok(())
    };
    if let Err(e) = promote() {
        if let Err(restore) = fs::rename(&old, dest) {
            let retained = backup.keep();
            return Err(OutputError::Io(std::io::Error::other(format!(
                "publish failed ({e}), rollback failed ({restore}), previous export retained in {}",
                retained.display()
            ))));
        }
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OutputBackend;

    fn build_fixture(root: &Path, version: &str) -> PathBuf {
        let stage = root.join(version);
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("bundle-manifest.json"), version).unwrap();
        fs::write(stage.join(DATA), "seed").unwrap();
        stage
    }

    fn manifest() -> OutputManifest {
        OutputManifest {
            format: "forge.output-product/1".into(),
            project_id: "widget".into(),
            publisher_id: Some("a".repeat(64)),
            revision_seq: 1,
            backend: OutputBackend::Ac,
            shape: ProductShape::WidgetApp,
            abi: String::new(),
            uses_av_fallback: false,
            sdk_version: String::new(),
            runtime_precondition: String::new(),
            source_hashes: BTreeMap::new(),
            asset_licenses: BTreeMap::new(),
            entry_module: String::new(),
        }
    }

    #[test]
    fn plan043_publish_rejects_unowned_and_protected_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("project");
        fs::create_dir(&project).unwrap();
        assert!(validate_output_path(tmp.path(), &project).is_err());
        assert!(validate_output_path(&project, &project).is_err());
        let out = tmp.path().join("old");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("notes"), "mine").unwrap();
        assert!(validate_output_path(&out, &project).is_err());
        let stage = build_fixture(tmp.path(), "build");
        assert!(matches!(
            publish(&stage, &out, &manifest(), Some("app"), || false),
            Err(OutputError::UnsafeTarget(_))
        ));
        assert_eq!(fs::read(out.join("notes")).unwrap(), b"mine");
    }

    #[test]
    fn plan043_only_the_same_publisher_can_update_a_same_named_product() {
        use forge_project::{export_source_package, verify_source_package, ForgeProject};

        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("published");
        let pack = |parent: &str, stage: &str| {
            let root = tmp.path().join(parent).join("widget");
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("app.at"), "widget App { view { text \"Hi\" } }").unwrap();
            let project = ForgeProject::open(&root).unwrap();
            let pkg = tmp.path().join(stage);
            export_source_package(&project, &BTreeMap::new(), &[], &pkg).unwrap();
            let package = verify_source_package(&pkg).unwrap();
            assert!(!pkg.join(".forge").exists());
            assert!(package.publisher_id.is_some());
            OutputManifest {
                project_id: package.project_id,
                publisher_id: package.publisher_id,
                ..manifest()
            }
        };
        let first = pack("a", "pkg1");
        let unrelated = pack("b", "pkg2");
        let reopened = pack("a", "pkg3");
        assert_eq!(first.project_id, unrelated.project_id);
        assert_ne!(first.publisher_id, unrelated.publisher_id);
        assert_eq!(first.publisher_id, reopened.publisher_id);

        let old = build_fixture(tmp.path(), "old");
        let new = build_fixture(tmp.path(), "new");
        publish(&old, &dest, &first, Some("app"), || false).unwrap();
        fs::write(dest.join(DATA), "private").unwrap();
        assert!(matches!(
            publish(&new, &dest, &unrelated, Some("app"), || false),
            Err(OutputError::UnsafeTarget(_))
        ));
        assert_eq!(fs::read(dest.join("bundle-manifest.json")).unwrap(), b"old");
        publish(&new, &dest, &reopened, Some("app"), || false).unwrap();
        assert_eq!(fs::read(dest.join(DATA)).unwrap(), b"private");
        assert_eq!(fs::read(dest.join("bundle-manifest.json")).unwrap(), b"new");
    }

    #[test]
    fn plan043_legacy_packages_and_receipts_cannot_claim_existing_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        let mut legacy = manifest();
        legacy.publisher_id = None;
        let dest = tmp.path().join("published");
        let old = build_fixture(tmp.path(), "old");
        let new = build_fixture(tmp.path(), "new");
        publish(&old, &dest, &legacy, Some("app"), || false).unwrap();
        for candidate in [legacy, manifest()] {
            assert!(matches!(
                publish(&new, &dest, &candidate, Some("app"), || false),
                Err(OutputError::UnsafeTarget(_))
            ));
        }
        assert_eq!(fs::read(dest.join("bundle-manifest.json")).unwrap(), b"old");
    }

    #[test]
    fn plan043_competing_publication_cannot_take_the_destination_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("new");
        let first = build_fixture(tmp.path(), "first");
        let second = build_fixture(tmp.path(), "second");
        publish(&first, &dest, &manifest(), Some("app"), || {
            assert!(
                matches!(publish(&second, &dest, &manifest(), Some("app"), || false),
                Err(OutputError::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists)
            );
            false
        })
        .unwrap();
        assert_eq!(
            fs::read(dest.join("bundle-manifest.json")).unwrap(),
            b"first"
        );
        assert_eq!(
            fs::read(second.join("bundle-manifest.json")).unwrap(),
            b"second"
        );
    }

    #[test]
    fn plan043_publish_checks_ownership_cancellation_and_player_data() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("导出 成品");
        fs::create_dir(&dest).unwrap();
        let first = build_fixture(tmp.path(), "v1");
        publish(&first, &dest, &manifest(), Some("app"), || false).unwrap();
        fs::write(dest.join(DATA), "player").unwrap();
        let second = build_fixture(tmp.path(), "v2");
        assert!(publish(&second, &dest, &manifest(), Some("other"), || false).is_err());
        assert!(matches!(
            publish(&second, &dest, &manifest(), Some("app"), || true),
            Err(OutputError::Cancelled)
        ));
        assert_eq!(fs::read(dest.join("bundle-manifest.json")).unwrap(), b"v1");
        assert_eq!(fs::read(dest.join(DATA)).unwrap(), b"player");
        publish(&second, &dest, &manifest(), Some("app"), || false).unwrap();
        assert_eq!(fs::read(dest.join(DATA)).unwrap(), b"player");
        assert_eq!(fs::read(dest.join("bundle-manifest.json")).unwrap(), b"v2");
        fs::write(dest.join("notes"), "keep this").unwrap();
        let third = build_fixture(tmp.path(), "v3");
        assert!(publish(&third, &dest, &manifest(), Some("app"), || false).is_err());
        assert_eq!(fs::read(dest.join("notes")).unwrap(), b"keep this");
    }
}
