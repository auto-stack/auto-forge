//! Standalone glTF / GLB decoder and `// @glb` binding parser for `forge-player.exe`
//! (uses `gltf = "1.4"` + `agp` directly, keeping zero `forge-*` crate dependencies).

use agp::assets::textured::{AlphaModeDef, MeshVisual, Sampling};
use agp::assets::{ImageData, MaterialDef, MeshData, ModelData};
use agp::render3d::lighting_env::{
    InstancedLitBatch, InstancedLitItem, MaterialImage, MaterialMaps,
};
use glam::{Mat3, Mat4, Vec3, Vec4};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct GlbSubMesh {
    pub store_key: (String, String),
    pub maps: MaterialMaps,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub normal_scale: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct GlbOverrideGroup {
    pub prim_index: usize,
    pub model: Arc<ModelData>,
    pub submeshes: Vec<GlbSubMesh>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn gltf_image_to_rgba8(img: &gltf::image::Data) -> Vec<u8> {
    use gltf::image::Format;
    let px = &img.pixels;
    match img.format {
        Format::R8G8B8A8 => px.clone(),
        Format::R8G8B8 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<3>().0 {
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            out
        }
        Format::R8G8 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<2>().0 {
                out.extend_from_slice(&[c[0], c[1], c[0], 255]);
            }
            out
        }
        Format::R8 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for &v in px {
                out.extend_from_slice(&[v, v, v, 255]);
            }
            out
        }
        Format::R16G16B16A16 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<8>().0 {
                out.extend_from_slice(&[c[1], c[3], c[5], c[7]]);
            }
            out
        }
        Format::R16G16B16 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<6>().0 {
                out.extend_from_slice(&[c[1], c[3], c[5], 255]);
            }
            out
        }
        Format::R16G16 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<4>().0 {
                out.extend_from_slice(&[c[1], c[3], c[1], 255]);
            }
            out
        }
        Format::R16 => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<2>().0 {
                out.extend_from_slice(&[c[1], c[1], c[1], 255]);
            }
            out
        }
        Format::R32G32B32A32FLOAT => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<16>().0 {
                let to_u8 = |s: &[u8]| -> u8 {
                    let f = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                    (f.clamp(0.0, 1.0) * 255.0).round() as u8
                };
                out.extend_from_slice(&[
                    to_u8(&c[0..4]),
                    to_u8(&c[4..8]),
                    to_u8(&c[8..12]),
                    to_u8(&c[12..16]),
                ]);
            }
            out
        }
        Format::R32G32B32FLOAT => {
            let mut out = Vec::with_capacity((img.width * img.height * 4) as usize);
            for c in px.as_chunks::<12>().0 {
                let to_u8 = |s: &[u8]| -> u8 {
                    let f = f32::from_le_bytes([s[0], s[1], s[2], s[3]]);
                    (f.clamp(0.0, 1.0) * 255.0).round() as u8
                };
                out.extend_from_slice(&[to_u8(&c[0..4]), to_u8(&c[4..8]), to_u8(&c[8..12]), 255]);
            }
            out
        }
    }
}

fn compute_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut accum = vec![Vec3::ZERO; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let (ia, ib, ic) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if ia >= positions.len() || ib >= positions.len() || ic >= positions.len() {
            continue;
        }
        let a = Vec3::from(positions[ia]);
        let b = Vec3::from(positions[ib]);
        let c = Vec3::from(positions[ic]);
        let face = (b - a).cross(c - a);
        accum[ia] += face;
        accum[ib] += face;
        accum[ic] += face;
    }
    accum
        .into_iter()
        .map(|n| {
            let norm = n.normalize_or_zero();
            if norm.length_squared() < 1e-6 {
                [0.0, 1.0, 0.0]
            } else {
                norm.to_array()
            }
        })
        .collect()
}

fn decode_gltf_bytes(bytes: &[u8]) -> Result<ModelData, String> {
    let (doc, buffers, raw_images) =
        gltf::import_slice(bytes).map_err(|e| format!("glTF/GLB decode failed: {e}"))?;
    let mut images = Vec::with_capacity(raw_images.len());
    for img in &raw_images {
        let rgba = gltf_image_to_rgba8(img);
        let source_sha256 = sha256_hex(&rgba);
        images.push(Arc::new(ImageData {
            width: img.width,
            height: img.height,
            rgba,
            source_sha256,
        }));
    }

    let mut meshes = Vec::new();
    fn visit_node(
        node: &gltf::Node<'_>,
        parent: Mat4,
        buffers: &[gltf::buffer::Data],
        images: &[Arc<ImageData>],
        out: &mut Vec<MeshData>,
    ) -> Result<(), String> {
        let global = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if let Some(mesh) = node.mesh() {
            let base = mesh.name().or_else(|| node.name()).unwrap_or("mesh");
            for (prim_idx, primitive) in mesh.primitives().enumerate() {
                if primitive.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let reader = primitive.reader(|b| buffers.get(b.index()).map(|d| &d.0[..]));
                let raw_positions: Vec<[f32; 3]> = reader
                    .read_positions()
                    .ok_or_else(|| format!("glTF primitive `{base}#{prim_idx}` missing POSITION"))?
                    .collect();
                let indices: Vec<u32> = match reader.read_indices() {
                    Some(iter) => iter.into_u32().collect(),
                    None => (0..raw_positions.len() as u32).collect(),
                };
                if raw_positions.is_empty()
                    || indices.is_empty()
                    || !indices.len().is_multiple_of(3)
                {
                    continue;
                }
                let raw_normals: Vec<[f32; 3]> = match reader.read_normals() {
                    Some(iter) => {
                        let v: Vec<_> = iter.collect();
                        if v.len() == raw_positions.len() {
                            v
                        } else {
                            compute_normals(&raw_positions, &indices)
                        }
                    }
                    None => compute_normals(&raw_positions, &indices),
                };
                let nrm_mat = Mat3::from_mat4(global).inverse().transpose();
                let positions: Vec<[f32; 3]> = raw_positions
                    .iter()
                    .map(|p| {
                        let v = global * Vec4::new(p[0], p[1], p[2], 1.0);
                        [v.x, v.y, v.z]
                    })
                    .collect();
                let normals: Vec<[f32; 3]> = raw_normals
                    .iter()
                    .map(|n| {
                        let wn = (nrm_mat * Vec3::from(*n)).normalize_or_zero();
                        if wn.length_squared() < 1e-6 {
                            [0.0, 1.0, 0.0]
                        } else {
                            wn.to_array()
                        }
                    })
                    .collect();
                let uv: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
                    Some(tc) => {
                        let v: Vec<_> = tc.into_f32().collect();
                        if v.len() == positions.len() {
                            v
                        } else {
                            vec![[0.0, 0.0]; positions.len()]
                        }
                    }
                    None => vec![[0.0, 0.0]; positions.len()],
                };
                let vertex_colors = reader
                    .read_colors(0)
                    .map(|c| c.into_rgba_f32().collect::<Vec<_>>())
                    .filter(|v| v.len() == positions.len());
                let material = primitive.material();
                let pbr = material.pbr_metallic_roughness();
                let base_img = pbr
                    .base_color_texture()
                    .and_then(|t| images.get(t.texture().source().index()))
                    .cloned();
                let normal_img = material
                    .normal_texture()
                    .and_then(|t| images.get(t.texture().source().index()))
                    .cloned();
                let normal_scale = material.normal_texture().map(|t| t.scale()).unwrap_or(1.0);
                let mr_tex = pbr.metallic_roughness_texture();
                let mr_img = mr_tex
                    .as_ref()
                    .and_then(|t| images.get(t.texture().source().index()))
                    .cloned();
                let occ_in_mr = material
                    .occlusion_texture()
                    .zip(mr_tex.as_ref())
                    .is_some_and(|(o, m)| {
                        o.texture().source().index() == m.texture().source().index()
                    });
                let em_img = material
                    .emissive_texture()
                    .and_then(|t| images.get(t.texture().source().index()))
                    .cloned();
                let alpha_mode = match material.alpha_mode() {
                    gltf::material::AlphaMode::Opaque => AlphaModeDef::Opaque,
                    gltf::material::AlphaMode::Mask => {
                        AlphaModeDef::Mask(material.alpha_cutoff().unwrap_or(0.5))
                    }
                    gltf::material::AlphaMode::Blend => AlphaModeDef::Blend,
                };
                out.push(MeshData {
                    visual: Some(MeshVisual {
                        uv,
                        vertex_colors,
                        image: base_img,
                        normal_image: normal_img,
                        normal_scale,
                        metallic_roughness_image: mr_img,
                        occlusion_in_mr: occ_in_mr,
                        emissive_image: em_img,
                        emissive_factor: material.emissive_factor(),
                        alpha_mode,
                        sampling: Sampling::default(),
                        double_sided: material.double_sided(),
                        node_index: node.index(),
                        mesh_index: mesh.index(),
                        primitive_index: prim_idx,
                        world: global.to_cols_array_2d(),
                    }),
                    name: format!("{base}#{prim_idx}_n{}", node.index()),
                    positions,
                    normals,
                    indices,
                    material: MaterialDef {
                        name: material.name().unwrap_or("material").to_string(),
                        base_color: pbr.base_color_factor(),
                        metallic: pbr.metallic_factor(),
                        roughness: pbr.roughness_factor(),
                    },
                });
            }
        }
        for child in node.children() {
            visit_node(&child, global, buffers, images, out)?;
        }
        Ok(())
    }

    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for node in scene.nodes() {
            visit_node(&node, Mat4::IDENTITY, &buffers, &images, &mut meshes)?;
        }
    }
    if meshes.is_empty() {
        return Err("glTF/GLB asset contains no renderable triangle meshes".into());
    }
    Ok(ModelData {
        source_sha256: sha256_hex(bytes),
        meshes,
    })
}

fn declared_primitive_names_and_bindings(
    sources: &BTreeMap<String, String>,
    scene: Option<&crate::scene3d_runtime::Scene>,
    bundle_dir: &Path,
) -> (Vec<String>, BTreeMap<String, String>) {
    let mut prim_names = Vec::new();
    let mut bindings = BTreeMap::new();
    if let Some(scene) = scene {
        prim_names.extend(
            scene
                .units
                .iter()
                .flat_map(|u| &u.nodes)
                .flat_map(|n| &n.objects)
                .filter(|o| o.kind == "primitive3d")
                .map(|o| o.name.clone()),
        );
        bindings.clone_from(&scene.glb);
    }
    for (rel, content) in sources {
        if !rel.ends_with(".at") || rel == "pac.at" {
            continue;
        }
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("primitive3d ") {
                if let Some(ident) = rest
                    .split(|c: char| c.is_whitespace() || c == '{')
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    prim_names.push(ident.to_string());
                }
                continue;
            }
            if let Some(comment) = trimmed.strip_prefix("//") {
                let c = comment.trim_start();
                if let Some(after) = c.strip_prefix("@glb") {
                    if after.chars().next().is_some_and(char::is_whitespace) {
                        let parts: Vec<&str> = after.split_whitespace().collect();
                        if parts.len() >= 2 {
                            let inst = parts[0].trim();
                            let asset = parts[1].trim_matches('"').trim_matches('\'');
                            if !inst.is_empty() && !asset.is_empty() {
                                bindings.insert(inst.to_string(), asset.replace('\\', "/"));
                            }
                        }
                    }
                }
            }
        }
    }
    for name in &prim_names {
        if bindings.contains_key(name) {
            continue;
        }
        for ext in ["glb", "gltf"] {
            let rel = format!("assets/{name}.{ext}");
            if bundle_dir.join(&rel).is_file() {
                bindings.insert(name.clone(), rel);
                break;
            }
        }
    }
    (prim_names, bindings)
}

pub(crate) fn load_bundle_glb_overrides(
    sources: &BTreeMap<String, String>,
    scene: Option<&crate::scene3d_runtime::Scene>,
    bundle_dir: &Path,
) -> Result<Vec<GlbOverrideGroup>, String> {
    let (prim_names, bindings) = declared_primitive_names_and_bindings(sources, scene, bundle_dir);
    let mut groups = Vec::new();
    let admit_opt =
        |opt: Option<&ImageData>, srgb: bool| -> Result<Option<MaterialImage>, String> {
            opt.map(|img| {
                MaterialImage::admit(img.width, img.height, img.rgba.clone(), srgb)
                    .map_err(|e| e.to_string())
            })
            .transpose()
        };

    for (prim_index, name) in prim_names.iter().enumerate() {
        let Some(asset_rel) = bindings.get(name) else {
            continue;
        };
        if !asset_rel.starts_with("assets/")
            || !Path::new(asset_rel)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err(format!("invalid bundled GLB path `{asset_rel}`"));
        }
        let path = bundle_dir.join(asset_rel);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("failed to read bundled GLB `{asset_rel}`: {e}"))?;
        let model = Arc::new(decode_gltf_bytes(&bytes)?);
        let mut submeshes = Vec::with_capacity(model.meshes.len());
        for mesh in &model.meshes {
            let visual = mesh.visual.as_ref();
            let albedo = admit_opt(visual.and_then(|v| v.image.as_deref()), true)?;
            let normal = admit_opt(visual.and_then(|v| v.normal_image.as_deref()), false)?;
            let mr = admit_opt(
                visual.and_then(|v| v.metallic_roughness_image.as_deref()),
                false,
            )?;
            let ao_in_roughness_r = visual.is_some_and(|v| v.occlusion_in_mr) && mr.is_some();
            let emissive = admit_opt(visual.and_then(|v| v.emissive_image.as_deref()), true)?;
            let maps = MaterialMaps {
                albedo,
                normal,
                roughness: mr.clone(),
                metallic: mr,
                emissive,
                ao_in_roughness_r,
            };
            let key_name = if !maps.is_empty() {
                format!("{}#uv", mesh.name)
            } else {
                mesh.name.clone()
            };
            submeshes.push(GlbSubMesh {
                store_key: (model.source_sha256.clone(), key_name),
                maps,
                base_color: mesh.material.base_color,
                metallic: mesh.material.metallic,
                roughness: mesh.material.roughness.clamp(0.05, 1.0),
                emissive: visual.map(|v| v.emissive_factor).unwrap_or([0.0; 3]),
                normal_scale: visual.map(|v| v.normal_scale).unwrap_or(1.0),
            });
        }
        groups.push(GlbOverrideGroup {
            prim_index,
            model,
            submeshes,
        });
    }
    Ok(groups)
}

pub(crate) fn replace_glb_batches(
    orig_batches: &[InstancedLitBatch],
    overrides: &[GlbOverrideGroup],
) -> Result<Vec<InstancedLitBatch>, String> {
    let mut out = Vec::with_capacity(orig_batches.len() + overrides.len() * 2);
    for (idx, batch) in orig_batches.iter().enumerate() {
        if let Some(group) = overrides.iter().find(|g| g.prim_index == idx) {
            let src_item = batch.items.first().ok_or("empty batch item")?;
            let matrix = src_item.model;
            for sub in &group.submeshes {
                let color = [
                    sub.base_color[0],
                    sub.base_color[1],
                    sub.base_color[2],
                    sub.base_color[3] * src_item.color[3],
                ];
                let item = InstancedLitItem::admit(
                    matrix,
                    color,
                    sub.metallic,
                    sub.roughness,
                    sub.emissive,
                )
                .and_then(|it| it.with_normal_scale(sub.normal_scale))
                .map_err(|e| e.to_string())?;
                out.push(
                    InstancedLitBatch::admit(sub.store_key.clone(), vec![item])
                        .map_err(|e| e.to_string())?
                        .with_material(batch.transparent, batch.blending, sub.maps.clone())
                        .with_view_space(false),
                );
            }
        } else {
            out.push(batch.clone());
        }
    }
    Ok(out)
}
