//! PLAN-012: Standalone distributable Windows `.exe` bundler (`forge.standalone-bundle/1`).

use crate::a2r::build_a2r_output;
use crate::ac::build_ac_output;
use crate::gate::{assert_clean_output_tree, GateError};
use crate::request::{
    load_verified_package_sources, OutputBackend, OutputError, OutputManifest, OutputRequest,
    ProductShape,
};
use forge_runtime::{
    extract_project_theme_directive, LanguagePort, VerifiedKind, VerifiedWidgetElement,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const STANDALONE_BUNDLE_FORMAT: &str = "forge.standalone-bundle/1";

static NEXT_BUNDLE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct StandaloneBundleRequest {
    pub output_req: OutputRequest,
    pub product_name: String,
    pub player_exe_path: PathBuf,
    pub bundle_root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BundleWidgetNode {
    pub tag: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub onclick_msg: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub bind_field: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub text_index: Option<usize>,
    #[serde(default)]
    pub src: Option<String>,
    #[serde(default)]
    pub cond: Option<String>,
    #[serde(default)]
    pub for_var: Option<String>,
    #[serde(default)]
    pub for_source: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub min_val: Option<f32>,
    #[serde(default)]
    pub max_val: Option<f32>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub else_children: Vec<BundleWidgetNode>,
    #[serde(default)]
    pub children: Vec<BundleWidgetNode>,
}

impl BundleWidgetNode {
    fn from_verified(el: &VerifiedWidgetElement) -> Self {
        Self {
            tag: el.tag.clone(),
            label: el.label.clone(),
            onclick_msg: el.onclick_msg.clone(),
            placeholder: el.placeholder.clone(),
            bind_field: el.bind_field.clone(),
            style: el.style.clone(),
            text_index: el.text_index,
            src: el.src.clone(),
            cond: el.cond.clone(),
            for_var: el.for_var.clone(),
            for_source: el.for_source.clone(),
            options: el.options.clone(),
            min_val: el.min_val,
            max_val: el.max_val,
            page_id: el.page_id.clone(),
            else_children: el.else_children.iter().map(Self::from_verified).collect(),
            children: el.children.iter().map(Self::from_verified).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleTileMap2d {
    pub tileset_path: String,
    pub map_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleSpriteAnim2d {
    pub anim_path: String,
    pub spritesheet_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleCharacter2d {
    pub char_path: String,
    pub registry_path: String,
    pub layers_atlas_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleRig2d {
    pub rig_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleFxConfig2d {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputmap_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_map_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleGameplay2d {
    pub gameplay_path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BundleCollider3d {
    pub name: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub is_solid: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BundleGameplay3d {
    pub gameplay_path: String,
    #[serde(default)]
    pub colliders: Vec<BundleCollider3d>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BundleUiPresentation {
    pub theme_family: String,
    pub theme_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_path: Option<String>,
    #[serde(default)]
    pub view_tree: Vec<BundleWidgetNode>,
}

fn extract_window_title_from_sources(sources: &BTreeMap<String, String>) -> Option<String> {
    for src in sources.values() {
        for line in src.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("var title ") || trimmed.starts_with("var window_title ") {
                if let Some((_, rhs)) = trimmed.split_once('=') {
                    let clean = rhs.trim().trim_matches('"').trim_matches('\'').trim();
                    if !clean.is_empty() && clean != "Untitled App" {
                        return Some(clean.to_string());
                    }
                }
            }
        }
    }
    None
}

fn extract_bundle_ui_presentation(req: &OutputRequest) -> Option<BundleUiPresentation> {
    let (_pkg, sources, shape) = load_verified_package_sources(req).ok()?;
    if shape != ProductShape::WidgetApp {
        return None;
    }
    let (fam_opt, mode_opt) = extract_project_theme_directive(&sources);
    let window_title = extract_window_title_from_sources(&sources);
    let icon_path = req
        .source_package_dir
        .join("assets/logo.png")
        .is_file()
        .then(|| "assets/logo.png".to_string());
    let verified = LanguagePort::verify_project(&sources).ok()?;
    let view_tree = match verified.kind {
        VerifiedKind::UiWidget { view_tree, .. } => view_tree
            .iter()
            .map(BundleWidgetNode::from_verified)
            .collect(),
        _ => Vec::new(),
    };
    Some(BundleUiPresentation {
        theme_family: fam_opt.unwrap_or_else(|| "scaffold".to_string()),
        theme_mode: mode_opt.unwrap_or_else(|| "light".to_string()),
        window_title,
        icon_path,
        view_tree,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StandaloneBundleManifest {
    pub format: String,
    pub product_name: String,
    pub exe_file: String,
    pub backend: OutputBackend,
    pub shape: ProductShape,
    pub uses_av_fallback: bool,
    pub asset_licenses: BTreeMap<String, String>,
    pub output_manifest: OutputManifest,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_presentation: Option<BundleUiPresentation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilemap_2d: Option<BundleTileMap2d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite_anim_2d: Option<BundleSpriteAnim2d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_2d: Option<BundleCharacter2d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rig_2d: Option<BundleRig2d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_config: Option<BundleFxConfig2d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gameplay_2d: Option<BundleGameplay2d>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gameplay_3d: Option<BundleGameplay3d>,
}

fn sync_bundle_asset_ext(
    src_root: &Path,
    dst_root: &Path,
    sub: &str,
    ext: &str,
    preferred: &str,
) -> Result<Option<String>, OutputError> {
    let mut found: Vec<String> = Vec::new();
    let src_dir = src_root.join("assets").join(sub);
    let dst_dir = dst_root.join("assets").join(sub);
    if src_dir.is_dir() {
        fs::create_dir_all(&dst_dir)?;
        for entry in fs::read_dir(&src_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some(ext) {
                let fname = entry.file_name().to_string_lossy().to_string();
                let dst = dst_dir.join(&fname);
                if !dst.exists() {
                    fs::copy(&path, &dst)?;
                }
            }
        }
    }
    if dst_dir.is_dir() {
        for entry in fs::read_dir(&dst_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some(ext) {
                let fname = entry.file_name().to_string_lossy().to_string();
                found.push(format!("assets/{sub}/{fname}"));
            }
        }
    }
    found.sort();
    if found.iter().any(|p| p == preferred) {
        Ok(Some(preferred.to_string()))
    } else {
        Ok(found.into_iter().next())
    }
}

fn copy_and_detect_tilemap_2d(
    source_pkg_dir: &Path,
    stage_dir: &Path,
) -> Result<Option<BundleTileMap2d>, OutputError> {
    let tileset_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "tilesets",
        "json",
        "assets/tilesets/default.tileset.json",
    )?;
    let map_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "maps",
        "json",
        "assets/maps/default.tilemap.json",
    )?;
    Ok(map_path.map(|map_path| BundleTileMap2d {
        tileset_path: tileset_path
            .unwrap_or_else(|| "assets/tilesets/default.tileset.json".to_string()),
        map_path,
    }))
}

fn copy_and_detect_sprite_anim_2d(
    source_pkg_dir: &Path,
    stage_dir: &Path,
) -> Result<Option<BundleSpriteAnim2d>, OutputError> {
    let _sprites = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "sprites",
        "png",
        "assets/sprites/generated_action.png",
    )?;
    let anim_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "anims",
        "json",
        "assets/anims/default.anim.json",
    )?;
    Ok(anim_path.map(|anim_path| {
        let sheet_from_json = fs::read_to_string(stage_dir.join(&anim_path))
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| {
                v.get("spritesheet_path")
                    .and_then(|x| x.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "assets/atlas.png".to_string());
        BundleSpriteAnim2d {
            anim_path,
            spritesheet_path: sheet_from_json,
        }
    }))
}

fn copy_and_detect_character_2d(
    source_pkg_dir: &Path,
    stage_dir: &Path,
) -> Result<Option<BundleCharacter2d>, OutputError> {
    let char_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "characters",
        "json",
        "assets/characters/hero.char.json",
    )?;
    let registry_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "items",
        "json",
        "assets/items/registry.json",
    )?;
    let _sprites = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "sprites",
        "png",
        "assets/sprites/paperdoll_layers.png",
    )?;
    let Some(char_path) = char_path else {
        return Ok(None);
    };
    let layers_atlas_path = if stage_dir
        .join("assets/sprites/paperdoll_layers.png")
        .is_file()
    {
        "assets/sprites/paperdoll_layers.png".to_string()
    } else {
        "assets/atlas.png".to_string()
    };
    Ok(Some(BundleCharacter2d {
        char_path,
        registry_path: registry_path.unwrap_or_else(|| "assets/items/registry.json".to_string()),
        layers_atlas_path,
    }))
}

fn copy_and_detect_rig_2d(
    source_pkg_dir: &Path,
    stage_dir: &Path,
) -> Result<Option<BundleRig2d>, OutputError> {
    let rig_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "rigs",
        "json",
        "assets/rigs/default.rig.json",
    )?;
    Ok(rig_path.map(|rig_path| BundleRig2d { rig_path }))
}

fn copy_and_detect_fx_config(
    source_pkg_dir: &Path,
    stage_dir: &Path,
) -> Result<Option<BundleFxConfig2d>, OutputError> {
    let fx_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "fx",
        "json",
        "assets/fx/default.fx2d.json",
    )?;
    let inputmap_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "input",
        "json",
        "assets/input/default.inputmap.json",
    )?;
    let audio_map_path = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "audio",
        "json",
        "assets/audio/sfx_events.json",
    )?;
    let _wavs = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "audio",
        "wav",
        "assets/audio/jump.wav",
    )?;
    if fx_path.is_none() && inputmap_path.is_none() && audio_map_path.is_none() {
        return Ok(None);
    }
    Ok(Some(BundleFxConfig2d {
        fx_path,
        inputmap_path,
        audio_map_path,
    }))
}

fn copy_and_detect_gameplay_2d(
    source_pkg_dir: &Path,
    stage_dir: &Path,
) -> Result<Option<BundleGameplay2d>, OutputError> {
    let Some(gameplay_path) = sync_bundle_asset_ext(
        source_pkg_dir,
        stage_dir,
        "gameplay",
        "json",
        "assets/gameplay/default.gameplay2d.json",
    )?
    else {
        return Ok(None);
    };
    Ok(Some(BundleGameplay2d { gameplay_path }))
}

fn copy_and_detect_gameplay_3d(
    req: &OutputRequest,
    stage_dir: &Path,
) -> Result<Option<BundleGameplay3d>, OutputError> {
    let _wavs = sync_bundle_asset_ext(
        &req.source_package_dir,
        stage_dir,
        "audio",
        "wav",
        "assets/audio/pickup.wav",
    )?;
    let _audio_json = sync_bundle_asset_ext(
        &req.source_package_dir,
        stage_dir,
        "audio",
        "json",
        "assets/audio/sfx_events.json",
    )?;
    let Some(gameplay_path) = sync_bundle_asset_ext(
        &req.source_package_dir,
        stage_dir,
        "gameplay",
        "json",
        "assets/gameplay/default.gameplay3d.json",
    )?
    else {
        return Ok(None);
    };
    let parsed_doc = fs::read_to_string(stage_dir.join(&gameplay_path))
        .ok()
        .and_then(|s| serde_json::from_str::<forge_runtime::ForgeGameplay3dDoc>(&s).ok())
        .filter(|doc| doc.schema == forge_runtime::GAMEPLAY3D_SCHEMA);
    if parsed_doc.is_none() {
        return Ok(None);
    }
    let colliders =
        if let Ok((_, sources, ProductShape::Scene3d)) = load_verified_package_sources(req) {
            if let Ok(verified) = LanguagePort::verify_project(&sources) {
                match verified.kind {
                    VerifiedKind::View3d { observed, .. } => {
                        forge_runtime::physics3d::extract_colliders_from_scene(&observed)
                            .into_iter()
                            .map(|c| BundleCollider3d {
                                name: c.name,
                                min: c.min,
                                max: c.max,
                                is_solid: c.is_solid,
                            })
                            .collect()
                    }
                    _ => Vec::new(),
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
    Ok(Some(BundleGameplay3d {
        gameplay_path,
        colliders,
    }))
}

fn validate_product_name(name: &str) -> Result<(), OutputError> {
    if name.trim().is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
    {
        return Err(OutputError::BuildFailed {
            backend: "bundle".into(),
            reason: format!("invalid product executable name `{name}`"),
        });
    }
    Ok(())
}

/// Scans every file inside the standalone bundle directory for `.rs`, `.forge`,
/// `memory.json`, API credential markers, and (for widget apps) stray `.at` sources.
fn assert_clean_bundle_tree(bundle_dir: &Path, shape: ProductShape) -> Result<(), GateError> {
    assert_clean_output_tree(bundle_dir)?;

    fn walk_bundle(dir: &Path, check_at: bool) -> Result<(), GateError> {
        for entry in
            fs::read_dir(dir).map_err(|e| GateError::ForgeLeakageDetected(e.to_string()))?
        {
            let entry = entry.map_err(|e| GateError::ForgeLeakageDetected(e.to_string()))?;
            let path = entry.path();
            if path.is_dir() {
                walk_bundle(&path, check_at)?;
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if check_at && lower.ends_with(".at") {
                return Err(GateError::ForgeLeakageDetected(format!(
                    "widget `.at` source `{}` leaked into standalone bundle",
                    path.display()
                )));
            }
            if matches!(
                path.extension().and_then(|s| s.to_str()).unwrap_or(""),
                "json" | "txt" | "md" | "at" | "toml"
            ) {
                if let Ok(text) = fs::read_to_string(&path) {
                    if text.contains("AUTOFORGE_API_KEY")
                        || text.contains("ARK_API_KEY")
                        || text.contains("sk-top-secret")
                    {
                        return Err(GateError::ForgeLeakageDetected(format!(
                            "API credential marker leaked in `{}`",
                            path.display()
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    walk_bundle(bundle_dir, shape == ProductShape::WidgetApp)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), OutputError> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else {
            fs::copy(entry.path(), &dst_path)?;
        }
    }
    Ok(())
}

fn move_dir_replacing(src: &Path, dst: &Path) -> Result<(), OutputError> {
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_dir_recursive(src, dst)?;
    let _ = fs::remove_dir_all(src);
    Ok(())
}

/// Package an AC or A2R output directory together with `forge-player.exe` renamed to
/// `<product_name>.exe` and a signed `bundle-manifest.json`. Fails closed and preserves
/// any prior valid `bundle_root` on gate or build error.
pub fn build_standalone_bundle(
    req: &StandaloneBundleRequest,
) -> Result<StandaloneBundleManifest, OutputError> {
    validate_product_name(&req.product_name)?;
    if !req.player_exe_path.is_file() {
        return Err(OutputError::Gate(GateError::MissingTool(format!(
            "standalone player binary `{}` not found",
            req.player_exe_path.display()
        ))));
    }

    let parent = req
        .bundle_root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let seq = NEXT_BUNDLE_SEQ.fetch_add(1, Ordering::Relaxed);
    let root_str = req.bundle_root.to_string_lossy();
    let needs_ascii_stage = !root_str.is_ascii() || root_str.contains(' ');
    let stage_dir = if needs_ascii_stage {
        std::env::temp_dir().join(format!("autoforge_bundle_stage_{seq}"))
    } else {
        parent.join(format!(".forge-bundle-stage-{seq}"))
    };
    if stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }

    let res = (|| -> Result<StandaloneBundleManifest, OutputError> {
        let mut inner_req = req.output_req.clone();
        inner_req.output_root = stage_dir.clone();
        let output_manifest = match inner_req.backend {
            OutputBackend::Ac => build_ac_output(&inner_req)?,
            OutputBackend::A2r => build_a2r_output(&inner_req)?,
            OutputBackend::Av => {
                return Err(OutputError::BuildFailed {
                    backend: "av".into(),
                    reason: "standalone bundle requires compiled Ac or A2r backend".into(),
                });
            }
        };

        let exe_file = format!("{}.exe", req.product_name);
        fs::copy(&req.player_exe_path, stage_dir.join(&exe_file))?;

        let ui_presentation = if output_manifest.shape == ProductShape::WidgetApp {
            let src_data = inner_req.source_package_dir.join("app_data.json");
            if src_data.is_file() {
                let _ = fs::copy(&src_data, stage_dir.join("app_data.json"));
            }
            let src_assets = inner_req.source_package_dir.join("assets");
            if src_assets.is_dir() {
                let dst_assets = stage_dir.join("assets");
                let _ = fs::create_dir_all(&dst_assets);
                if let Ok(entries) = fs::read_dir(&src_assets) {
                    for ent in entries.flatten() {
                        let p = ent.path();
                        if p.is_file() {
                            let _ = fs::copy(&p, dst_assets.join(ent.file_name()));
                        }
                    }
                }
            }
            extract_bundle_ui_presentation(&inner_req)
        } else {
            None
        };
        let (tilemap_2d, sprite_anim_2d, character_2d, rig_2d, fx_config, gameplay_2d) =
            if output_manifest.shape == ProductShape::Topdown2d {
                (
                    copy_and_detect_tilemap_2d(&inner_req.source_package_dir, &stage_dir)?,
                    copy_and_detect_sprite_anim_2d(&inner_req.source_package_dir, &stage_dir)?,
                    copy_and_detect_character_2d(&inner_req.source_package_dir, &stage_dir)?,
                    copy_and_detect_rig_2d(&inner_req.source_package_dir, &stage_dir)?,
                    copy_and_detect_fx_config(&inner_req.source_package_dir, &stage_dir)?,
                    copy_and_detect_gameplay_2d(&inner_req.source_package_dir, &stage_dir)?,
                )
            } else {
                (None, None, None, None, None, None)
            };
        let gameplay_3d = if output_manifest.shape == ProductShape::Scene3d {
            copy_and_detect_gameplay_3d(&inner_req, &stage_dir)?
        } else {
            None
        };
        let bundle_manifest = StandaloneBundleManifest {
            format: STANDALONE_BUNDLE_FORMAT.into(),
            product_name: req.product_name.clone(),
            exe_file,
            backend: output_manifest.backend,
            shape: output_manifest.shape,
            uses_av_fallback: false,
            asset_licenses: output_manifest.asset_licenses.clone(),
            output_manifest,
            ui_presentation,
            tilemap_2d,
            sprite_anim_2d,
            character_2d,
            rig_2d,
            fx_config,
            gameplay_2d,
            gameplay_3d,
        };
        fs::write(
            stage_dir.join("bundle-manifest.json"),
            serde_json::to_vec_pretty(&bundle_manifest)?,
        )?;

        assert_clean_bundle_tree(&stage_dir, bundle_manifest.shape)?;

        let backup_dir = parent.join(format!(".forge-bundle-backup-{seq}"));
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        let had_previous = req.bundle_root.exists();
        if had_previous {
            move_dir_replacing(&req.bundle_root, &backup_dir)?;
        }
        if let Err(err) = move_dir_replacing(&stage_dir, &req.bundle_root) {
            if had_previous {
                let _ = move_dir_replacing(&backup_dir, &req.bundle_root);
            }
            return Err(err);
        }
        if had_previous {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        Ok(bundle_manifest)
    })();

    if res.is_err() && stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    res
}
