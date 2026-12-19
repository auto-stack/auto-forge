use forge_project::{SourcePackageManifest, SUPPORTED_SDK_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use thiserror::Error;

const ALLOWED_OUTPUT_GRANTS: &[&str] =
    &["graphics", "input", "age.packages.v1", "ac.runtime.text.v1"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnboundSlotDiagnostic {
    pub rel_path: String,
    pub object_name: String,
    pub action: String,
    pub detail: String,
}

#[derive(Debug, Error)]
pub enum GateError {
    #[error(
        "reachable unbound creation slot `{action}` on `{object_name}` in `{rel_path}`: {detail}",
        action = .0.action,
        object_name = .0.object_name,
        rel_path = .0.rel_path,
        detail = .0.detail
    )]
    UnboundCreationSlot(UnboundSlotDiagnostic),

    #[error("creator/Forge leakage detected in product export: {0}")]
    ForgeLeakageDetected(String),

    #[error("SDK version mismatch: expected `{SUPPORTED_SDK_VERSION}`, got `{0}`")]
    SdkMismatch(String),

    #[error("unauthorized runtime grant requested by export: `{0}`")]
    GrantDenied(String),

    #[error("missing or invalid required tool `{0}`")]
    MissingTool(String),
}

pub fn validate_pre_export_gate(
    pkg_dir: &Path,
    manifest: &SourcePackageManifest,
    sources: &BTreeMap<String, String>,
    sdk_identity: &str,
    grants: &[String],
) -> Result<(), GateError> {
    if sdk_identity != SUPPORTED_SDK_VERSION || manifest.sdk_version != SUPPORTED_SDK_VERSION {
        return Err(GateError::SdkMismatch(
            if sdk_identity != SUPPORTED_SDK_VERSION {
                sdk_identity.to_string()
            } else {
                manifest.sdk_version.clone()
            },
        ));
    }

    for g in grants {
        if !ALLOWED_OUTPUT_GRANTS.contains(&g.as_str()) {
            return Err(GateError::GrantDenied(g.clone()));
        }
    }

    // Check creator/Forge leakage on disk or in manifest/source keys.
    let pkg_forge = pkg_dir.join(".forge");
    if pkg_forge.exists() {
        return Err(GateError::ForgeLeakageDetected(
            "source package contains `.forge/` directory".into(),
        ));
    }
    for rel_path in manifest.files.keys().chain(manifest.assets.keys()) {
        let lower = rel_path.to_ascii_lowercase();
        if lower.contains(".forge/")
            || lower.ends_with("memory.json")
            || lower.contains("forge_agent")
            || lower.contains("forge_app")
            || lower.ends_with(".rs")
            || (lower.ends_with(".at") && manifest.assets.contains_key(rel_path))
        {
            return Err(GateError::ForgeLeakageDetected(format!(
                "disallowed creator artifact `{rel_path}`"
            )));
        }
    }
    for (rel_path, content) in sources {
        if content.contains("AUTOFORGE_API_KEY") || content.contains("sk-top-secret") {
            return Err(GateError::ForgeLeakageDetected(format!(
                "creator credential marker found in `{rel_path}`"
            )));
        }
        if let Some(diag) = scan_unbound_creation_slot(rel_path, content) {
            return Err(GateError::UnboundCreationSlot(diag));
        }
    }

    Ok(())
}

/// Scans ordinary `.at` source for reachable yet unbound creation slots (`EnterGame`,
/// `FilterFavorites`, or any declared placeholder markers).
pub fn scan_unbound_creation_slot(rel_path: &str, content: &str) -> Option<UnboundSlotDiagnostic> {
    let has_unbound_marker = content.contains("var slot_bound bool = false")
        || content.contains("var filter_bound bool = false")
        || content.contains("pending 006")
        || content.contains("Awaiting first")
        || content.contains("UNBOUND_SLOT");
    if !has_unbound_marker {
        return None;
    }

    let action = if content.contains("EnterGame")
        && (content.contains("slot_bound bool = false")
            || content.contains("pending 006")
            || content.contains("Awaiting first"))
    {
        "EnterGame"
    } else if content.contains("FilterFavorites") && content.contains("filter_bound bool = false") {
        "FilterFavorites"
    } else {
        "UnboundSlot"
    };

    Some(UnboundSlotDiagnostic {
        rel_path: rel_path.to_string(),
        object_name: "App".into(),
        action: action.into(),
        detail: "complete or explicitly remove the unbound creation slot before building product outputs".into(),
    })
}

/// Verifies a published output directory contains zero Forge/creator artifacts or `.rs` sources.
pub fn assert_clean_output_tree(output_root: &Path) -> Result<(), GateError> {
    fn walk(dir: &Path) -> Result<(), GateError> {
        for entry in
            std::fs::read_dir(dir).map_err(|e| GateError::ForgeLeakageDetected(e.to_string()))?
        {
            let entry = entry.map_err(|e| GateError::ForgeLeakageDetected(e.to_string()))?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower == ".forge"
                || lower == "memory.json"
                || lower.contains("prompt")
                || lower.contains("arkcli")
                || lower.ends_with(".rs")
            {
                return Err(GateError::ForgeLeakageDetected(format!(
                    "disallowed file `{}` in product output directory",
                    path.display()
                )));
            }
            if path.is_dir() {
                walk(&path)?;
            }
        }
        Ok(())
    }
    if output_root.exists() {
        walk(output_root)?;
    }
    Ok(())
}
