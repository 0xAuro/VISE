//! Additive v4 material, texture and placement IPC.
use crate::{
    commands,
    state::{StudioState, TtpfCache},
    v3::{self, ModelDetailDto, RpfSession},
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use vise_studio_api::Submesh;
use vise_vicerpf::roxmltree;
use vise_vicerpf::{
    model::{self, Drawable},
    psin::Dict,
    pso, texture,
};

#[derive(Default)]
pub struct TextureIndex {
    game: Option<PathBuf>,
    pub keys: HashMap<u64, (String, usize)>,
    indexed: HashSet<String>,
}

pub fn is_lod_variant(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let stem = n.rsplit_once('.').map_or(n.as_str(), |(s, _)| s);
    [
        "_mid",
        "_low",
        "_batchlod",
        "_slod",
        "_lod",
        "+lo",
    ]
    .iter()
    .any(|suffix| {
        stem.rfind(suffix)
            .is_some_and(|i| stem[i + suffix.len()..].chars().all(|c| c.is_ascii_digit()))
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSubmeshDto {
    pub index: usize,
    pub name: String,
    pub shader: String,
    pub texture_name: Option<String>,
    pub texture_hash: Option<String>,
    pub has_resolved_texture: bool,
    pub vertex_count: usize,
    pub triangle_count: usize,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoneDto {
    pub index: usize,
    pub name: String,
    pub parent: i32,
    pub pos: [f32; 3],
}

fn geometry_name(d: &Drawable, di: usize, gi: usize) -> String {
    format!(
        "{}_geometry{gi}",
        if d.name.is_empty() {
            format!("drawable{di}")
        } else {
            d.name.clone()
        }
    )
}
fn diffuse(d: &Drawable, shader: usize) -> Option<u64> {
    d.diffuse
        .get(shader)
        .copied()
        .flatten()
        .filter(|h| *h != model::NO_TEXTURE)
}
pub fn submesh_ranges(ds: &[Drawable]) -> Vec<Submesh> {
    let mut out = Vec::new();
    let mut start = 0;
    for (di, d) in ds.iter().enumerate() {
        for (gi, g) in d.geometries.iter().enumerate() {
            if g.indices.is_empty() {
                continue;
            }
            out.push(Submesh {
                index_start: start,
                index_count: g.indices.len() as u32,
                name: geometry_name(d, di, gi),
                material: diffuse(d, g.shader)
                    .map_or_else(|| format!("shader_{}", g.shader), |h| format!("0x{h:016x}")),
            });
            start += g.indices.len() as u32;
        }
    }
    out
}
pub fn submesh_details(ds: &[Drawable], bytes: &[u8], virt: u64) -> Vec<ModelSubmeshDto> {
    let names = vise_vicerpf::nameset::bundled();
    let shaders = model::shader_names(bytes, virt as usize).unwrap_or_default();
    let mut out = Vec::new();
    for (di, d) in ds.iter().enumerate() {
        for (gi, g) in d.geometries.iter().enumerate() {
            if g.indices.is_empty() {
                continue;
            }
            let hash = diffuse(d, g.shader);
            out.push(ModelSubmeshDto {
                index: out.len(),
                name: geometry_name(d, di, gi),
                shader: shaders
                    .get(di)
                    .and_then(|s| s.get(g.shader))
                    .map_or_else(|| format!("shader_{}", g.shader), |h| format!("0x{h:08x}")),
                texture_name: hash.and_then(|h| names.get(h).map(str::to_owned)),
                texture_hash: hash.map(|h| format!("0x{h:016x}")),
                has_resolved_texture: false,
                vertex_count: g.positions.len(),
                triangle_count: g.indices.len() / 3,
            });
        }
    }
    out
}
pub fn bone_details(ds: &[Drawable]) -> Vec<BoneDto> {
    let mut out = Vec::new();
    for d in ds {
        let base = out.len();
        for b in &d.bones {
            out.push(BoneDto {
                index: out.len(),
                name: if b.name.is_empty() {
                    format!("0x{:08x}", b.hash)
                } else {
                    b.name.clone()
                },
                parent: b.parent.map_or(-1, |p| (base + p) as i32),
                pos: b.translation,
            });
        }
    }
    out
}
fn texture_keys(key: &str) -> Vec<u64> {
    let key = key.trim();
    let mut keys = Vec::new();
    if key.starts_with("0x")
        || key.starts_with("0X")
        || (key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        if let Ok(h) =
            u64::from_str_radix(key.trim_start_matches("0x").trim_start_matches("0X"), 16)
        {
            keys.push(h);
        }
    }
    keys.extend([
        vicerpf_core::hash::name64(key),
        vise_hash::murmur3_x64_128_low64(key),
        vise_hash::murmur3_x64_128_low64(&key.to_ascii_lowercase()),
        vise_hash::hash64_ascii_lower(key),
    ]);
    keys.sort_unstable();
    keys.dedup();
    keys
}
fn matches_texture(t: &texture::Texture, key: &str, keys: &[u64]) -> bool {
    t.name_hash.is_some_and(|h| keys.contains(&h))
        || t.name.eq_ignore_ascii_case(key)
        || texture_keys(&t.name).iter().any(|h| keys.contains(h))
}
/// Find pgDictionary headers in the virtual block. Pointers retain their resource bases.
fn embedded(
    platform: &'static vicerpf_core::platform::Platform,
    bytes: &[u8],
    virt: u64,
) -> Vec<texture::Texture> {
    let mut out = Vec::new();
    let virt = (virt as usize).min(bytes.len());
    let mut seen = HashSet::new();
    for base in (0..virt.saturating_sub(0x40)).step_by(8) {
        let n = u16::from_le_bytes(bytes[base + 0x38..base + 0x3a].try_into().unwrap());
        if n == 0 || n > 4096 || bytes[base + 0x28..base + 0x2a] != n.to_le_bytes() {
            continue;
        }
        let ptr = u64::from_le_bytes(bytes[base + 0x30..base + 0x38].try_into().unwrap());
        if !(0x5000_0000..0x5000_0000 + virt as u64).contains(&ptr) {
            continue;
        }
        if let Ok(texs) = texture::dictionary_at(platform, bytes, virt, base) {
            out.extend(
                texs.into_iter()
                    .filter(|t| seen.insert((t.at, t.name.clone()))),
            );
        }
    }
    out
}
fn siblings(
    session: &RpfSession,
    archive: &vicerpf_core::rpf::Archive,
    file: &str,
) -> Vec<(usize, String)> {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let stem = stem
        .strip_suffix("+hi")
        .or_else(|| stem.strip_suffix("+lo"))
        .unwrap_or(stem);
    let wanted = [stem.to_string(), format!("{stem}+hi")];
    let names = vise_vicerpf::nameset::bundled();
    let mut out = Vec::new();
    for target in wanted {
        for (i, entry) in archive.entries.iter().enumerate() {
            let (name, ext, file) = v3::entry_names(&session.exe, names, entry);
            if ext == "ztd"
                && (name.eq_ignore_ascii_case(&target)
                    || entry.name == vicerpf_core::hash::name64(&target))
            {
                out.push((i, file));
            }
        }
    }
    out
}
fn ensure_index(
    state: &StudioState,
    cache: &TtpfCache,
    game: &std::path::Path,
) -> Result<(), String> {
    let mut index = state.model_textures.lock().map_err(|e| e.to_string())?;
    let mut pools = cache.0.lock().map_err(|e| e.to_string())?;
    if index.game.as_deref() != Some(game) {
        *index = TextureIndex {
            game: Some(game.to_path_buf()),
            ..TextureIndex::default()
        };
        for path in v3::list_ttpf(game) {
            let path = commands::canonical_path(&path)?;
            let key = path.display().to_string();
            if !pools.contains_key(&key) {
                let pool = vise_ttpf::TtpfPool::open(&path).map_err(|e| format!("{key}: {e}"))?;
                pools.insert(key, pool);
            }
        }
    }
    let mut paths: Vec<_> = pools.keys().cloned().collect();
    paths.sort();
    for path in paths {
        if !index.indexed.insert(path.clone()) {
            continue;
        }
        // Read hash descriptors directly: list_entries computes a full tiled mip
        // allocation for every texture, which is unnecessary for this key index.
        let table = vise_vicerpf::ttpf::Store::open(std::path::Path::new(&path))
            .map_err(|e| format!("{path}: {e:#}"))?;
        for (entry_index, texture) in table.textures.iter().enumerate() {
            index.keys.entry(texture.hash).or_insert_with(|| (path.clone(), entry_index));
        }
    }
    Ok(())
}
fn dictionary_vimg(t: &texture::Texture) -> Result<Vec<u8>, String> {
    let (img, mip) = texture::preview_pixels(t, 1024).map_err(|e| format!("{e:#}"))?;
    let rgba: Vec<u8> = match img.kind {
        texture::Px::Rgba8 => img.px,
        texture::Px::Grey16 => img
            .px
            .chunks_exact(2)
            .flat_map(|p| [p[1], p[1], p[1], 255])
            .collect(),
        texture::Px::Rgba16 => img
            .px
            .chunks_exact(8)
            .flat_map(|p| [p[1], p[3], p[5], p[7]])
            .collect(),
    };
    let mut image = image::RgbaImage::from_raw(img.width, img.height, rgba)
        .ok_or("invalid decoded texture dimensions")?;
    if image.width().max(image.height()) > 1024 {
        let factor = 1024.0 / image.width().max(image.height()) as f32;
        image = image::imageops::resize(
            &image,
            (image.width() as f32 * factor).max(1.0) as u32,
            (image.height() as f32 * factor).max(1.0) as u32,
            image::imageops::FilterType::Triangle,
        );
    }
    Ok(commands::pack_vimg1(
        image.width(),
        image.height(),
        mip,
        t.levels,
        &format!("dxgi:{}", t.format.dxgi),
        image.as_raw(),
    ))
}
pub fn load_texture(
    state: &StudioState,
    cache: &TtpfCache,
    session: &RpfSession,
    chain: &[String],
    entry_index: usize,
    key: &str,
) -> Result<Vec<u8>, String> {
    let keys = texture_keys(key);
    let (archive, entry, bytes, _, file) = v3::read_entry(session, chain, entry_index)?;
    let mut errors = Vec::new();
    for t in embedded(session.exe.platform, &bytes, entry.virt)
        .iter()
        .filter(|t| matches_texture(t, key, &keys))
    {
        match dictionary_vimg(t) {
            Ok(v) => return Ok(v),
            Err(e) => errors.push(e),
        }
    }
    for (i, _) in siblings(session, &archive, &file) {
        let e = &archive.entries[i];
        let bytes = archive
            .read(&session.exe, e)
            .map_err(|e| format!("{e:#}"))?;
        if let Ok(texs) = texture::dictionary(session.exe.platform, &bytes, e.virt as usize) {
            for t in texs.iter().filter(|t| matches_texture(t, key, &keys)) {
                match dictionary_vimg(t) {
                    Ok(v) => return Ok(v),
                    Err(e) => errors.push(e),
                }
            }
        }
    }
    ensure_index(state, cache, &session.game)?;
    let location = {
        let index = state.model_textures.lock().map_err(|e| e.to_string())?;
        keys.iter().find_map(|k| index.keys.get(k).cloned())
    };
    if let Some((path, i)) = location {
        let pools = cache.0.lock().map_err(|e| e.to_string())?;
        let pool = pools.get(&path).ok_or("indexed pool was closed")?;
        // Confirm the cached index against the pool's public key lookup.
        if !keys.iter().any(|k| pool.find_by_key(*k) == Some(i)) {
            return Err("stale texture index".into());
        }
        let img = pool
            .decode_rgba(i, None, Some(1024))
            .map_err(|e| e.to_string())?;
        return Ok(commands::pack_vimg1(
            img.width,
            img.height,
            img.mip_level as u32,
            1,
            &img.format_name,
            &img.rgba,
        ));
    }
    Err(format!(
        "texture {key} unresolved in embedded/sibling dictionaries and TTPF pools: {}",
        errors.join("; ")
    ))
}
pub fn inspect_model(
    state: &StudioState,
    cache: &TtpfCache,
    session: &RpfSession,
    chain: &[String],
    entry_index: usize,
) -> Result<ModelDetailDto, String> {
    let (archive, entry, bytes, ext, file) = v3::read_entry(session, chain, entry_index)?;
    let ds = v3::decode_drawables(&bytes, entry.virt)?;
    let mut detail = v3::detail_of(
        &file,
        &ext,
        &v3::archive_label(chain),
        entry.size,
        &bytes,
        entry.virt,
        &ds,
    );
    ensure_index(state, cache, &session.game)?;
    let mut local = embedded(session.exe.platform, &bytes, entry.virt);
    let siblings = siblings(session, &archive, &file);
    detail.sibling_ztd = siblings.first().map(|(_, n)| n.clone());
    for (i, _) in siblings {
        let e = &archive.entries[i];
        if let Ok(b) = archive.read(&session.exe, e) {
            if let Ok(ts) = texture::dictionary(session.exe.platform, &b, e.virt as usize) {
                local.extend(ts);
            }
        }
    }
    let index = state.model_textures.lock().map_err(|e| e.to_string())?;
    for sub in &mut detail.submeshes {
        if let Some(key) = &sub.texture_hash {
            let keys = texture_keys(key);
            let t = local.iter().find(|t| matches_texture(t, key, &keys));
            if let Some(t) = t {
                sub.texture_name = Some(t.name.clone());
            }
            sub.has_resolved_texture =
                t.is_some() || keys.iter().any(|k| index.keys.contains_key(k));
        }
    }
    Ok(detail)
}
#[tauri::command]
pub fn studio_load_model_texture_vimg1(
    archive_chain: Vec<String>,
    entry_index: usize,
    texture_key: String,
    state: tauri::State<'_, StudioState>,
    cache: tauri::State<'_, TtpfCache>,
) -> Result<tauri::ipc::Response, String> {
    let game = v3::game_from(&state)?;
    let session = v3::session(&state, &game)?;
    load_texture(
        &state,
        &cache,
        &session,
        &archive_chain,
        entry_index,
        &texture_key,
    )
    .map(tauri::ipc::Response::new)
}

const XML_NAMES: &[&str] = &[
    "CMapData",
    "CEntityDef",
    "entities",
    "archetypeName",
    "position",
    "rotation",
    "scale",
    "scaleXY",
    "scaleZ",
    "lodDist",
    "name",
];
pub fn xml_name(hash: u32) -> Option<String> {
    XML_NAMES
        .iter()
        .find(|s| vise_hash::joaat32_bytes(s.as_bytes()) == hash)
        .map(|s| (*s).to_string())
}
fn named(n: roxmltree::Node, name: &str) -> bool {
    n.tag_name().name().eq_ignore_ascii_case(name)
        || n.tag_name()
            .name()
            .eq_ignore_ascii_case(&format!("_0x{:08x}", vise_hash::joaat32_bytes(name.as_bytes())))
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    index: usize,
    archetype: String,
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
    lod_dist: f32,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZmapPlacementsDto {
    name: String,
    total: usize,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    entities: Vec<Placement>,
}
fn number(n: roxmltree::Node, default: f32) -> Result<f32, String> {
    let Some(v) = n
        .attribute("value")
        .or_else(|| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(default);
    };
    v.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("invalid finite number {v:?}"))
}
fn vector<const N: usize>(n: roxmltree::Node, default: [f32; N]) -> Result<[f32; N], String> {
    let mut out = default;
    let values: Vec<_> = n
        .text()
        .unwrap_or("")
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    for (i, axis) in ["x", "y", "z", "w"].iter().take(N).enumerate() {
        if let Some(v) = n.attribute(*axis).or_else(|| values.get(i).copied()) {
            out[i] = v
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| format!("invalid vector component {v:?}"))?;
        }
    }
    Ok(out)
}
pub fn parse_placements(name: &str, xml: &str) -> Result<ZmapPlacementsDto, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let mut entities = Vec::new();
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for n in doc.descendants().filter(|n| n.is_element()) {
        let ty = n.attribute("type").unwrap_or("");
        if !named(n, "CEntityDef")
            && !ty.eq_ignore_ascii_case("CEntityDef")
            && !ty.eq_ignore_ascii_case(&format!("_0x{:08x}", vise_hash::joaat32_bytes(b"CEntityDef")))
        {
            continue;
        }
        let child = |key| n.children().find(|c| c.is_element() && named(*c, key));
        let archetype = child("archetypeName")
            .map(|c| {
                c.attribute("value")
                    .or_else(|| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        if archetype.is_empty() {
            return Err("CEntityDef missing archetypeName".into());
        }
        let position = child("position")
            .map(|n| vector(n, [0.; 3]))
            .transpose()?
            .ok_or("CEntityDef missing position")?;
        let rotation = child("rotation")
            .map(|n| vector(n, [0., 0., 0., 1.]))
            .transpose()?
            .unwrap_or([0., 0., 0., 1.]);
        let xy = child("scaleXY")
            .map(|n| number(n, 1.))
            .transpose()?
            .unwrap_or(1.);
        let z = child("scaleZ")
            .map(|n| number(n, 1.))
            .transpose()?
            .unwrap_or(1.);
        let scale = child("scale")
            .map(|n| vector(n, [xy, xy, z]))
            .transpose()?
            .unwrap_or([xy, xy, z]);
        let lod_dist = child("lodDist")
            .map(|n| number(n, 0.))
            .transpose()?
            .unwrap_or(0.);
        for k in 0..3 {
            min[k] = min[k].min(position[k]);
            max[k] = max[k].max(position[k]);
        }
        entities.push(Placement {
            index: entities.len(),
            archetype,
            position,
            rotation,
            scale,
            lod_dist,
        });
    }
    if entities.is_empty() {
        min = [0.; 3];
        max = [0.; 3];
    }
    Ok(ZmapPlacementsDto {
        name: name.into(),
        total: entities.len(),
        bounds_min: min,
        bounds_max: max,
        entities,
    })
}
pub fn placements(
    session: &RpfSession,
    chain: &[String],
    index: usize,
) -> Result<ZmapPlacementsDto, String> {
    let (_, entry, bytes, ext, name) = v3::read_entry(session, chain, index)?;
    if ext != "zmap" {
        return Err(format!("{name} is not a zmap"));
    }
    let xml = v3::document_of(&name, &ext, &bytes, entry.virt)?.text;
    parse_placements(&name, &xml)
}
#[tauri::command]
pub fn studio_parse_zmap_entities(
    archive_chain: Vec<String>,
    entry_index: usize,
    state: tauri::State<'_, StudioState>,
) -> Result<ZmapPlacementsDto, String> {
    let game = v3::game_from(&state)?;
    let session = v3::session(&state, &game)?;
    placements(&session, &archive_chain, entry_index)
}

pub fn append_real_tests(
    lines: &mut Vec<String>,
    state: &StudioState,
    session: &RpfSession,
) -> Result<(), String> {
    let page = v3::index_models(state, &session.game, Some("all"), None, 0, 500, Some(true))?;
    lines.push(format!(
        "v4 categoryCounts={} hideLodVariants=true",
        serde_json::to_string(&page.category_counts).map_err(|e| e.to_string())?
    ));
    let models = v3::index_models(
        state,
        &session.game,
        Some("vehicles"),
        None,
        0,
        500,
        Some(true),
    )?;
    if models.items.iter().any(|m| is_lod_variant(&m.name)) {
        return Err("LOD variant escaped filtering".into());
    }
    let cache = TtpfCache::new();
    let mut found = false;
    let mut last = String::new();
    let mut items = models.items;
    items.sort_by_key(|m| !m.name.contains("devanity"));
    for m in items.iter().take(80) {
        eprintln!("self-test: inspecting {}", m.name);
        let detail = match inspect_model(state, &cache, session, &m.archive_chain, m.entry_index) {
            Ok(d) => d,
            Err(e) => {
                last = e;
                continue;
            }
        };
        if detail.submeshes.len() <= 1 || detail.bones.is_empty() {
            continue;
        }
        for sub in &detail.submeshes {
            let Some(key) = sub.texture_hash.as_ref() else {
                continue;
            };
            match load_texture(state, &cache, session, &m.archive_chain, m.entry_index, key) {
                Ok(v) => {
                    let read = |o| u32::from_le_bytes(v[o..o + 4].try_into().unwrap());
                    let (w, h, len) = (read(8), read(12), read(24) as usize);
                    let rgba = v.len() - 28 - len;
                    if &v[..4] != b"VIMG"
                        || w == 0
                        || h == 0
                        || w.max(h) > 1024
                        || rgba != w as usize * h as usize * 4
                    {
                        return Err("invalid real model VIMG".into());
                    }
                    let (_, entry, bytes, _, file) =
                        v3::read_entry(session, &m.archive_chain, m.entry_index)?;
                    let ds = v3::decode_drawables(&bytes, entry.virt)?;
                    let mesh = v3::mesh_from_drawables(&file, &ds)?;
                    let blob = mesh
                        .to_vmesh1_bytes_with_submeshes(&submesh_ranges(&ds))
                        .map_err(|e| e.to_string())?;
                    let (back, ranges) =
                        vise_studio_api::MeshBuffers::from_vmesh1_bytes_with_submeshes(&blob)
                            .map_err(|e| e.to_string())?;
                    if ranges.len() != detail.submeshes.len() || back.uvs.is_empty() {
                        return Err("submesh/UV alignment failed".into());
                    }
                    lines.push(format!("v4 studio_inspect_rpf_model {} submeshes={} bones={} uvVertices={} siblingZtd={:?}", m.name, detail.submeshes.len(), detail.bones.len(), back.uvs.len(), detail.sibling_ztd));
                    lines.push(format!("v4 studio_load_model_texture_vimg1 key={key} name={:?} width={w} height={h} rgba={rgba}", sub.texture_name));
                    let index = state.model_textures.lock().map_err(|e| e.to_string())?;
                    let key = texture_keys(key).into_iter().find(|k| index.keys.contains_key(k))
                        .or_else(|| index.keys.keys().next().copied()).ok_or("empty texture key index")?;
                    let start = std::time::Instant::now();
                    for _ in 0..100_000 {
                        std::hint::black_box(index.keys.get(&std::hint::black_box(key)));
                    }
                    lines.push(format!(
                        "v4 texture index pools={} keys={} lookupMeanNs={}",
                        index.indexed.len(),
                        index.keys.len(),
                        start.elapsed().as_nanos() / 100_000
                    ));
                    found = true;
                    break;
                }
                Err(e) => last = e,
            }
        }
        if found {
            break;
        }
    }
    if !found {
        return Err(format!("no textured vehicle decoded: {last}"));
    }
    eprintln!("self-test: scanning levels.rpf placements");
    let root = session.game.join("levels.rpf");
    if root.is_file() {
        let mut todo = vec![vec![root.display().to_string()]];
        let mut found = false;
        let mut candidates = 0;
        while let Some(chain) = todo.pop() {
            let tree = match v3::tree(session, &chain, None, None) {
                Ok(t) => t,
                Err(_) => continue,
            };
            for e in &tree.entries {
                if e.ext != "zmap" {
                    continue;
                }
                candidates += 1;
                eprintln!("self-test: zmap {}", e.name);
                match placements(session, &chain, e.entry_index) {
                    Ok(p) if p.total > 0 => {
                        lines.push(format!("v4 studio_parse_zmap_entities {} entities={} boundsMin={:?} boundsMax={:?}", p.name, p.total, p.bounds_min, p.bounds_max));
                        // Exercise actual binary compilation and readback using this resource's schema.
                        let (_, ent, bytes, ext, name) =
                            v3::read_entry(session, &chain, e.entry_index)?;
                        if bytes.get(0x10..0x14) == Some(b"0DRP") {
                            let xml = v3::document_of(&name, &ext, &bytes, ent.virt)?.text;
                            let stage = v3::stage_xml(session, &chain, e.entry_index, &xml)?;
                            let virt = stage.rebuild.as_ref().unwrap().virt;
                            let xml = pso::to_xml(&stage.bytes, virt, &Dict(&xml_name))
                                .map_err(|e| format!("{e:#}"))?
                                .ok_or("staged PSO missing XML")?;
                            let back = parse_placements(&name, &xml)?;
                            if back.total != p.total {
                                return Err("PSO placement writeback mismatch".into());
                            }
                            lines.push(format!(
                                "v4 PSO binary writeback {} bytes={} entities={} OK",
                                name,
                                stage.bytes.len(),
                                back.total
                            ));
                        }
                        found = true;
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => last = e,
                }
            }
            if found {
                break;
            }
            if chain.len() < 8 {
                for e in tree.entries.iter().rev().filter(|e| e.is_archive) {
                    let mut child = chain.clone();
                    child.push(format!("#{}", e.entry_index));
                    todo.push(child);
                }
            }
        }
        if !found && candidates > 0 {
            return Err(format!(
                "{candidates} zmaps found but no placements parsed: {last}"
            ));
        }
        if !found {
            lines.push("v4 studio_parse_zmap_entities skipped (no zmap in levels.rpf)".into());
        }
    } else {
        lines.push("v4 studio_parse_zmap_entities skipped (levels.rpf missing)".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn placements_accept_attributes_and_pso_text_and_hashes() {
        let xml = r#"<CMapData><entities><Item type="CEntityDef"><archetypeName>prop_palm_01a</archetypeName><position x="12.4" y="-44.2" z="5.1"/><rotation>0 0 0.38 0.92</rotation><scaleXY>2</scaleXY><scaleZ value="3"/><lodDist>150</lodDist></Item></entities></CMapData>"#;
        let p = parse_placements("map.zmap", xml).unwrap();
        assert_eq!(p.total, 1);
        assert_eq!(p.entities[0].scale, [2., 2., 3.]);
        assert_eq!(p.entities[0].rotation, [0., 0., 0.38, 0.92]);
        assert_eq!(p.bounds_min, [12.4, -44.2, 5.1]);
        let hashed = XML_NAMES.iter().fold(xml.to_string(), |s, name| {
            s.replace(name, &format!("_0x{:08X}", vise_hash::joaat32_bytes(name.as_bytes())))
        });
        assert_eq!(parse_placements("map.zmap", &hashed).unwrap().total, 1);
        assert!(parse_placements("bad.zmap", &xml.replace("12.4", "NaN")).is_err());
    }
    #[test]
    fn lod_filter_handles_numbered_suffixes_without_hiding_base_names() {
        for name in [
            "prop_mid.zdr",
            "prop_low.zdr",
            "block_batchlod12.zdd",
            "palm_slod2.zdr",
            "ped+lo.zdd",
        ] {
            assert!(is_lod_variant(name), "{name}");
        }
        for name in ["devanity.zft", "devanity_hi.zft", "ped+hi.zdd", "prop_highway.zdr", "prop_lodestone.zdr"] {
            assert!(!is_lod_variant(name), "{name}");
        }
    }
    #[test]
    fn geometry_ranges_and_details_have_identical_draw_order() {
        let geo = |shader| model::Geometry {
            positions: vec![[0.; 3], [1.; 3], [2.; 3]],
            uvs: Some(vec![[0.; 2], [1.; 2], [0.5; 2]]),
            more_uvs: vec![],
            normals: vec![],
            indices: vec![0, 1, 2],
            shader,
            joints: vec![],
            weights: vec![],
        };
        let ds = vec![Drawable {
            name: "body".into(),
            geometries: vec![geo(0), geo(1)],
            diffuse: vec![Some(0x1234), Some(0x5678)],
            bump: vec![],
            bones: vec![],
        }];
        let mesh = v3::mesh_from_drawables("car", &ds).unwrap();
        let ranges = submesh_ranges(&ds);
        let details = submesh_details(&ds, &[], 0);
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[1].index_start, 3);
        assert_eq!(mesh.indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(mesh.uvs.len(), 6);
        for (i, (range, detail)) in ranges.iter().zip(details).enumerate() {
            assert_eq!(i, detail.index);
            assert_eq!(range.name, detail.name);
            assert_eq!(range.material, detail.texture_hash.unwrap());
        }
    }
}
