//! Tauri command surface. Every handler is also callable from `--self-test`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::State;
use vise_drawable::{inspect_drawable, make_calibration_prop_mesh, parse_obj_to_mesh};
use vise_gltf::{export_glb as write_glb, import_glb as read_glb};
use vise_hash::{format_hash32, hash64_ascii_lower, joaat32, murmur3_x64_128_low64};
use vise_meta::{
    detect_magic, diff_meta_trees, hex_preview, inspect_zbn, inspect_zmap, inspect_ztyp,
    psin_to_meta_tree, rbf0_to_meta_tree, vpatch_to_json, VpatchDocument,
};
use vise_project::{
    TimeCyclePreset, WeaponTuningPreset, PackageRequest, GAME_BUILD as PACK_BUILD,
};
use vise_push::{
    check_conflicts, detect_runners, eval_luau, health, perf, poll_blender_bridge, push_loose_file,
    reload, screenshot_png,
};
use vise_rsc8::{pack_uncompressed, unpack_loose};
use vise_rpf9::{carve_magics, parse_header as parse_rpf9};
use vise_studio_api::{
    AssetEntry, AssetKind, ConflictStatus, ImageRgba, MeshBuffers, MetaNode, SupportBadge,
};
use vise_ttpf::{
    decode_dgtex_to_rgba, inspect as inspect_ttpf, read_dgtex, rgba_to_dgtex, ACTION_REPLACE,
    BC1_UNORM, BC3_UNORM, BC5_UNORM, BC7_UNORM,
};

use crate::state::{lock_err, StudioState, APP_NAME, APP_VERSION, GAME_BUILD};

fn e<T: ToString>(err: T) -> String {
    err.to_string()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub name: String,
    pub version: String,
    pub game_build: String,
    pub runners: Vec<vise_studio_api::RunnerInstallDto>,
    pub project: vise_studio_api::StudioProjectDto,
    pub scene: vise_studio_api::SceneNodeDto,
    pub calibration: Vec<String>,
}

#[tauri::command]
pub fn studio_bootstrap(state: State<'_, StudioState>) -> Result<Bootstrap, String> {
    let project = if let Some(open) = state.project.lock().map_err(lock_err)?.as_ref() {
        open.dto().clone()
    } else {
        state.project_hint.lock().map_err(lock_err)?.clone()
    };
    if let Some(runner) = state.runner.lock().map_err(lock_err)?.as_ref() {
        // remembered so Push Live can default to the last runner the shell opened
        let _ = runner;
    }
    let scene = state.scene.lock().map_err(lock_err)?.clone();
    Ok(Bootstrap {
        name: APP_NAME.into(),
        version: APP_VERSION.into(),
        game_build: GAME_BUILD.into(),
        runners: detect_runners(),
        project,
        scene,
        calibration: vec!["cube".into(), "pillar".into(), "vehicle_proxy".into()],
    })
}

#[tauri::command(rename = "detect_runners")]
pub fn detect_runners_cmd() -> Vec<vise_studio_api::RunnerInstallDto> {
    detect_runners()
}

#[tauri::command]
pub fn browse_folder(path: String, game_dir: Option<String>) -> Result<Vec<AssetEntry>, String> {
    let root = PathBuf::from(&path);
    if !root.is_dir() {
        return Err(format!("not a folder: {path}"));
    }
    let mut out = Vec::new();
    scan_dir(&root, &root, 0, &mut out)?;
    if let Some(game) = game_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let game_root = PathBuf::from(game);
        if game_root.is_dir() && game_root != root {
            let mut game_files = Vec::new();
            scan_dir(&game_root, &game_root, 0, &mut game_files)?;
            for mut entry in game_files {
                let lower = entry.name.to_ascii_lowercase();
                if !(lower.ends_with(".ttpf")
                    || lower.ends_with(".rpf")
                    || lower.ends_with(".glb")
                    || lower.ends_with(".obj"))
                {
                    continue;
                }
                entry.path = game_root
                    .join(entry.path.replace('/', std::path::MAIN_SEPARATOR_STR))
                    .display()
                    .to_string();
                out.push(entry);
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[tauri::command]
pub fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Open folder")
        .pick_folder()
        .map(|path| path.display().to_string())
}

fn scan_dir(root: &Path, dir: &Path, depth: usize, out: &mut Vec<AssetEntry>) -> Result<(), String> {
    if depth > 8 || out.len() >= 4000 {
        return Ok(());
    }
    let rd = fs::read_dir(dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    for entry in rd.flatten() {
        if out.len() >= 4000 {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" || name == "target" {
            continue;
        }
        if path.is_dir() {
            scan_dir(root, &path, depth + 1, out)?;
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let head = read_prefix(&path, 16);
        let kind = classify(&name, &head);
        let stem_owned = Path::new(&name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&name)
            .to_string();
        let stem = stem_owned.as_str();
        let conflict = runner_root_of(&path)
            .map(|runner| check_conflicts(&runner, stem))
            .unwrap_or(ConflictStatus::Clean);
        out.push(AssetEntry {
            path: rel,
            name,
            kind,
            size: meta.len(),
            support: badges_for(kind),
            archive: None,
            joaat: Some(joaat32(stem)),
            conflict,
        });
    }
    Ok(())
}

fn runner_root_of(file: &Path) -> Option<PathBuf> {
    let mut cur = file.parent();
    while let Some(dir) = cur {
        if dir.join("mods").is_dir() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn read_prefix(path: &Path, n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    if let Ok(file) = fs::File::open(path) {
        use std::io::Read;
        let mut file = file;
        let _ = file.read(&mut buf);
    }
    buf
}

pub fn classify(name: &str, head: &[u8]) -> AssetKind {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if head.starts_with(b"9FPR") || head.starts_with(b"RPF9") || ext == "rpf" {
        return AssetKind::Rpf9;
    }
    if head.starts_with(b"PSIN") || ext == "psin" {
        return AssetKind::Psin;
    }
    if head.starts_with(b"RBF0") || ext == "rbf" {
        return AssetKind::Rbf0;
    }
    if head.starts_with(b"MoVE") || ext == "mrf" {
        return AssetKind::Mrf;
    }
    if head.starts_with(b"RDS5") || ext == "ttpf" {
        return AssetKind::Ttpf;
    }
    if head.starts_with(b"DGTX") || ext == "dgtex" {
        return AssetKind::Dgtex;
    }
    if head.starts_with(b"glTF") || ext == "glb" {
        return AssetKind::Glb;
    }
    match ext.as_str() {
        "zdr" => AssetKind::Zdr,
        "zdd" => AssetKind::Zdd,
        "zft" => AssetKind::Zft,
        "ztd" => AssetKind::Ztd,
        "zcd" => AssetKind::Zcd,
        "ztyp" => AssetKind::Ztyp,
        "zmap" => AssetKind::Zmap,
        "zbn" => AssetKind::Zbn,
        "json" => AssetKind::Json,
        "luau" | "lua" => AssetKind::Luau,
        _ => AssetKind::Other,
    }
}

fn badges_for(kind: AssetKind) -> Vec<SupportBadge> {
    match kind {
        AssetKind::Glb => vec![SupportBadge::View, SupportBadge::Live],
        AssetKind::Zdr | AssetKind::Zdd | AssetKind::Zft | AssetKind::Ztd | AssetKind::Zcd
        | AssetKind::Zmap | AssetKind::Psin | AssetKind::Rbf0 | AssetKind::Ttpf
        | AssetKind::Dgtex | AssetKind::Mrf => vec![SupportBadge::View],
        AssetKind::Ztyp => vec![SupportBadge::Donor, SupportBadge::Mount],
        AssetKind::Zbn => vec![SupportBadge::Mount, SupportBadge::Gap],
        AssetKind::Rpf9 => vec![SupportBadge::View, SupportBadge::Gap],
        AssetKind::Json | AssetKind::Luau => vec![SupportBadge::Mount],
        AssetKind::Other => vec![SupportBadge::Gap],
    }
}

#[tauri::command]
pub fn inspect_asset(path: String) -> Result<Value, String> {
    let bytes = fs::read(&path).map_err(|err| format!("{path}: {err}"))?;
    Ok(inspect_bytes(&path, &bytes))
}

pub fn inspect_bytes(path: &str, bytes: &[u8]) -> Value {
    let name = Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    let kind = classify(name, bytes);
    let magic = detect_magic(bytes).map(|m| m.as_str());
    let mut report = json!({
        "path": path,
        "name": name,
        "kind": kind,
        "size": bytes.len(),
        "magic": magic,
        "joaat": joaat32(Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name)),
        "hash64": hash64_ascii_lower(name),
        "hexPreview": hex_preview(bytes),
        "support": badges_for(kind),
    });
    let detail = match kind {
        AssetKind::Rpf9 => parse_rpf9(bytes).map(|h| {
            let chunks = carve_magics(bytes, 64);
            json!({ "header": h, "chunks": chunks })
        }),
        AssetKind::Zdr | AssetKind::Zdd | AssetKind::Zft => {
            inspect_drawable(bytes, name).map(|d| json!({
                "summary": d.summary,
                "versionNibble": d.version_nibble,
                "aabbMin": d.aabb_min,
                "aabbMax": d.aabb_max,
                "support": d.support,
                "materials": d.materials.iter().map(|m| json!({"index": m.index, "shader": m.shader})).collect::<Vec<_>>(),
            }))
        }
        AssetKind::Zcd => vise_clip::inspect_zcd(bytes, name).map(|c| json!({
            "summary": c.summary,
            "clipCount": c.clip_count,
            "trackCount": c.track_count,
            "boneIds": c.bone_ids,
            "support": c.support,
        })),
        AssetKind::Mrf => vise_clip::inspect_mrf(bytes, name).map(|g| json!(g)),
        AssetKind::Ttpf => inspect_ttpf(bytes).map(|t| json!({
            "entryCount": t.entry_count,
            "logicalEnd": t.logical_end,
            "flags": t.flags,
            "textures": t.textures.len(),
        })),
        AssetKind::Dgtex => read_dgtex(bytes).map(|f| json!({
            "action": f.action,
            "align": f.align,
            "key": f.key,
            "poolRel": f.pool_rel,
            "dataBytes": f.data.len(),
        })),
        AssetKind::Psin => psin_to_meta_tree(bytes).map(|(tree, info)| json!({
            "layout": info.layout,
            "platform": info.platform,
            "tree": tree,
        })),
        AssetKind::Rbf0 => rbf0_to_meta_tree(bytes).map(|(tree, info)| json!({
            "layout": info.layout,
            "version": info.version,
            "descriptors": info.descriptors,
            "tree": tree,
        })),
        AssetKind::Zmap => inspect_zmap(bytes).map(|z| json!({
            "magic": z.magic,
            "version": z.version,
            "entities": z.entities,
        })),
        AssetKind::Ztyp => inspect_ztyp(bytes).map(|z| json!({
            "tagOk": z.tag_ok,
            "structCount": z.struct_count,
            "enumCount": z.enum_count,
            "blockCount": z.block_count,
        })),
        AssetKind::Zbn => inspect_zbn(bytes).map(|z| json!({
            "magic": z.magic,
            "version": z.version,
            "boundType": z.bound_type,
            "aabbMin": z.aabb_min,
            "aabbMax": z.aabb_max,
            "mount": z.mount,
            "collisionEdit": z.collision_edit,
        })),
        _ => Err(vise_studio_api::StudioError::invalid_format(
            "no structured reader for this asset; hex preview is the honest view",
        )),
    };
    match detail {
        Ok(v) => report["detail"] = v,
        Err(err) => report["detailError"] = json!(err.to_string()),
    }
    report
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshRequest {
    pub kind: Option<String>,
    pub path: Option<String>,
    pub vmesh: Option<Vec<u8>>,
    pub obj_text: Option<String>,
}

#[tauri::command]
pub fn load_mesh_vmesh1(req: MeshRequest) -> Result<Vec<u8>, String> {
    mesh_from_request(&req)?.to_vmesh1_bytes().map_err(e)
}

#[tauri::command(rename = "export_glb")]
pub fn export_glb_cmd(req: MeshRequest) -> Result<Vec<u8>, String> {
    let mesh = mesh_from_request(&req)?;
    write_glb(&mesh).map_err(e)
}

#[tauri::command(rename = "import_glb")]
pub fn import_glb_cmd(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    let mesh = read_glb(&bytes).map_err(e)?;
    mesh.to_vmesh1_bytes().map_err(e)
}

fn mesh_from_request(req: &MeshRequest) -> Result<MeshBuffers, String> {
    if let Some(bytes) = &req.vmesh {
        return MeshBuffers::from_vmesh1_bytes(bytes).map_err(e);
    }
    if let Some(text) = &req.obj_text {
        return parse_obj_to_mesh(text, "obj").map_err(e);
    }
    if let Some(kind) = req.kind.as_deref() {
        if matches!(kind, "cube" | "pillar" | "vehicle_proxy") {
            let mesh = make_calibration_prop_mesh(kind);
            if mesh.positions.is_empty() {
                return Err(format!("unknown calibration prop '{kind}'"));
            }
            return Ok(mesh);
        }
    }
    if let Some(path) = &req.path {
        return mesh_from_path(path);
    }
    if let Some(kind) = &req.kind {
        return mesh_from_path(kind);
    }
    Err("mesh request needs kind, path, objText, or vmesh".into())
}

fn mesh_from_path(path: &str) -> Result<MeshBuffers, String> {
    let lower = path.to_ascii_lowercase();
    if matches!(lower.as_str(), "cube" | "pillar" | "vehicle_proxy") {
        return Ok(make_calibration_prop_mesh(path));
    }
    let bytes = fs::read(path).map_err(|err| format!("{path}: {err}"))?;
    if lower.ends_with(".obj") {
        let text = String::from_utf8_lossy(&bytes);
        let stem = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("obj");
        return parse_obj_to_mesh(&text, stem).map_err(e);
    }
    if lower.ends_with(".glb") || bytes.starts_with(b"glTF") {
        return read_glb(&bytes).map_err(e);
    }
    if bytes.starts_with(b"VMESH1") {
        return MeshBuffers::from_vmesh1_bytes(&bytes).map_err(e);
    }
    if lower.ends_with(".zdr") || lower.ends_with(".zdd") || lower.ends_with(".zft") || bytes.starts_with(b"RSC8") {
        let name = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("drawable");
        let info = inspect_drawable(&bytes, name).map_err(e)?;
        let (min, max) = match (info.aabb_min, info.aabb_max) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err("drawable has no extracted positions or bounds to mesh".into()),
        };
        return box_mesh(name, min, max);
    }
    Err(format!("cannot mesh '{path}'"))
}

fn box_mesh(name: &str, min: [f32; 3], max: [f32; 3]) -> Result<MeshBuffers, String> {
    let obj = format!(
        "o {name}\nv {} {} {}\nv {} {} {}\nv {} {} {}\nv {} {} {}\nv {} {} {}\nv {} {} {}\nv {} {} {}\nv {} {} {}\n\
         f 1 2 3 4\nf 5 6 7 8\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n",
        min[0], min[1], min[2],
        max[0], min[1], min[2],
        max[0], max[1], min[2],
        min[0], max[1], min[2],
        min[0], min[1], max[2],
        max[0], min[1], max[2],
        max[0], max[1], max[2],
        min[0], max[1], max[2],
    );
    parse_obj_to_mesh(&obj, name).map_err(e)
}

#[tauri::command]
pub fn load_texture_vimg1(path: String) -> Result<Vec<u8>, String> {
    let bytes = fs::read(&path).map_err(|err| format!("{path}: {err}"))?;
    texture_to_vimg(&path, &bytes)
}

fn texture_to_vimg(path: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".dgtex") || bytes.starts_with(b"DGTX") {
        return decode_dgtex_to_rgba(bytes)
            .and_then(|img| img.to_vimg1_bytes())
            .map_err(e);
    }
    if lower.ends_with(".ttpf") || bytes.starts_with(b"RDS5") {
        let info = inspect_ttpf(bytes).map_err(e)?;
        return Err(format!(
            "ttpf inspected ({} textures) — pick a .dgtex entry to decode",
            info.textures.len()
        ));
    }
    Err("texture must be .dgtex (or a .ttpf, which is inspected but not decoded as one image)".into())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeDgtexArgs {
    pub rgba: Option<Vec<u8>>,
    pub png: Option<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub pool_rel: String,
    pub key: Option<u64>,
    pub push_runner: Option<String>,
    pub push_rel: Option<String>,
}

#[tauri::command]
pub fn encode_dgtex(args: EncodeDgtexArgs) -> Result<Value, String> {
    let (rgba, width, height) = if let Some(png) = &args.png {
        decode_png(png)?
    } else {
        let rgba = args.rgba.clone().ok_or("encode_dgtex needs rgba or png")?;
        (rgba, args.width, args.height)
    };
    let format = match args.format.to_ascii_lowercase().as_str() {
        "bc7" => BC7_UNORM,
        "bc1" => BC1_UNORM,
        "bc3" => BC3_UNORM,
        "bc5" => BC5_UNORM,
        other => return Err(format!("unsupported texture format '{other}'")),
    };
    let dgtex = rgba_to_dgtex(
        &rgba,
        width,
        height,
        format,
        ACTION_REPLACE,
        args.key.unwrap_or(0),
        &args.pool_rel,
        2,
    )
    .map_err(e)?;
    let mut written = Vec::new();
    let mut skipped = Vec::new();
    let mut errors = Vec::new();
    if let (Some(runner), Some(rel)) = (&args.push_runner, &args.push_rel) {
        match push_checked(Path::new(runner), rel, &dgtex, false) {
            Ok(result) => {
                written = result.written;
                skipped = result.skipped;
                errors = result.errors;
            }
            Err(err) => errors.push(err),
        }
    }
    Ok(json!({
        "ok": errors.is_empty(),
        "bytes": dgtex.len(),
        "dgtex": dgtex,
        "written": written,
        "skipped": skipped,
        "errors": errors,
    }))
}

fn push_checked(
    runner: &Path,
    rel: &str,
    bytes: &[u8],
    live_loaded: bool,
) -> Result<vise_studio_api::PushResultDto, String> {
    let norm = rel.replace('\\', "/");
    if norm.to_ascii_lowercase().ends_with(".rpf") || norm.to_ascii_lowercase().contains(".rpf/") {
        return Err("refusing to push an .rpf archive".into());
    }
    push_loose_file(runner, &norm, bytes, live_loaded).map_err(e)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpatchArgs {
    pub base: MetaNode,
    pub edited: MetaNode,
    pub mod_name: String,
    pub target: String,
    pub priority: Option<i64>,
}

#[tauri::command]
pub fn diff_vpatch(args: VpatchArgs) -> Result<String, String> {
    let ops = diff_meta_trees(&args.base, &args.edited);
    vpatch_to_json(&VpatchDocument {
        mod_name: args.mod_name,
        priority: args.priority.unwrap_or(0),
        target: args.target,
        ops,
    })
    .map_err(e)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeCycleExport {
    pub id: String,
    pub vars: Vec<vise_studio_api::TimeCycleVarDto>,
    pub out_path: Option<String>,
}

#[tauri::command]
pub fn export_timecycle(args: TimeCycleExport) -> Result<String, String> {
    let mut preset = TimeCyclePreset::new(&args.id).map_err(e)?;
    for var in &args.vars {
        preset.set_var(&var.name, var.value).map_err(e)?;
    }
    let text = preset.to_json_string().map_err(e)?;
    if let Some(path) = &args.out_path {
        if let Some(parent) = Path::new(path).parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        fs::write(path, &text).map_err(|err| err.to_string())?;
    }
    Ok(text)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaponExport {
    pub id: String,
    pub weapon: String,
    pub fields: Vec<vise_studio_api::WeaponTuningDto>,
    pub out_path: Option<String>,
}

#[tauri::command]
pub fn export_weapon_tuning(args: WeaponExport) -> Result<String, String> {
    let mut preset = WeaponTuningPreset::new(&args.id, &args.weapon).map_err(e)?;
    for field in &args.fields {
        preset.set_field(&field.field, field.value as f64).map_err(e)?;
    }
    let text = preset.to_json_string().map_err(e)?;
    if let Some(path) = &args.out_path {
        if let Some(parent) = Path::new(path).parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        fs::write(path, &text).map_err(|err| err.to_string())?;
    }
    Ok(text)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageArgs {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub output: String,
    pub files: Vec<PackageFile>,
}

#[tauri::command]
pub fn package_mod(args: PackageArgs) -> Result<vise_studio_api::PackageResultDto, String> {
    let built = vise_project::packager::package(PackageRequest {
        id: args.id,
        name: args.name,
        version: args.version,
        author: args.author.unwrap_or_else(|| "vise-studio".into()),
        allow_executables: false,
        output: PathBuf::from(args.output),
        files: args.files.into_iter().map(|f| (f.path, f.bytes)).collect(),
    });
    if built.dto.ok {
        Ok(built.dto)
    } else {
        Err(built.dto.errors.join("; "))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushArgs {
    pub runner_root: String,
    pub rel_target: String,
    pub bytes: Vec<u8>,
    pub live_loaded: Option<bool>,
}

#[tauri::command]
pub fn push_live(args: PushArgs) -> Result<vise_studio_api::PushResultDto, String> {
    let live = args.live_loaded.unwrap_or(false);
    if live {
        return Ok(vise_studio_api::PushResultDto {
            ok: false,
            written: Vec::new(),
            skipped: vec![args.rel_target],
            errors: vec!["skipped_loaded".into()],
        });
    }
    push_checked(Path::new(&args.runner_root), &args.rel_target, &args.bytes, false)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeTarget {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub token: Option<String>,
}

fn bridge_parts(state: &StudioState, over: Option<&BridgeTarget>) -> Result<(String, u16, Option<String>), String> {
    let cfg = state.bridge.lock().map_err(lock_err)?;
    let host = over
        .and_then(|o| o.host.clone())
        .unwrap_or_else(|| cfg.host.clone());
    let port = over.and_then(|o| o.port).unwrap_or(cfg.port);
    let token = over
        .and_then(|o| o.token.clone())
        .or_else(|| cfg.token.clone());
    Ok((host, port, token))
}

#[tauri::command]
pub fn devbridge_health(
    state: State<'_, StudioState>,
    target: Option<BridgeTarget>,
) -> Result<vise_studio_api::DevBridgeHealthDto, String> {
    let (host, port, token) = bridge_parts(&state, target.as_ref())?;
    Ok(health(&host, port, token.as_deref()))
}

#[tauri::command]
pub fn devbridge_reload(state: State<'_, StudioState>, target: Option<BridgeTarget>) -> Result<String, String> {
    let (host, port, token) = bridge_parts(&state, target.as_ref())?;
    reload(&host, port, token.as_deref()).map_err(e)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalArgs {
    pub code: String,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub token: Option<String>,
}

#[tauri::command]
pub fn devbridge_eval(state: State<'_, StudioState>, args: EvalArgs) -> Result<String, String> {
    let (host, port, token) = bridge_parts(
        &state,
        Some(&BridgeTarget {
            host: args.host,
            port: args.port,
            token: args.token,
        }),
    )?;
    eval_luau(&host, port, token.as_deref(), &args.code).map_err(e)
}

#[tauri::command]
pub fn devbridge_perf(state: State<'_, StudioState>, target: Option<BridgeTarget>) -> Result<Value, String> {
    let (host, port, token) = bridge_parts(&state, target.as_ref())?;
    perf(&host, port, token.as_deref()).map_err(e)
}

#[tauri::command]
pub fn devbridge_screenshot(
    state: State<'_, StudioState>,
    target: Option<BridgeTarget>,
) -> Result<Vec<u8>, String> {
    let (host, port, token) = bridge_parts(&state, target.as_ref())?;
    screenshot_png(&host, port, token.as_deref()).map_err(e)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FkPoseArgs {
    pub bone_id: u32,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
    pub eval: Option<bool>,
}

#[tauri::command]
pub fn send_fk_pose(state: State<'_, StudioState>, args: FkPoseArgs) -> Result<Value, String> {
    let code = vise_clip::build_fk_pose_luau_checked(args.bone_id, args.pitch, args.yaw, args.roll).map_err(e)?;
    let mut eval_result = None;
    if args.eval.unwrap_or(false) {
        let (host, port, token) = bridge_parts(&state, None)?;
        eval_result = Some(eval_luau(&host, port, token.as_deref(), &code).map_err(e)?);
    }
    Ok(json!({ "code": code, "eval": eval_result }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlenderPollArgs {
    pub path: String,
    pub last_sha256: Option<String>,
}

#[tauri::command(rename = "poll_blender_bridge")]
pub fn poll_blender_bridge_cmd(
    state: State<'_, StudioState>,
    args: BlenderPollArgs,
) -> Result<Value, String> {
    let last = args
        .last_sha256
        .or(state.blender_sha.lock().map_err(lock_err)?.clone());
    let event = poll_blender_bridge(Path::new(&args.path), last.as_deref()).map_err(e)?;
    if let Some(ev) = &event {
        *state.blender_sha.lock().map_err(lock_err)? = Some(ev.sha256.clone());
        return Ok(json!({
            "schema": ev.schema,
            "assetId": ev.asset_id,
            "glbPath": ev.glb_path,
            "sha256": ev.sha256,
            "triangleCount": ev.triangle_count,
            "vertexCount": ev.vertex_count,
            "materialSlots": ev.material_slots,
            "lodHint": ev.lod_hint,
            "timestampUtc": ev.timestamp_utc,
            "coordinateSpace": ev.coordinate_space,
        }));
    }
    Ok(Value::Null)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HashQuery {
    pub query: String,
    pub limit: Option<usize>,
    pub names: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HashHit {
    pub joaat: u32,
    pub hex: String,
    pub name: String,
}

#[tauri::command]
pub fn hash_lookup(state: State<'_, StudioState>, args: HashQuery) -> Result<Value, String> {
    let mut dict = state.names.lock().map_err(lock_err)?;
    if let Some(names) = &args.names {
        for name in names {
            dict.insert_name(name);
        }
    }
    let hits: Vec<HashHit> = dict
        .search(&args.query, args.limit.unwrap_or(20))
        .into_iter()
        .map(|(hash, name)| HashHit {
            joaat: hash,
            hex: format_hash32(hash),
            name: name.to_string(),
        })
        .collect();
    Ok(json!({
        "query": args.query,
        "joaat32": joaat32(&args.query),
        "joaatHex": format_hash32(joaat32(&args.query)),
        "hash64": hash64_ascii_lower(&args.query),
        "murmur3": murmur3_x64_128_low64(&args.query),
        "matches": hits,
    }))
}

pub fn run_self_test() -> Result<String, String> {
    let mut lines = Vec::new();

    let mesh = make_calibration_prop_mesh("cube");
    let vmesh = mesh.to_vmesh1_bytes().map_err(e)?;
    if &vmesh[..6] != b"VMESH1" {
        return Err("calibration mesh did not encode VMESH1".into());
    }
    let back = MeshBuffers::from_vmesh1_bytes(&vmesh).map_err(e)?;
    if back.positions != mesh.positions {
        return Err("VMESH1 roundtrip dropped positions".into());
    }
    let glb = write_glb(&mesh).map_err(e)?;
    let imported = read_glb(&glb).map_err(e)?;
    if imported.positions != mesh.positions || imported.indices != mesh.indices {
        return Err("GLB roundtrip dropped calibration geometry".into());
    }
    lines.push(format!(
        "calibration cube VMESH1 ({} bytes) -> GLB ({} bytes) OK",
        vmesh.len(),
        glb.len()
    ));

    let w = 4u32;
    let h = 4u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for px in rgba.chunks_exact_mut(4) {
        px.copy_from_slice(&[180, 40, 90, 255]);
    }
    let dgtex = rgba_to_dgtex(
        &rgba,
        w,
        h,
        BC7_UNORM,
        ACTION_REPLACE,
        0x15,
        r"data\ttdb\ui\ttdb_ui.ttpf",
        2,
    )
    .map_err(e)?;
    let image = decode_dgtex_to_rgba(&dgtex).map_err(e)?;
    let vimg = image.to_vimg1_bytes().map_err(e)?;
    if &vimg[..5] != b"VIMG1" {
        return Err("VIMG1 magic missing".into());
    }
    let decoded = ImageRgba::from_vimg1_bytes(&vimg).map_err(e)?;
    if decoded.width != w || decoded.codec != "rgba8" {
        return Err("VIMG1 roundtrip mismatch".into());
    }
    lines.push(format!(
        "BC7 dgtex ({} bytes) -> VIMG1 ({} bytes) OK",
        dgtex.len(),
        vimg.len()
    ));

    let psin = synthetic_psin();
    let (tree, info) = psin_to_meta_tree(&psin).map_err(e)?;
    let mut edited = tree.clone();
    edited
        .attributes
        .insert("studio".into(), "self-test".into());
    let patch = vpatch_to_json(&VpatchDocument {
        mod_name: "studio.selftest".into(),
        priority: 1,
        target: "demo.meta".into(),
        ops: diff_meta_trees(&tree, &edited),
    })
    .map_err(e)?;
    if !patch.contains("vise.xml_patch.v1") || info.layout != "LSCH" {
        return Err("PSIN / vpatch smoke failed".into());
    }
    lines.push(format!("PSIN ({}) -> vpatch OK", info.layout));

    let mut rpf = vec![0u8; 0x40];
    rpf[0..4].copy_from_slice(b"9FPR");
    rpf[4..8].copy_from_slice(&0x40u32.to_le_bytes());
    rpf.extend_from_slice(b"PSIN");
    rpf.extend_from_slice(b"RSC8");
    let header = parse_rpf9(&rpf).map_err(e)?;
    let chunks = carve_magics(&rpf, 8);
    if header.encryption.is_empty() || chunks.iter().all(|c| c.name != "PSIN") {
        return Err("RPF9 carve missed PSIN".into());
    }
    lines.push(format!("RPF9 carve OK ({} chunks)", chunks.len()));

    let packed = pack_uncompressed(0x2F, b"system-page!!", b"gfx");
    let image = unpack_loose(&packed).map_err(e)?;
    if &image.system_bytes[..13] != b"system-page!!" || &image.graphics_bytes[..3] != b"gfx" {
        return Err("RSC8 roundtrip mismatch".into());
    }
    lines.push("RSC8 roundtrip OK".into());

    let out = std::env::temp_dir().join("vise-studio-selftest-mod.zip");
    let built = vise_project::packager::package(PackageRequest {
        id: "studio.selftest".into(),
        name: "Studio Self Test".into(),
        version: "0.1.0".into(),
        author: "vise-studio".into(),
        allow_executables: false,
        output: out.clone(),
        files: vec![("textures/calib.dgtex".into(), dgtex)],
    });
    if !built.dto.ok {
        return Err(format!("package failed: {}", built.dto.errors.join("; ")));
    }
    let zip = fs::read(&out).map_err(|err| err.to_string())?;
    if !zip.windows(4).any(|w| w == b"PK\x03\x04") {
        return Err("package is not a ZIP".into());
    }
    let text = String::from_utf8_lossy(&zip);
    if !text.contains("vise.mod.json") || !text.contains("vise.mod.v1") {
        return Err("vise.mod.json missing from package".into());
    }
    if PACK_BUILD != GAME_BUILD {
        return Err("packager game build drifted from studio pin".into());
    }
    lines.push(format!(
        "vise.mod.json ZIP OK ({} bytes, {})",
        zip.len(),
        out.display()
    ));
    let _ = fs::remove_file(&out);

    let runners = detect_runners();
    lines.push(format!("runners detected: {}", runners.len()));
    for runner in &runners {
        lines.push(format!(
            "  runner {} {} {}",
            runner.runner_id, runner.version, runner.path
        ));
    }

    lines.push("self-test OK".into());
    Ok(lines.join("\n"))
}

fn synthetic_psin() -> Vec<u8> {
    fn chunk(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let len = (8 + payload.len()) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(tag);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }
    let mut schema = vec![0u8; 0x10];
    schema[0..4].copy_from_slice(&0x1111_1111u32.to_le_bytes());
    schema[4..8].copy_from_slice(&8u32.to_le_bytes());
    schema.extend_from_slice(&42u32.to_le_bytes());
    schema.extend_from_slice(&0u32.to_le_bytes());
    let mut lsch = vec![0u8; 0x20];
    lsch[0..4].copy_from_slice(&0x1111_1111u32.to_le_bytes());
    lsch[0x18..0x1C].copy_from_slice(&8u32.to_le_bytes());
    lsch[0x1E..0x20].copy_from_slice(&1u16.to_le_bytes());
    let mut member = vec![0u8; 0x10];
    member[0..4].copy_from_slice(&0x2222_2222u32.to_le_bytes());
    member[8] = 0x15;
    lsch.extend_from_slice(&member);
    let mut lrsc = vec![0u8; 0x40];
    lrsc[0x38..0x3A].copy_from_slice(&1u16.to_le_bytes());
    lrsc[0x3C..0x3E].copy_from_slice(&1u16.to_le_bytes());
    let mut buf = Vec::new();
    buf.extend(chunk(b"PSIN", &schema));
    buf.extend(chunk(b"LSCH", &lsch));
    buf.extend(chunk(b"LENM", &[]));
    buf.extend(chunk(b"LSNS", &[]));
    buf.extend(chunk(b"LGID", &[]));
    buf.extend(chunk(b"LRSC", &lrsc));
    let mut chks = vec![0u8; 12];
    chks[8..12].copy_from_slice(&0x0000_00AAu32.to_be_bytes());
    buf.extend(chunk(b"CHKS", &chks));
    seal_chks(&mut buf);
    buf
}

fn seal_chks(buf: &mut [u8]) {
    let trailer = buf.len() - 20;
    let len = (buf.len() as u32).to_be_bytes();
    buf[trailer + 8..trailer + 12].copy_from_slice(&len);
    buf[trailer + 12..trailer + 16].copy_from_slice(&0u32.to_be_bytes());
    let sum = chks_hash(buf, trailer).to_be_bytes();
    buf[trailer + 12..trailer + 16].copy_from_slice(&sum);
}

fn chks_hash(data: &[u8], trailer: usize) -> u32 {
    const SEED: u32 = 0x3FAC_7125;
    let mut h = SEED;
    for (i, byte) in data.iter().copied().enumerate() {
        let add = if trailer + 8 <= i && i < trailer + 16 {
            0i32
        } else if byte < 128 {
            byte as i32
        } else {
            byte as i32 - 256
        };
        h = h.wrapping_add(add as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

fn decode_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 8 || &bytes[..8] != SIG {
        return Err("png signature mismatch".into());
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color = 0u8;
    let mut idat = Vec::new();
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let tag = &bytes[pos + 4..pos + 8];
        let start = pos + 8;
        let end = start + len;
        if end + 4 > bytes.len() {
            return Err("truncated png chunk".into());
        }
        let data = &bytes[start..end];
        if tag == b"IHDR" {
            if data.len() < 13 {
                return Err("truncated IHDR".into());
            }
            width = u32::from_be_bytes(data[0..4].try_into().unwrap());
            height = u32::from_be_bytes(data[4..8].try_into().unwrap());
            if data[8] != 8 || data[12] != 0 {
                return Err("only 8-bit non-interlaced PNG is accepted".into());
            }
            color = data[9];
            if color != 6 && color != 2 {
                return Err("png color type must be RGB or RGBA".into());
            }
        } else if tag == b"IDAT" {
            idat.extend_from_slice(data);
        } else if tag == b"IEND" {
            break;
        }
        pos = end + 4;
    }
    if width == 0 || height == 0 || idat.is_empty() {
        return Err("png missing IHDR or IDAT".into());
    }
    let raw = vise_inflate::inflate_zlib(&idat).map_err(e)?;
    let channels = if color == 6 { 4 } else { 3 };
    let stride = width as usize * channels;
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let mut prev = vec![0u8; stride];
    let mut src = 0usize;
    for y in 0..height as usize {
        if src >= raw.len() {
            return Err("png scanline truncated".into());
        }
        let filter = raw[src];
        src += 1;
        if src + stride > raw.len() {
            return Err("png scanline truncated".into());
        }
        let row = &raw[src..src + stride];
        src += stride;
        let mut cur = vec![0u8; stride];
        for x in 0..stride {
            let left = if x >= channels { cur[x - channels] } else { 0 };
            let up = prev[x];
            let ul = if x >= channels { prev[x - channels] } else { 0 };
            let v = row[x];
            cur[x] = match filter {
                0 => v,
                1 => v.wrapping_add(left),
                2 => v.wrapping_add(up),
                3 => v.wrapping_add(((u16::from(left) + u16::from(up)) / 2) as u8),
                4 => v.wrapping_add(paeth(left, up, ul)),
                _ => return Err(format!("png filter {filter} is not supported")),
            };
        }
        let dst = y * width as usize * 4;
        if channels == 4 {
            rgba[dst..dst + stride].copy_from_slice(&cur);
        } else {
            for x in 0..width as usize {
                rgba[dst + x * 4] = cur[x * 3];
                rgba[dst + x * 4 + 1] = cur[x * 3 + 1];
                rgba[dst + x * 4 + 2] = cur[x * 3 + 2];
                rgba[dst + x * 4 + 3] = 255;
            }
        }
        prev = cur;
    }
    Ok((rgba, width, height))
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i16::from(a);
    let b = i16::from(b);
    let c = i16::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}
