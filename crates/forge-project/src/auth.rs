use crate::model::ProjectError;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Clone, Debug)]
pub struct ProjectRoots {
    pub root: PathBuf,
    pub source_root: PathBuf,
    pub asset_root: PathBuf,
}

impl ProjectRoots {
    pub fn new(root: &Path) -> Result<Self, ProjectError> {
        if !root.exists() || !root.is_dir() {
            return Err(ProjectError::InvalidRoot(root.display().to_string()));
        }
        if is_reparse_or_symlink(root)? {
            return Err(ProjectError::SymlinkEscape(root.display().to_string()));
        }
        let canon = fs::canonicalize(root)?;
        Ok(Self {
            root: canon.clone(),
            source_root: canon.clone(),
            asset_root: canon,
        })
    }
}

pub fn normalize_rel_path(rel: &str) -> Result<String, ProjectError> {
    if rel.is_empty() {
        return Err(ProjectError::PathUnauthorized {
            path: rel.to_string(),
            reason: "empty relative path".into(),
        });
    }
    if rel.bytes().any(|b| b == 0 || (b < 0x20 && b != b'\t')) {
        return Err(ProjectError::PathUnauthorized {
            path: rel.to_string(),
            reason: "control character in path".into(),
        });
    }
    let slash_norm = rel.replace('\\', "/");
    if slash_norm.starts_with('/') || slash_norm.starts_with("//") {
        return Err(ProjectError::PathUnauthorized {
            path: rel.to_string(),
            reason: "absolute or UNC path is forbidden".into(),
        });
    }
    // Reject Windows drive prefixes like C:foo or C:/foo.
    let bytes = slash_norm.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(ProjectError::PathUnauthorized {
            path: rel.to_string(),
            reason: "drive-prefixed path is forbidden".into(),
        });
    }

    let mut parts = Vec::new();
    for seg in slash_norm.split('/') {
        match seg {
            "" | "." => {
                return Err(ProjectError::PathUnauthorized {
                    path: rel.to_string(),
                    reason: "empty or `.` path segment is forbidden".into(),
                });
            }
            ".." => {
                return Err(ProjectError::PathUnauthorized {
                    path: rel.to_string(),
                    reason: "parent traversal `..` is forbidden".into(),
                });
            }
            ".forge" if parts.is_empty() => {
                return Err(ProjectError::PathUnauthorized {
                    path: rel.to_string(),
                    reason: "managed `.forge` directory cannot be edited directly".into(),
                });
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(ProjectError::PathUnauthorized {
            path: rel.to_string(),
            reason: "empty path segments".into(),
        });
    }
    Ok(parts.join("/"))
}

pub fn check_path_within_root(root: &Path, rel: &str) -> Result<PathBuf, ProjectError> {
    let normalized = normalize_rel_path(rel)?;
    if !root.exists() || !root.is_dir() {
        return Err(ProjectError::InvalidRoot(root.display().to_string()));
    }
    if is_reparse_or_symlink(root)? {
        return Err(ProjectError::SymlinkEscape(root.display().to_string()));
    }
    let canon_root = fs::canonicalize(root)?;

    let mut current = canon_root.clone();
    for comp in Path::new(&normalized).components() {
        let Component::Normal(seg) = comp else {
            return Err(ProjectError::PathUnauthorized {
                path: rel.to_string(),
                reason: "non-normal path component".into(),
            });
        };
        current.push(seg);
        if current.exists() || is_reparse_or_symlink_nonfollowing(&current)? {
            if is_reparse_or_symlink(&current)? {
                return Err(ProjectError::SymlinkEscape(current.display().to_string()));
            }
            let canon_cur = fs::canonicalize(&current)?;
            if !canon_cur.starts_with(&canon_root) {
                return Err(ProjectError::PathUnauthorized {
                    path: rel.to_string(),
                    reason: "resolved path escaped authorized root".into(),
                });
            }
        }
    }
    Ok(current)
}

pub fn is_reparse_or_symlink(path: &Path) -> Result<bool, ProjectError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Ok(true);
            }
            #[cfg(windows)]
            {
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(ProjectError::Io(e)),
    }
}

fn is_reparse_or_symlink_nonfollowing(path: &Path) -> Result<bool, ProjectError> {
    is_reparse_or_symlink(path)
}
