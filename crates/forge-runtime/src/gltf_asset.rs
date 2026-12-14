//! PLAN-025: `.glb` / self-contained `.gltf` decoding into `agp::assets::ModelData`
//! and `MaterialMaps` (PBR baseColor, normal, metallic-roughness, emissive, baked node
//! transforms, and auto-computed normals when absent), plus declarative `// @glb`
//! binding discovery for `view-3d` scenes.

use agp::assets::textured::{AlphaModeDef, MeshVisual, Sampling};
use agp::assets::{ImageData, MaterialDef, MeshData, ModelData};
use agp::render3d::lighting_env::{MaterialImage, MaterialMaps};
use glam::{Mat3, Mat4, Vec3, Vec4};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlbSummary {
    pub mesh_count: usize,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub texture_count: usize,
    pub sha256: String,
}

#[derive(Clone, Debug)]
pub struct LoadedGlbModel {
    pub model: ModelData,
    pub materials: Vec<MaterialMaps>,
    pub summary: GlbSummary,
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

fn convert_gltf_image(img: &gltf::image::Data, tag: &str) -> Result<Arc<ImageData>, String> {
    if img.width == 0 || img.height == 0 || img.width > 2048 || img.height > 2048 {
        return Err(format!(
            "glTF texture `{tag}` dimensions {}x{} out of supported range 1..=2048",
            img.width, img.height
        ));
    }
    let rgba = gltf_image_to_rgba8(img);
    let expected = (img.width as usize)
        .checked_mul(img.height as usize)
        .and_then(|n| n.checked_mul(4));
    if expected != Some(rgba.len()) {
        return Err(format!("glTF texture `{tag}` RGBA byte length mismatch"));
    }
    let source_sha256 = sha256_hex(&rgba);
    Ok(Arc::new(ImageData {
        width: img.width,
        height: img.height,
        rgba,
        source_sha256,
    }))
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

fn sampling_from_texture(tex: &gltf::Texture<'_>) -> Sampling {
    let s = tex.sampler();
    let mag = match s.mag_filter() {
        Some(gltf::texture::MagFilter::Nearest) => 9728,
        _ => 9729,
    };
    let min = match s.min_filter() {
        Some(gltf::texture::MinFilter::Nearest) => 9728,
        _ => 9729,
    };
    let wrap_s = match s.wrap_s() {
        gltf::texture::WrappingMode::ClampToEdge => 33071,
        gltf::texture::WrappingMode::MirroredRepeat => 33648,
        gltf::texture::WrappingMode::Repeat => 10497,
    };
    let wrap_t = match s.wrap_t() {
        gltf::texture::WrappingMode::ClampToEdge => 33071,
        gltf::texture::WrappingMode::MirroredRepeat => 33648,
        gltf::texture::WrappingMode::Repeat => 10497,
    };
    Sampling {
        mag,
        min,
        wrap_s,
        wrap_t,
    }
}

fn decode_primitive_pbr(
    primitive: &gltf::Primitive<'_>,
    buffers: &[gltf::buffer::Data],
    images: &[Arc<ImageData>],
    world: Mat4,
    slot_indices: [usize; 3],
    name: String,
) -> Result<MeshData, String> {
    let [node_index, mesh_index, primitive_index] = slot_indices;
    if primitive.mode() != gltf::mesh::Mode::Triangles {
        return Err(format!(
            "glTF primitive `{name}` must use Triangle mode, got {:?}",
            primitive.mode()
        ));
    }
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|d| &d.0[..]));
    let raw_positions: Vec<[f32; 3]> = reader
        .read_positions()
        .ok_or_else(|| format!("glTF primitive `{name}` missing POSITION attribute"))?
        .collect();
    if raw_positions.is_empty() {
        return Err(format!("glTF primitive `{name}` has empty vertex list"));
    }
    let indices: Vec<u32> = match reader.read_indices() {
        Some(iter) => iter.into_u32().collect(),
        None => (0..raw_positions.len() as u32).collect(),
    };
    if indices.is_empty() || !indices.len().is_multiple_of(3) {
        return Err(format!(
            "glTF primitive `{name}` requires non-empty triangle indices"
        ));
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

    let normal_matrix = Mat3::from_mat4(world).inverse().transpose();
    let mut positions = Vec::with_capacity(raw_positions.len());
    for p in &raw_positions {
        let wp = world * Vec4::new(p[0], p[1], p[2], 1.0);
        positions.push([wp.x, wp.y, wp.z]);
    }
    let mut normals = Vec::with_capacity(raw_normals.len());
    for n in &raw_normals {
        let wn = (normal_matrix * Vec3::from(*n)).normalize_or_zero();
        normals.push(if wn.length_squared() < 1e-6 {
            [0.0, 1.0, 0.0]
        } else {
            wn.to_array()
        });
    }

    let uv: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
        Some(tc) => tc.into_f32().collect(),
        None => vec![[0.0, 0.0]; positions.len()],
    };
    let uv = if uv.len() == positions.len() {
        uv
    } else {
        vec![[0.0, 0.0]; positions.len()]
    };

    let vertex_colors = reader
        .read_colors(0)
        .map(|c| c.into_rgba_f32().collect::<Vec<_>>())
        .filter(|v| v.len() == positions.len());

    let material = primitive.material();
    let pbr = material.pbr_metallic_roughness();
    let base_info = pbr.base_color_texture();
    let base_image = base_info
        .as_ref()
        .and_then(|info| images.get(info.texture().source().index()))
        .cloned();
    let normal_tex = material.normal_texture();
    let normal_image = normal_tex
        .as_ref()
        .and_then(|info| images.get(info.texture().source().index()))
        .cloned();
    let normal_scale = normal_tex.as_ref().map(|t| t.scale()).unwrap_or(1.0);
    let mr_tex = pbr.metallic_roughness_texture();
    let metallic_roughness_image = mr_tex
        .as_ref()
        .and_then(|info| images.get(info.texture().source().index()))
        .cloned();
    let occlusion_in_mr = material
        .occlusion_texture()
        .zip(mr_tex.as_ref())
        .is_some_and(|(occ, mr)| occ.texture().source().index() == mr.texture().source().index());
    let emissive_tex = material.emissive_texture();
    let emissive_image = emissive_tex
        .as_ref()
        .and_then(|info| images.get(info.texture().source().index()))
        .cloned();
    let alpha_mode = match material.alpha_mode() {
        gltf::material::AlphaMode::Opaque => AlphaModeDef::Opaque,
        gltf::material::AlphaMode::Mask => {
            AlphaModeDef::Mask(material.alpha_cutoff().unwrap_or(0.5))
        }
        gltf::material::AlphaMode::Blend => AlphaModeDef::Blend,
    };
    let sampling = base_info
        .as_ref()
        .map(|info| sampling_from_texture(&info.texture()))
        .unwrap_or_default();

    let visual = MeshVisual {
        uv,
        vertex_colors,
        image: base_image,
        normal_image,
        normal_scale,
        metallic_roughness_image,
        occlusion_in_mr,
        emissive_image,
        emissive_factor: material.emissive_factor(),
        alpha_mode,
        sampling,
        double_sided: material.double_sided(),
        node_index,
        mesh_index,
        primitive_index,
        world: world.to_cols_array_2d(),
    };

    Ok(MeshData {
        visual: Some(visual),
        name,
        positions,
        normals,
        indices,
        material: MaterialDef {
            name: material.name().unwrap_or("material").to_string(),
            base_color: pbr.base_color_factor(),
            metallic: pbr.metallic_factor(),
            roughness: pbr.roughness_factor(),
        },
    })
}

fn collect_scene_node(
    node: &gltf::Node<'_>,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    images: &[Arc<ImageData>],
    out: &mut Vec<MeshData>,
) -> Result<(), String> {
    let global = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        let base_name = mesh
            .name()
            .or_else(|| node.name())
            .unwrap_or("mesh")
            .to_string();
        for (prim_idx, primitive) in mesh.primitives().enumerate() {
            let name = format!("{base_name}#{prim_idx}_n{}", node.index());
            let decoded = decode_primitive_pbr(
                &primitive,
                buffers,
                images,
                global,
                [node.index(), mesh.index(), prim_idx],
                name,
            )?;
            out.push(decoded);
        }
    }
    for child in node.children() {
        collect_scene_node(&child, global, buffers, images, out)?;
    }
    Ok(())
}

pub fn extract_material_maps(model: &ModelData) -> Result<Vec<MaterialMaps>, String> {
    let admit_opt =
        |opt: Option<&ImageData>, srgb: bool| -> Result<Option<MaterialImage>, String> {
            opt.map(|img| {
                MaterialImage::admit(img.width, img.height, img.rgba.clone(), srgb)
                    .map_err(|e| e.to_string())
            })
            .transpose()
        };
    model
        .meshes
        .iter()
        .map(|mesh| {
            let visual = mesh.visual.as_ref();
            let albedo = admit_opt(visual.and_then(|v| v.image.as_deref()), true)?;
            let normal = admit_opt(visual.and_then(|v| v.normal_image.as_deref()), false)?;
            let mr = admit_opt(
                visual.and_then(|v| v.metallic_roughness_image.as_deref()),
                false,
            )?;
            let ao_in_roughness_r = visual.is_some_and(|v| v.occlusion_in_mr) && mr.is_some();
            let emissive = admit_opt(visual.and_then(|v| v.emissive_image.as_deref()), true)?;
            Ok(MaterialMaps {
                albedo,
                normal,
                roughness: mr.clone(),
                metallic: mr,
                emissive,
                ao_in_roughness_r,
            })
        })
        .collect()
}

/// Decode `.glb` or self-contained `.gltf` bytes into a PBR `ModelData` + per-mesh `MaterialMaps`.
pub fn load_gltf_or_glb_bytes(bytes: &[u8]) -> Result<LoadedGlbModel, String> {
    if bytes.is_empty() {
        return Err("invalid glTF/GLB asset payload (empty buffer)".into());
    }
    let (doc, buffers, raw_images) =
        gltf::import_slice(bytes).map_err(|e| format!("invalid glTF/GLB asset payload: {e}"))?;

    let mut images = Vec::with_capacity(raw_images.len());
    for (idx, img) in raw_images.iter().enumerate() {
        images.push(convert_gltf_image(img, &format!("image[{idx}]"))?);
    }

    let mut meshes = Vec::new();
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        for node in scene.nodes() {
            collect_scene_node(&node, Mat4::IDENTITY, &buffers, &images, &mut meshes)?;
        }
    } else {
        for mesh in doc.meshes() {
            let base_name = mesh.name().unwrap_or("mesh").to_string();
            for (prim_idx, primitive) in mesh.primitives().enumerate() {
                let decoded = decode_primitive_pbr(
                    &primitive,
                    &buffers,
                    &images,
                    Mat4::IDENTITY,
                    [0, mesh.index(), prim_idx],
                    format!("{base_name}#{prim_idx}"),
                )?;
                meshes.push(decoded);
            }
        }
    }

    if meshes.is_empty() {
        return Err("glTF/GLB asset contains no renderable triangle meshes".into());
    }

    let total_vertices = meshes.iter().map(|m| m.positions.len()).sum();
    let total_triangles = meshes.iter().map(|m| m.indices.len() / 3).sum();
    let sha256 = sha256_hex(bytes);
    let model = ModelData {
        source_sha256: sha256.clone(),
        meshes,
    };
    let materials = extract_material_maps(&model)?;
    let summary = GlbSummary {
        mesh_count: model.meshes.len(),
        total_vertices,
        total_triangles,
        texture_count: images.len(),
        sha256,
    };
    Ok(LoadedGlbModel {
        model,
        materials,
        summary,
    })
}

/// Validate `.glb` / `.gltf` asset bytes strictly before admitting to `assets/`.
pub fn validate_glb_or_gltf_bytes(bytes: &[u8]) -> Result<GlbSummary, String> {
    load_gltf_or_glb_bytes(bytes).map(|loaded| loaded.summary)
}

/// Parse declared `primitive3d <name>` identifiers across non-`.forge/` `.at` sources.
pub fn declared_primitive3d_names(source_files: &BTreeMap<String, String>) -> Vec<String> {
    let mut names = Vec::new();
    for (rel, content) in source_files {
        if rel.starts_with(".forge/") || rel.contains("/.forge/") || !rel.ends_with(".at") {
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
                    names.push(ident.to_string());
                }
            }
        }
    }
    names
}

/// Resolve `instance_name -> assets/...` GLB/glTF bindings from `// @glb <instance> <assets/...>`
/// comments or convention matching `assets/<instance>.glb` / `.gltf`.
pub fn parse_glb_bindings(
    source_files: &BTreeMap<String, String>,
    asset_files: &BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, String> {
    let mut bindings = BTreeMap::new();
    for (rel, content) in source_files {
        if rel.starts_with(".forge/") || rel.contains("/.forge/") || !rel.ends_with(".at") {
            continue;
        }
        for line in content.lines() {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix("//") else {
                continue;
            };
            let rest = rest.trim_start();
            let Some(after) = rest.strip_prefix("@glb") else {
                continue;
            };
            if !after.chars().next().is_some_and(char::is_whitespace) {
                continue;
            }
            let parts: Vec<&str> = after.split_whitespace().collect();
            if parts.len() >= 2 {
                let instance = parts[0].trim();
                let asset_rel = parts[1].trim_matches('"').trim_matches('\'');
                if !instance.is_empty() && !asset_rel.is_empty() {
                    bindings.insert(instance.to_string(), asset_rel.replace('\\', "/"));
                }
            }
        }
    }

    for name in declared_primitive3d_names(source_files) {
        if bindings.contains_key(&name) {
            continue;
        }
        for ext in ["glb", "gltf"] {
            let candidate = format!("assets/{name}.{ext}");
            if asset_files.contains_key(&candidate) {
                bindings.insert(name.clone(), candidate);
                break;
            }
        }
    }

    bindings
}
