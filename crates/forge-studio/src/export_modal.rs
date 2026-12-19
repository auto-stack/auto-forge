//! Studio one-click standalone `.exe` bundle export modal & pre-export gate evaluator.

use forge_app::ForgeAppSession;
use forge_outputs::gate::validate_pre_export_gate;
use forge_outputs::{
    build_standalone_bundle, scan_unbound_creation_slot, OutputBackend, OutputRequest,
    StandaloneBundleManifest, StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, ForgeProject, SUPPORTED_SDK_VERSION,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_EXPORT_STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Owns exactly the newly created staging directory, including while a worker
/// is running. Never take ownership of a pre-existing path.
#[derive(Debug)]
pub struct StageDirGuard(PathBuf);

impl StageDirGuard {
    fn create() -> Result<Self, String> {
        loop {
            let seq = NEXT_EXPORT_STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "autoforge-export-stage-{}-{seq}",
                std::process::id()
            ));
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("create temp staging dir failed: {e}")),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for StageDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stage_project(project: &ForgeProject, grants: &[String], pkg: &Path) -> Result<(), String> {
    let declared = project.asset_licenses().map_err(|e| e.to_string())?;
    let mut licenses = BTreeMap::new();
    let mut assets = BTreeMap::new();
    for (rel, bytes) in &project.asset_files {
        let path = Path::new(rel);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let notice = matches!(ext.as_str(), "" | "txt" | "md")
            && path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| {
                matches!(
                    s.to_ascii_lowercase().as_str(),
                    "license" | "notice" | "copying"
                )
            });
        let product_asset = rel.starts_with("assets/")
            && (notice
                || matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "glb" | "gltf" | "bin" | "wav" | "ogg" | "json"
                ));
        if rel != "app_data.json" && !product_asset {
            continue;
        }
        let license = declared
            .get(rel)
            .filter(|_| {
                project.revision.assets.get(rel) == Some(&forge_project::model::sha256_hex(bytes))
            })
            .map_or("NOASSERTION", String::as_str);
        licenses.insert(
            rel.clone(),
            (license.to_owned(), "studio-project".to_string()),
        );
        assets.insert(rel.clone(), bytes.clone());
    }
    // The project scanner can see unrelated files and earlier output folders.
    // Only pass the product source and selected assets to the package builder.
    let product = ForgeProject {
        roots: project.roots.clone(),
        load_generation: project.load_generation,
        revision: project.revision.clone(),
        source_index: Default::default(),
        source_files: project
            .source_files
            .iter()
            .filter(|(rel, _)| !rel.starts_with("dist/"))
            .map(|(rel, src)| (rel.clone(), src.clone()))
            .collect(),
        asset_files: assets,
    };
    export_source_package(&product, &licenses, grants, pkg).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Clone, Debug)]
pub struct ExportModalState {
    pub open: bool,
    pub product_name: String,
    pub backend: OutputBackend,
    pub output_dir: String,
    pub player_exe_override: Option<PathBuf>,
    pub ac_text_runtime_lib_override: Option<PathBuf>,
    pub gate_diagnostics: Vec<String>,
    pub last_error: Option<String>,
    pub last_built_exe: Option<PathBuf>,
    pub last_bundle_dir: Option<PathBuf>,
    pub last_verify_status: Option<String>,
    pub last_opened_dir: Option<PathBuf>,
    pub status: String,
    pub in_flight: bool,
    pub job_stage: String,
}

impl Default for ExportModalState {
    fn default() -> Self {
        Self {
            open: false,
            product_name: String::new(),
            backend: OutputBackend::A2r,
            output_dir: String::new(),
            player_exe_override: None,
            ac_text_runtime_lib_override: None,
            gate_diagnostics: Vec::new(),
            last_error: None,
            last_built_exe: None,
            last_bundle_dir: None,
            last_verify_status: None,
            last_opened_dir: None,
            status: String::new(),
            in_flight: false,
            job_stage: String::new(),
        }
    }
}

impl ExportModalState {
    pub fn sync_from_session(&mut self, session: &ForgeAppSession) {
        if self.product_name.trim().is_empty() {
            let clean = session
                .project
                .revision
                .project_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect::<String>();
            self.product_name = if clean.trim_matches('-').is_empty() {
                "AutoForgeApp".to_string()
            } else {
                clean
            };
        }
        if self.output_dir.trim().is_empty() {
            self.output_dir = session
                .project
                .roots
                .root
                .join("dist")
                .join(&self.product_name)
                .to_string_lossy()
                .into_owned();
        }
        self.gate_diagnostics = evaluate_live_gate_diagnostics(session);
    }

    /// Run pre-export gate checks and stage the verified source package cleanly before background build.
    pub fn prepare_bundle_request(
        &mut self,
        session: &ForgeAppSession,
    ) -> Result<(StandaloneBundleRequest, StageDirGuard), String> {
        self.last_verify_status = None;
        self.last_built_exe = None;
        self.last_bundle_dir = None;
        self.gate_diagnostics = evaluate_live_gate_diagnostics(session);
        if !self.gate_diagnostics.is_empty() {
            let reason = self.gate_diagnostics.join("; ");
            self.last_error = Some(reason.clone());
            self.status = format!("Blocked by pre-export gate: {reason}");
            return Err(reason);
        }

        let name = self.product_name.trim().to_string();
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.contains("..")
            || name.contains(':')
        {
            let msg = format!("invalid product executable name `{}`", self.product_name);
            self.last_error = Some(msg.clone());
            self.status = format!("Export failed: {msg}");
            return Err(msg);
        }

        let raw_dir = self.output_dir.trim().to_string();
        if raw_dir.is_empty() {
            let msg = "output directory must not be empty".to_string();
            self.last_error = Some(msg.clone());
            self.status = format!("Export failed: {msg}");
            return Err(msg);
        }

        let bundle_root = PathBuf::from(&raw_dir);
        forge_outputs::validate_output_path(&bundle_root, &session.project.roots.root)
            .map_err(|e| e.to_string())?;

        if self.backend == OutputBackend::Av {
            let msg = "standalone bundle requires AC or A2R backend".to_string();
            self.last_error = Some(msg.clone());
            self.status = format!("Export failed: {msg}");
            return Err(msg);
        }

        let player_exe = self
            .player_exe_override
            .clone()
            .filter(|p| p.is_file())
            .or_else(discover_forge_player_exe)
            .ok_or_else(|| {
                let msg = "standalone player binary `forge-player.exe` not found".to_string();
                self.last_error = Some(msg.clone());
                self.status = format!("Export failed: {msg}");
                msg
            })?;

        let ac_text_lib = self
            .ac_text_runtime_lib_override
            .clone()
            .filter(|p| p.is_file())
            .or_else(discover_text_runtime_lib);

        let stage_tmp = StageDirGuard::create().map_err(|msg| {
            self.last_error = Some(msg.clone());
            self.status = format!("Export failed: {msg}");
            msg
        })?;
        let pkg_dir = stage_tmp.path().join("pkg");

        let grants = vec![
            "graphics".to_string(),
            "input".to_string(),
            "age.packages.v1".to_string(),
            "ac.runtime.text.v1".to_string(),
        ];

        stage_project(&session.project, &grants, &pkg_dir).map_err(|msg| {
            self.last_error = Some(msg.clone());
            self.status = format!("Source package export failed: {msg}");
            msg
        })?;

        let manifest = verify_source_package(&pkg_dir).map_err(|e| {
            let msg = e.to_string();
            self.last_error = Some(msg.clone());
            self.status = format!("Package verification failed: {msg}");
            msg
        })?;

        let mut sources = BTreeMap::new();
        for rel in manifest.files.keys() {
            let content =
                std::fs::read_to_string(pkg_dir.join(rel)).unwrap_or_else(|_| String::new());
            sources.insert(rel.clone(), content);
        }

        if let Err(gate_err) = validate_pre_export_gate(
            &pkg_dir,
            &manifest,
            &sources,
            SUPPORTED_SDK_VERSION,
            &grants,
        ) {
            let msg = gate_err.to_string();
            self.last_error = Some(msg.clone());
            self.status = format!("Blocked by pre-export gate: {msg}");
            return Err(msg);
        }

        let req = StandaloneBundleRequest {
            output_req: OutputRequest {
                source_package_dir: pkg_dir,
                output_root: bundle_root.clone(),
                backend: self.backend,
                sdk_identity: SUPPORTED_SDK_VERSION.to_string(),
                grants,
                ac_text_runtime_lib: ac_text_lib,
                rustc_path: None,
                simulate_publish_fault: false,
            },
            product_name: name.clone(),
            player_exe_path: player_exe,
            bundle_root,
        };
        Ok((req, stage_tmp))
    }

    pub fn apply_bundle_result(
        &mut self,
        bundle_root: PathBuf,
        result: Result<StandaloneBundleManifest, String>,
    ) -> Result<PathBuf, String> {
        self.in_flight = false;
        self.job_stage.clear();
        match result {
            Ok(bundle_manifest) => {
                let exe_path = bundle_root.join(&bundle_manifest.exe_file);
                self.last_error = None;
                self.last_bundle_dir = Some(bundle_root);
                self.last_built_exe = Some(exe_path.clone());
                self.last_verify_status = Some(format!(
                    "Self-check PASS: {} bundle file checks passed",
                    match bundle_manifest.backend {
                        OutputBackend::Ac => "AC",
                        OutputBackend::A2r => "A2R",
                        OutputBackend::Av => "AV",
                    }
                ));
                self.status = format!("Built executable: {}", exe_path.display());
                Ok(exe_path)
            }
            Err(msg) => {
                self.last_error = Some(msg.clone());
                self.status = format!("Bundle build failed: {msg}");
                Err(msg)
            }
        }
    }

    pub fn build_bundle(&mut self, session: &ForgeAppSession) -> Result<PathBuf, String> {
        let (req, _stage_dir) = self.prepare_bundle_request(session)?;
        let bundle_root = req.bundle_root.clone();
        let res = build_standalone_bundle(&req).map_err(|e| e.to_string());
        self.apply_bundle_result(bundle_root, res)
    }
}

pub fn evaluate_live_gate_diagnostics(session: &ForgeAppSession) -> Vec<String> {
    let mut diags = Vec::new();
    for (rel_path, content) in &session.project.source_files {
        if let Some(d) = scan_unbound_creation_slot(rel_path, content) {
            diags.push(format!(
                "Unbound slot `{}` in `{}`: {}",
                d.action, d.rel_path, d.detail
            ));
        }
        if content.contains("AUTOFORGE_API_KEY") || content.contains("sk-top-secret") {
            diags.push(format!("Credential marker detected in `{rel_path}`"));
        }
    }
    diags
}

fn discover_forge_player_exe() -> Option<PathBuf> {
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let direct = dir.join("forge-player.exe");
            if direct.is_file() {
                return Some(direct);
            }
            if let Some(grand) = dir.parent() {
                let up = grand.join("forge-player.exe");
                if up.is_file() {
                    return Some(up);
                }
            }
        }
    }
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from) {
        let candidate = target_dir.join("debug").join("forge-player.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fallback = manifest_dir
        .join("../..")
        .join("target")
        .join("debug")
        .join("forge-player.exe");
    fallback.is_file().then_some(fallback)
}

fn discover_text_runtime_lib() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
    ] {
        let p = manifest_dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn plan043_export_preserves_declared_license_and_excludes_unrelated_files() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("assets")).unwrap();
        fs::write(
            root.path().join("app.at"),
            "widget App { view { text \"Hello\" } }",
        )
        .unwrap();
        fs::write(root.path().join("assets/a.png"), b"image").unwrap();
        fs::write(root.path().join("assets/other.png"), b"old").unwrap();
        fs::write(root.path().join("assets/private.txt"), b"private").unwrap();
        fs::write(root.path().join("assets/LICENSE.txt"), b"notice").unwrap();
        fs::write(root.path().join("notes.json"), b"notes").unwrap();
        let licenses = BTreeMap::from([("assets/a.png".into(), "MIT".into())]);
        ForgeProject::open_with_asset_licenses(root.path(), &licenses).unwrap();
        let reopened = ForgeProject::open(root.path()).unwrap();
        let tmp = StageDirGuard::create().unwrap();
        let pkg = tmp.path().join("pkg");
        stage_project(&reopened, &[], &pkg).unwrap();
        let manifest = verify_source_package(&pkg).unwrap();
        assert_eq!(manifest.assets["assets/a.png"].license, "MIT");
        assert_eq!(manifest.assets["assets/other.png"].license, "NOASSERTION");
        assert!(pkg.join("assets/LICENSE.txt").is_file());
        assert!(!pkg.join("notes.json").exists());
        assert!(!pkg.join("assets/private.txt").exists());
    }
}
