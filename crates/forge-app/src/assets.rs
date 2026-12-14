use crate::session::ForgeAppError;
use forge_project::{
    check_path_within_root, normalize_rel_path, AssetEdit, Changeset, ForgeProject,
    ProjectRevision, PublishFault, UndoOutcome,
};
use forge_runtime::live::{AssetCompletionOutcome, AssetGenerationManager};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetKind {
    Png,
    MeshJson,
    Glb,
    Ogg,
    Wav,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetImportRequest {
    pub rel_path: String,
    pub object_key: Option<String>,
    pub kind: AssetKind,
    pub bytes: Vec<u8>,
    pub license: String,
    pub commit_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedAssetReceipt {
    pub rel_path: String,
    pub kind: AssetKind,
    pub sha256: String,
    pub byte_len: usize,
    pub revision: ProjectRevision,
    pub live_outcome: Option<AssetCompletionOutcome>,
}

pub struct AssetWorkbench;

impl AssetWorkbench {
    /// Validate asset format header & structural invariants before writing into the project.
    pub fn validate_asset_bytes(kind: AssetKind, bytes: &[u8]) -> Result<(), ForgeAppError> {
        match kind {
            AssetKind::Png => {
                const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
                if bytes.len() < 24 || !bytes.starts_with(PNG_SIG) {
                    return Err(ForgeAppError::AssetWorkbench(
                        "invalid PNG asset payload (missing PNG signature or truncated header)"
                            .into(),
                    ));
                }
            }
            AssetKind::MeshJson => {
                let text = std::str::from_utf8(bytes).map_err(|e| {
                    ForgeAppError::AssetWorkbench(format!("mesh JSON must be UTF-8: {e}"))
                })?;
                let parsed: serde_json::Value = serde_json::from_str(text).map_err(|e| {
                    ForgeAppError::AssetWorkbench(format!("invalid mesh JSON payload: {e}"))
                })?;
                let obj = parsed.as_object().ok_or_else(|| {
                    ForgeAppError::AssetWorkbench("mesh JSON root must be a JSON object".into())
                })?;
                let has_vertices = obj.get("vertices").is_some_and(|v| v.is_array());
                let has_meshes = obj.get("meshes").is_some_and(|v| v.is_array());
                if !has_vertices && !has_meshes {
                    return Err(ForgeAppError::AssetWorkbench(
                        "mesh JSON must contain a `vertices` or `meshes` array".into(),
                    ));
                }
            }
            AssetKind::Glb => {
                forge_runtime::gltf_asset::validate_glb_or_gltf_bytes(bytes)
                    .map_err(ForgeAppError::AssetWorkbench)?;
            }
            AssetKind::Ogg => {
                if bytes.len() < 16 || !bytes.starts_with(b"OggS") {
                    return Err(ForgeAppError::AssetWorkbench(
                        "invalid OGG audio payload (missing `OggS` page capture pattern)".into(),
                    ));
                }
            }
            AssetKind::Wav => {
                if bytes.len() < 44 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WAVE" {
                    return Err(ForgeAppError::AssetWorkbench(
                        "invalid WAV audio payload (missing `RIFF`/`WAVE` header)".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Import an authorized asset under `assets/...` via atomic transactional `Changeset`
    /// and optionally hot-swap the active texture generation in `AssetGenerationManager`.
    pub fn import_asset(
        project: &mut ForgeProject,
        live_assets: Option<&mut AssetGenerationManager>,
        req: &AssetImportRequest,
        fault: Option<PublishFault>,
    ) -> Result<ImportedAssetReceipt, ForgeAppError> {
        let _checked_abs = check_path_within_root(&project.roots.root, &req.rel_path)?;
        let norm_rel = normalize_rel_path(&req.rel_path)?;
        if !norm_rel.starts_with("assets/") {
            return Err(ForgeAppError::AssetWorkbench(format!(
                "authorized assets must live under `assets/`, got `{}`",
                req.rel_path
            )));
        }
        if req.license.trim().is_empty() {
            return Err(ForgeAppError::AssetWorkbench(
                "asset import requires a non-empty license/provenance string".into(),
            ));
        }

        Self::validate_asset_bytes(req.kind, &req.bytes)?;

        let mut h = Sha256::new();
        h.update(&req.bytes);
        let sha256 = format!("{:x}", h.finalize());

        let cs = Changeset {
            base_revision: project.revision.clone(),
            edits: Vec::new(),
            assets: vec![AssetEdit {
                rel_path: norm_rel.clone(),
                new_bytes: req.bytes.clone(),
                license: req.license.clone(),
            }],
            description: format!("Import {:?} asset `{}`", req.kind, norm_rel),
            commit_token: req.commit_token.clone(),
        };

        let revision = project.apply_changeset(&cs, fault)?;

        let live_outcome = if let (Some(mgr), AssetKind::Png) = (live_assets, req.kind) {
            let obj_key = req.object_key.as_deref().unwrap_or(norm_rel.as_str());
            let gen = mgr.request_replacement(obj_key);
            Some(mgr.complete_replacement(&revision.project_id, obj_key, gen, req.bytes.clone()))
        } else {
            None
        };

        Ok(ImportedAssetReceipt {
            rel_path: norm_rel,
            kind: req.kind,
            sha256,
            byte_len: req.bytes.len(),
            revision,
            live_outcome,
        })
    }

    /// Undo the latest project revision and, if an `AssetGenerationManager` + `rel_path`
    /// PNG generation is tracked, swap the live texture back to the restored bytes.
    pub fn undo_last_asset(
        project: &mut ForgeProject,
        live_assets: Option<&mut AssetGenerationManager>,
        object_key: Option<&str>,
        rel_path: Option<&str>,
    ) -> Result<UndoOutcome, ForgeAppError> {
        let outcome = project.undo()?;
        if let (Some(mgr), Some(rel)) = (live_assets, rel_path) {
            if let Some(prev_bytes) = project.asset_files.get(rel) {
                let obj_key = object_key.unwrap_or(rel);
                let gen = mgr.request_replacement(obj_key);
                let _ = mgr.complete_replacement(
                    &project.revision.project_id,
                    obj_key,
                    gen,
                    prev_bytes.clone(),
                );
            }
        }
        Ok(outcome)
    }
}
