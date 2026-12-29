//! VISE Studio v3 RPF9 / model / meta / stage commands.
//! Keys come from the user's `game_scarlett_master.exe` at runtime.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use vicerpf_core::exe::Exe;
use vicerpf_core::names::Names;
use vicerpf_core::rpf::{Archive, Entry};
use vicerpf_core::write::{self, Change};
use vise_studio_api::MeshBuffers;
use vise_ttpf::{rgba_to_dgtex, ACTION_REPLACE};
use vise_vicerpf::model::{self, Drawable};
use vise_vicerpf::psin::{Dict, PsinContainer};
use vise_vicerpf::{modeledit, pso, rbf, texture};

use crate::commands::{self, ExportResult};
use crate::state::StudioState;

const GAME_HINT: &str = r"F:\gta6\GTA6.Xbox.v1.0.2.1-CYBERLEEK";
const MODEL_EXTS: &[&str] = &["zdr", "zdd", "zft"];

pub struct RpfSession {
    pub exe: Arc<Exe>,
    pub game: PathBuf,
}

#[derive(Clone)]
pub struct IndexedModel {
    pub name: String,
    pub ext: String,
    pub category: String,
    pub archive_label: String,
    pub archive_chain: Vec<String>,
    pub entry_index: usize,
    pub size: u64,
}

#[derive(Clone)]
pub struct StagedChange {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub target: String,
    pub source: String,
    pub size_bytes: u64,
    pub rel_path: String,
    pub bytes: Vec<u8>,
    pub rebuild: Option<RebuildJob>,
}

#[derive(Clone)]
pub struct RebuildJob {
    pub chain: Vec<String>,
    #[allow(dead_code)]
    pub entry_index: usize,
    pub name: u64,
    pub hash32: Option<u32>,
    pub ty: Option<u8>,
    pub virt: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeaturedModel {
    pub label: String,
    pub archive_chain: Vec<String>,
    pub entry_index: usize,
    pub name: String,
    pub ext: String,
    pub category: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtpfPoolDto {
    pub path: String,
    pub name: String,
    pub category: String,
    pub file_size: u64,
    pub texture_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RpfArchiveDto {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub entry_count: u32,
    pub category: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrumbDto {
    pub label: String,
    pub archive_chain: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RpfEntryDto {
    pub entry_index: usize,
    pub name: String,
    pub hash64: String,
    pub ext: String,
    pub kind: String,
    pub size: u64,
    pub is_archive: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RpfTreeResponse {
    pub archive_chain: Vec<String>,
    pub breadcrumbs: Vec<CrumbDto>,
    pub total: usize,
    pub entries: Vec<RpfEntryDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHitDto {
    pub name: String,
    pub ext: String,
    pub category: String,
    pub archive_label: String,
    pub archive_chain: Vec<String>,
    pub entry_index: usize,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryCounts {
    pub all: usize, pub vehicles: usize, pub peds: usize, pub props: usize, pub weapons: usize, pub world: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelIndexPage {
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub indexing: bool,
    pub category_counts: CategoryCounts,
    pub items: Vec<ModelHitDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDetailDto {
    pub name: String,
    pub ext: String,
    pub archive_label: String,
    pub size: u64,
    pub drawable_count: usize,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub bone_count: usize,
    pub submeshes: Vec<crate::v4::ModelSubmeshDto>,
    pub bones: Vec<crate::v4::BoneDto>,
    pub sibling_ztd: Option<String>,
    pub shaders: Vec<String>,
    pub texture_names: Vec<String>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZtdTextureDto {
    pub index: usize,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZtdInfoDto {
    pub name: String,
    pub count: usize,
    pub textures: Vec<ZtdTextureDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RpfDocumentDto {
    pub name: String,
    pub ext: String,
    pub format: String,
    pub size: u64,
    pub editable: bool,
    pub text: String,
    pub hex_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedChangeDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub target: String,
    pub source: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResultDto {
    pub mod_dir: String,
    pub files: usize,
    pub reload: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerModItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub file_count: usize,
    pub kind: String,
    pub path: String,
    pub has_manifest: bool,
}

#[derive(Clone)]
pub struct BootExtras {
    pub exe_found: bool,
    pub rpf_unlocked: bool,
    pub rpf_status: String,
    pub rpf_count: usize,
    pub ttpf_count: usize,
    pub featured_models: Vec<FeaturedModel>,
    pub ttpf_pools: Vec<TtpfPoolDto>,
    pub rpf_archives: Vec<RpfArchiveDto>,
}

pub fn game_dir_of(state: &StudioState) -> Option<PathBuf> {
    if let Ok(guard) = state.game_override.lock() {
        if let Some(path) = guard.clone() {
            if path.is_dir() {
                return Some(path);
            }
        }
    }
    None
}

pub fn set_game_dir(state: &StudioState, path: &Path) -> Result<(), String> {
    let canon = commands::canonical_path(path)?;
    if !canon.join("game_scarlett_master.exe").is_file() {
        return Err(format!("game_scarlett_master.exe is not in {}", canon.display()));
    }
    *state.game_override.lock().map_err(|e| e.to_string())? = Some(canon);
    *state.session.lock().map_err(|e| e.to_string())? = None;
    *state.model_index.lock().map_err(|e| e.to_string())? = None;
    Ok(())
}

pub fn session(state: &StudioState, game: &Path) -> Result<Arc<RpfSession>, String> {
    let mut slot = state.session.lock().map_err(|e| e.to_string())?;
    if let Some(existing) = slot.as_ref() {
        if existing.game == game {
            return Ok(Arc::clone(existing));
        }
    }
    let exe_path = game.join("game_scarlett_master.exe");
    let exe = Exe::load(&exe_path).map_err(|err| format!("loading {}: {err:#}", exe_path.display()))?;
    let built = Arc::new(RpfSession {
        exe: Arc::new(exe),
        game: game.to_path_buf(),
    });
    *slot = Some(Arc::clone(&built));
    Ok(built)
}

pub fn extras(state: &StudioState, game: Option<&Path>) -> BootExtras {
    let Some(game) = game else {
        return BootExtras {
            exe_found: false,
            rpf_unlocked: false,
            rpf_status: "No game folder".into(),
            rpf_count: 0,
            ttpf_count: 0,
            featured_models: Vec::new(),
            ttpf_pools: Vec::new(),
            rpf_archives: Vec::new(),
        };
    };
    let exe_path = game.join("game_scarlett_master.exe");
    let exe_found = exe_path.is_file();
    let opened = if exe_found { session(state, game).ok() } else { None };
    let rpf_unlocked = opened.is_some();
    let archives = list_rpfs(game);
    let mut rpf_archives = Vec::new();
    for path in &archives {
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let name = file_name(path);
        let entry_count = if size > 0 && size < 700_000_000 {
            opened
                .as_ref()
                .and_then(|s| Archive::open(&s.exe, path).ok())
                .map(|a| a.entries.len() as u32)
                .unwrap_or(0)
        } else {
            0
        };
        rpf_archives.push(RpfArchiveDto {
            path: path.display().to_string(),
            name: name.clone(),
            size,
            entry_count,
            category: rpf_category(&name),
        });
    }
    let pools = list_ttpf(game);
    let mut ttpf_pools = Vec::new();
    for path in pools {
        let file_size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let name = file_name(&path);
        let texture_count = vise_ttpf::TtpfPool::open(&path).map(|p| p.info().texture_count).unwrap_or(0);
        ttpf_pools.push(TtpfPoolDto {
            path: path.display().to_string(),
            name,
            category: ttpf_category(&path),
            file_size,
            texture_count,
        });
    }
    let featured_models = if opened.is_some() {
        index_models(state, game, Some("all"), None, 0, 1, None)
            .ok()
            .and_then(|_| state.model_index.lock().ok())
            .and_then(|guard| guard.as_ref().map(|all| featured_from(all)))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    BootExtras {
        exe_found,
        rpf_unlocked,
        rpf_status: if rpf_unlocked {
            "RPF9 Unlocked via game_scarlett_master.exe".into()
        } else if exe_found {
            "game_scarlett_master.exe found, unlock failed".into()
        } else {
            "game_scarlett_master.exe missing".into()
        },
        rpf_count: rpf_archives.len(),
        ttpf_count: ttpf_pools.len(),
        featured_models,
        ttpf_pools,
        rpf_archives,
    }
}

pub fn hint_game() -> Option<PathBuf> {
    let path = PathBuf::from(GAME_HINT);
    path.is_dir().then_some(path)
}

fn featured_from(all: &[IndexedModel]) -> Vec<FeaturedModel> {
    let mut out = Vec::new();
    for cat in ["vehicles", "weapons", "props", "peds"] {
        let mut n = 0;
        for m in all.iter().filter(|m| m.category == cat && !hex_name(&m.name)) {
            out.push(FeaturedModel {
                label: format!("{} / {}", m.archive_label, m.name),
                archive_chain: m.archive_chain.clone(),
                entry_index: m.entry_index,
                name: m.name.clone(),
                ext: m.ext.clone(),
                category: m.category.clone(),
                size: m.size,
            });
            n += 1;
            if n == 2 {
                break;
            }
        }
    }
    out
}

pub fn index_models(state: &StudioState, game: &Path, category: Option<&str>, query: Option<&str>, offset: usize, limit: usize, hide_lod_variants: Option<bool>) -> Result<ModelIndexPage, String> {
    let session = session(state, game)?;
    let mut cache = state.model_index.lock().map_err(|e| e.to_string())?;
    if cache.is_none() {
        *cache = Some(build_model_index(&session));
    }
    let all = cache.as_ref().cloned().unwrap_or_default();
    let cat = category.unwrap_or("all");
    let q = query.unwrap_or("").trim().to_ascii_lowercase();
    let all: Vec<_> = all.into_iter().filter(|m| !hide_lod_variants.unwrap_or(true) || !crate::v4::is_lod_variant(&m.name)).collect();
    let count = |cat: &str| all.iter().filter(|m| m.category == cat).count();
    let category_counts = CategoryCounts { all: all.len(), vehicles: count("vehicles"), peds: count("peds"), props: count("props"), weapons: count("weapons"), world: count("world") };
    let filtered: Vec<_> = all
        .into_iter()
        .filter(|m| cat == "all" || cat.is_empty() || m.category == cat)
        .filter(|m| q.is_empty() || m.name.to_ascii_lowercase().contains(&q) || m.archive_label.to_ascii_lowercase().contains(&q))
        .collect();
    let total = filtered.len();
    let limit = limit.clamp(1, 500);
    let items = filtered.into_iter().skip(offset).take(limit).map(hit_dto).collect();
    Ok(ModelIndexPage {
        total,
        offset,
        limit,
        indexing: false,
        category_counts,
        items,
    })
}

const PER_CATEGORY: usize = 2000;
const OPEN_PER_CATEGORY: usize = 12;

fn build_model_index(session: &RpfSession) -> Vec<IndexedModel> {
    let names = vise_vicerpf::nameset::bundled();
    let mut planned: Vec<PlannedArchive> = Vec::new();
    let (primary, extra) = model_roots(&session.game);
    discover_plans(session, names, &primary, &mut planned);
    let covered = ["vehicles", "weapons", "props", "peds", "world"]
        .iter()
        .all(|cat| planned.iter().any(|p| p.category == *cat));
    if !covered {
        discover_plans(session, names, &extra, &mut planned);
    }
    planned.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.root.cmp(&b.root)).then_with(|| a.child.cmp(&b.child)));
    let mut hits = Vec::new();
    for cat in ["vehicles", "weapons", "props", "peds", "world"] {
        let mine: Vec<&PlannedArchive> = planned.iter().filter(|p| p.category == cat).collect();
        let share = if mine.is_empty() {
            PER_CATEGORY
        } else {
            (PER_CATEGORY / mine.len().min(OPEN_PER_CATEGORY)).clamp(150, PER_CATEGORY)
        };
        let mut got = 0usize;
        let mut opened = 0usize;
        let mut held: Option<(PathBuf, Archive)> = None;
        for plan in mine {
            if got >= PER_CATEGORY || opened >= OPEN_PER_CATEGORY {
                break;
            }
            if held.as_ref().is_none_or(|(path, _)| path != &plan.root) {
                let Ok(archive) = Archive::open(&session.exe, &plan.root) else { continue };
                held = Some((plan.root.clone(), archive));
            }
            let Some((_, archive)) = held.as_ref() else { continue };
            let token = plan.child.clone();
            let Ok(index) = find_entry(&session.exe, names, archive, &token) else { continue };
            let Some(entry) = archive.entries.get(index) else { continue };
            let Ok(child) = archive.nested(&session.exe, entry, &token) else { continue };
            opened += 1;
            let chain = vec![plan.root.display().to_string(), token];
            let label = format!("{} / {}", plan.root_label, plan.child);
            let room = share.min(PER_CATEGORY - got);
            let before = hits.len();
            harvest_models(session, names, &child, &chain, &label, cat, room, &mut hits);
            got += hits.len() - before;
        }
    }
    hits
}

fn discover_plans(session: &RpfSession, names: &Names, roots: &[PathBuf], planned: &mut Vec<PlannedArchive>) {
    for root in roots {
        let Ok(archive) = Archive::open(&session.exe, root) else { continue };
        let root_label = file_name(root);
        for entry in &archive.entries {
            if entry.ty != Some(0) {
                continue;
            }
            let (stem, ext, file) = entry_names(&session.exe, names, entry);
            let tail = stem.rsplit(['\\', '/']).next().unwrap_or(&stem);
            let child = if ext.is_empty() {
                format!("{tail}.rpf")
            } else {
                file.rsplit(['\\', '/']).next().unwrap_or(&file).to_string()
            };
            let Some(category) = bucket_of(&child) else { continue };
            planned.push(PlannedArchive {
                root: root.clone(),
                root_label: root_label.clone(),
                child,
                category,
                rank: archive_rank(category, tail),
            });
        }
    }
}

struct PlannedArchive {
    root: PathBuf,
    root_label: String,
    child: String,
    category: &'static str,
    rank: u8,
}

fn model_roots(game: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut primary = Vec::new();
    for name in ["levels.rpf", "data.rpf", "packs.rpf"] {
        let path = game.join(name);
        if path.is_file() {
            primary.push(path);
        }
    }
    let mut extra = Vec::new();
    let pack = game.join("pack");
    if let Ok(rd) = fs::read_dir(&pack) {
        for entry in rd.flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let Ok(inner) = fs::read_dir(entry.path()) else { continue };
            for file in inner.flatten() {
                let path = file.path();
                let name = file_name(&path).to_ascii_lowercase();
                if name.ends_with(".rpf") && !name.contains("bvh") {
                    extra.push(path);
                }
            }
        }
    }
    (primary, extra)
}

fn bucket_of(file: &str) -> Option<&'static str> {
    let n = file.rsplit(['\\', '/']).next().unwrap_or(file).to_ascii_lowercase();
    if n.contains("bvh") || n.contains("metadata") || n.contains("bound") || n.contains("occl") || n.contains("motion") {
        return None;
    }
    if n.starts_with("vehicles_") {
        return Some("vehicles");
    }
    if n == "weapons.rpf" || n == "weaponsweeps.rpf" {
        return Some("weapons");
    }
    if n.starts_with("metaped") {
        return Some("peds");
    }
    if n.starts_with("am_") {
        return Some("props");
    }
    if n.starts_with("int_") || n.contains("_merged.rpf") || is_sector_tile(&n) {
        return Some("world");
    }
    None
}

fn is_sector_tile(name: &str) -> bool {
    let stem = name.trim_end_matches(".rpf");
    let mut parts = stem.split('_');
    let a = parts.next().unwrap_or("");
    let b = parts.next().unwrap_or("");
    if parts.next().is_some() || a.len() != 3 || b.len() != 3 {
        return false;
    }
    let a_b = a.as_bytes();
    let b_b = b.as_bytes();
    (a_b[0] == b'n' || a_b[0] == b's')
        && a_b[1].is_ascii_digit()
        && a_b[2].is_ascii_digit()
        && (b_b[0] == b'e' || b_b[0] == b'w')
        && b_b[1].is_ascii_digit()
        && b_b[2].is_ascii_digit()
}

fn archive_rank(category: &str, stem: &str) -> u8 {
    let n = stem.to_ascii_lowercase();
    match category {
        "vehicles" => {
            if n.contains("cars") {
                90
            } else if n.contains("bike") || n.contains("boat") || n.contains("plane") || n.contains("heli") || n.contains("air") {
                70
            } else {
                40
            }
        }
        "weapons" => {
            if n == "weapons" {
                90
            } else {
                50
            }
        }
        "props" => {
            if n.contains("furniture") || n.contains("ornament") {
                90
            } else if n.contains("fastfood") || n.contains("barrel") || n.contains("light") {
                60
            } else {
                30
            }
        }
        "peds" => {
            if n.contains("fragment") || n.contains("head") || n.contains("player") {
                90
            } else if n.contains("animal") || n.contains("cutscene") {
                70
            } else if n.contains("hand") {
                10
            } else {
                40
            }
        }
        "world" => {
            if n.starts_with("int_") {
                80
            } else if n.contains("merged") {
                70
            } else {
                40
            }
        }
        _ => 0,
    }
}

fn harvest_models(
    session: &RpfSession,
    names: &Names,
    archive: &Archive,
    chain: &[String],
    label: &str,
    category: &str,
    room: usize,
    out: &mut Vec<IndexedModel>,
) {
    if room == 0 {
        return;
    }
    let mut named = Vec::new();
    let mut hashed = Vec::new();
    for (index, entry) in archive.entries.iter().enumerate() {
        let (stem, ext, file) = entry_names(&session.exe, names, entry);
        if !MODEL_EXTS.contains(&ext.as_str()) {
            continue;
        }
        let hit = IndexedModel {
            category: category.to_string(),
            name: file,
            ext,
            archive_label: label.to_string(),
            archive_chain: chain.to_vec(),
            entry_index: index,
            size: entry.size,
        };
        if hex_name(&stem) {
            hashed.push(hit);
        } else {
            named.push(hit);
        }
    }
    named.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    hashed.sort_by(|a, b| a.name.cmp(&b.name));
    let mut left = room;
    for hit in named.into_iter().chain(hashed) {
        if left == 0 {
            break;
        }
        out.push(hit);
        left -= 1;
    }
}

fn hex_name(name: &str) -> bool {
    let tail = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let stem = tail.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(tail);
    let stem = stem.strip_prefix("0x").unwrap_or(stem);
    stem.len() >= 8 && stem.bytes().all(|b| b.is_ascii_hexdigit())
}

fn hit_dto(m: IndexedModel) -> ModelHitDto {
    ModelHitDto {
        name: m.name,
        ext: m.ext,
        category: m.category,
        archive_label: m.archive_label,
        archive_chain: m.archive_chain,
        entry_index: m.entry_index,
        size: m.size,
    }
}

pub fn open_chain(session: &RpfSession, chain: &[String]) -> Result<(Archive, Vec<String>), String> {
    if chain.is_empty() {
        return Err("archiveChain is empty".into());
    }
    let root = PathBuf::from(&chain[0]);
    let mut archive = Archive::open(&session.exe, &root).map_err(|e| format!("{e:#}"))?;
    let names = vise_vicerpf::nameset::bundled();
    let mut walked = vec![chain[0].clone()];
    for token in chain.iter().skip(1) {
        let index = find_entry(&session.exe, names, &archive, token)?;
        let entry = archive.entries.get(index).ok_or("entry missing")?;
        let (_, _, file) = entry_names(&session.exe, names, entry);
        archive = archive.nested(&session.exe, entry, &file).map_err(|e| format!("{e:#}"))?;
        walked.push(token.clone());
    }
    Ok((archive, walked))
}

fn find_entry(exe: &Exe, names: &Names, archive: &Archive, token: &str) -> Result<usize, String> {
    let token = token.trim();
    if let Some(rest) = token.strip_prefix('#') {
        let index: usize = rest.parse().map_err(|_| format!("bad index {token}"))?;
        if index >= archive.entries.len() {
            return Err(format!("entry {index} is outside {}", archive.entries.len()));
        }
        return Ok(index);
    }
    let bare = token.rsplit(['\\', '/']).next().unwrap_or(token);
    for (i, entry) in archive.entries.iter().enumerate() {
        let (stem, _, file) = entry_names(exe, names, entry);
        let stem_tail = stem.rsplit(['\\', '/']).next().unwrap_or(&stem);
        let file_tail = file.rsplit(['\\', '/']).next().unwrap_or(&file);
        let hex = format!("{:016x}", entry.name);
        if file.eq_ignore_ascii_case(bare)
            || stem.eq_ignore_ascii_case(bare)
            || file_tail.eq_ignore_ascii_case(bare)
            || stem_tail.eq_ignore_ascii_case(bare)
            || hex.eq_ignore_ascii_case(bare.trim_start_matches("0x"))
        {
            return Ok(i);
        }
    }
    Err(format!("no entry named {token}"))
}

pub fn tree(session: &RpfSession, chain: &[String], query: Option<&str>, filter_kind: Option<&str>) -> Result<RpfTreeResponse, String> {
    let (archive, walked) = open_chain(session, chain)?;
    let names = vise_vicerpf::nameset::bundled();
    let q = query.unwrap_or("").trim().to_ascii_lowercase();
    let kind_filter = filter_kind.unwrap_or("").trim().to_ascii_lowercase();
    let mut entries = Vec::new();
    for (index, entry) in archive.entries.iter().enumerate() {
        let (_, ext, file) = entry_names(&session.exe, names, entry);
        let is_archive = entry.ty == Some(0) && archive.is_archive(entry);
        let kind = if is_archive { "archive" } else { kind_of(&ext) };
        if !q.is_empty() && !file.to_ascii_lowercase().contains(&q) {
            continue;
        }
        if !kind_filter.is_empty() && kind_filter != "all" && kind != kind_filter {
            continue;
        }
        entries.push(RpfEntryDto {
            entry_index: index,
            name: file,
            hash64: format!("0x{:016x}", entry.name),
            ext,
            kind: kind.into(),
            size: entry.size,
            is_archive,
        });
    }
    let total = entries.len();
    let mut breadcrumbs = Vec::new();
    for i in 0..walked.len() {
        let label = walked[i].rsplit(['\\', '/']).next().unwrap_or(&walked[i]).to_string();
        breadcrumbs.push(CrumbDto {
            label,
            archive_chain: walked[..=i].to_vec(),
        });
    }
    Ok(RpfTreeResponse {
        archive_chain: walked,
        breadcrumbs,
        total,
        entries,
    })
}

pub fn read_entry(session: &RpfSession, chain: &[String], entry_index: usize) -> Result<(Archive, Entry, Vec<u8>, String, String), String> {
    let (archive, _) = open_chain(session, chain)?;
    let entry = archive.entries.get(entry_index).cloned().ok_or("entry index outside the archive")?;
    let names = vise_vicerpf::nameset::bundled();
    let (_, ext, file) = entry_names(&session.exe, names, &entry);
    let bytes = archive.read(&session.exe, &entry).map_err(|e| format!("{e:#}"))?;
    Ok((archive, entry, bytes, ext, file))
}

pub fn decode_drawables(bytes: &[u8], virt: u64) -> Result<Vec<Drawable>, String> {
    model::drawables(bytes, virt as usize).map_err(|e| format!("{e:#}"))
}

pub fn mesh_from_drawables(name: &str, ds: &[Drawable]) -> Result<MeshBuffers, String> {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    let mut joints = Vec::new();
    let mut weights = Vec::new();
    let mut want_n = false;
    let mut want_uv = false;
    let mut want_skin = false;
    for d in ds {
        for g in &d.geometries {
            if !g.normals.is_empty() {
                want_n = true;
            }
            if g.uvs.as_ref().is_some_and(|u| !u.is_empty()) {
                want_uv = true;
            }
            if !g.joints.is_empty() {
                want_skin = true;
            }
        }
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut any = false;
    for d in ds {
        for g in &d.geometries {
            let base = positions.len() as u32;
            for (i, p) in g.positions.iter().enumerate() {
                positions.push(*p);
                any = true;
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
                if want_n {
                    normals.push(g.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]));
                }
                if want_uv {
                    uvs.push(g.uvs.as_ref().and_then(|u| u.get(i)).copied().unwrap_or([0.0, 0.0]));
                }
                if want_skin {
                    let j = g.joints.get(i).copied().unwrap_or([0; 8]);
                    let w = g.weights.get(i).copied().unwrap_or([0; 8]);
                    joints.push([j[0], j[1], j[2], j[3]]);
                    weights.push([
                        w[0] as f32 / 255.0,
                        w[1] as f32 / 255.0,
                        w[2] as f32 / 255.0,
                        w[3] as f32 / 255.0,
                    ]);
                }
            }
            for index in &g.indices {
                indices.push(base + *index);
            }
        }
    }
    if !any {
        return Err(format!("{name} has no decoded vertices"));
    }
    Ok(MeshBuffers {
        name: name.into(),
        material: "gta6".into(),
        lod: 0,
        positions,
        normals,
        uvs,
        indices,
        joints,
        weights,
        aabb_min: min,
        aabb_max: max,
    })
}

pub fn detail_of(name: &str, ext: &str, label: &str, size: u64, bytes: &[u8], virt: u64, ds: &[Drawable]) -> ModelDetailDto {
    let mesh = mesh_from_drawables(name, ds).ok();
    let (vertex_count, triangle_count, bounds_min, bounds_max) = match &mesh {
        Some(m) => (m.positions.len(), m.indices.len() / 3, m.aabb_min, m.aabb_max),
        None => (0, 0, [0.0; 3], [0.0; 3]),
    };
    let bone_count = ds.iter().map(|d| d.bones.len()).sum();
    let mut shaders = Vec::new();
    if let Ok(groups) = model::shader_names(bytes, virt as usize) {
        for (i, group) in groups.iter().enumerate() {
            if group.is_empty() {
                shaders.push(format!("shader_{i}"));
            } else {
                shaders.push(group.iter().map(|h| format!("0x{h:08x}")).collect::<Vec<_>>().join(","));
            }
        }
    }
    let mut texture_names = Vec::new();
    for d in ds {
        for hash in d.diffuse.iter().chain(d.bump.iter()).flatten() {
            texture_names.push(format!("{hash:016x}"));
        }
    }
    texture_names.sort();
    texture_names.dedup();
    ModelDetailDto {
        name: name.into(),
        ext: ext.into(),
        archive_label: label.into(),
        size,
        drawable_count: ds.len(),
        vertex_count,
        triangle_count,
        bone_count,
        submeshes: crate::v4::submesh_details(ds, bytes, virt),
        bones: crate::v4::bone_details(ds),
        sibling_ztd: None,
        shaders,
        texture_names,
        bounds_min,
        bounds_max,
    }
}

pub fn document_of(name: &str, ext: &str, bytes: &[u8], virt: u64) -> Result<RpfDocumentDto, String> {
let dict = Dict(&crate::v4::xml_name);
    let (format, text, editable) = if bytes.starts_with(b"PSIN") {
        let parsed = PsinContainer::parse(bytes).map_err(|e| format!("{e:#}"))?;
        let xml = parsed.dom.as_ref().map(|dom| dom.to_xml(&dict)).unwrap_or_default();
        ("XML (PSIN)".to_string(), xml, true)
    } else if let Some(at) = bytes.windows(4).position(|w| w == rbf::MAGIC) {
        let xml = rbf::to_xml(&bytes[at..]).map_err(|e| format!("{e:#}"))?;
        ("XML (RBF0)".into(), xml, true)
    } else if let Ok(Some(xml)) = pso::to_xml(bytes, virt, &dict) {
        ("XML (PSO)".into(), xml, true)
    } else if let Some(text) = std::str::from_utf8(bytes).ok().filter(|s| s.trim_start().starts_with('<')) {
        ("XML (UTF-8)".into(), text.to_string(), true)
    } else if let Some(at) = bytes.windows(5).position(|w| w == b"<?xml" || w == b"<CHan" || w == b"<Item") {
        ("XML (embedded)".into(), String::from_utf8_lossy(&bytes[at..bytes.len().min(at + 4096)]).to_string(), false)
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        if text.chars().take(256).all(|c| c == '\n' || c == '\r' || c == '\t' || !c.is_control()) {
            ("UTF-8".into(), text.to_string(), false)
        } else {
            ("binary".into(), String::new(), false)
        }
    } else {
        ("binary".into(), String::new(), false)
    };
    let hex_len = bytes.len().min(2048);
    Ok(RpfDocumentDto {
        name: name.into(),
        ext: ext.into(),
        format,
        size: bytes.len() as u64,
        editable,
        text,
        hex_bytes: bytes[..hex_len].to_vec(),
    })
}

pub fn ztd_list(name: &str, platform: &'static vicerpf_core::platform::Platform, bytes: &[u8], virt: u64) -> Result<ZtdInfoDto, String> {
    let texs = texture::dictionary(platform, bytes, virt as usize).map_err(|e| format!("{e:#}"))?;
    let textures = texs
        .iter()
        .enumerate()
        .map(|(index, t)| ZtdTextureDto {
            index,
            name: t.name.clone(),
            width: t.width,
            height: t.height,
            format: format!("dxgi:{}", t.format.dxgi),
        })
        .collect::<Vec<_>>();
    let count = textures.len();
    Ok(ZtdInfoDto {
        name: name.into(),
        count,
        textures,
    })
}

pub fn ztd_rgba(platform: &'static vicerpf_core::platform::Platform, bytes: &[u8], virt: u64, texture_index: usize) -> Result<(u32, u32, String, Vec<u8>), String> {
    let texs = texture::dictionary(platform, bytes, virt as usize).map_err(|e| format!("{e:#}"))?;
    let tex = texs.get(texture_index).ok_or("texture index outside the dictionary")?;
    let lv0 = texture::level0(tex).map_err(|e| format!("{e:#}"))?;
    let image = texture::pixels(tex, &lv0).map_err(|e| format!("{e:#}"))?;
    let rgba = match image.kind {
        texture::Px::Rgba8 => image.px,
        texture::Px::Grey16 => image
            .px
            .chunks_exact(2)
            .flat_map(|p| {
                let v = p[0];
                [v, v, v, 255]
            })
            .collect(),
        texture::Px::Rgba16 => image
            .px
            .chunks_exact(8)
            .flat_map(|p| [p[1], p[3], p[5], p[7]])
            .collect(),
    };
    Ok((image.width, image.height, format!("dxgi:{}", tex.format.dxgi), rgba))
}

pub fn stage_push(state: &StudioState, item: StagedChange) -> Result<StagedChangeDto, String> {
    let dto = staged_dto(&item);
    state.staged.lock().map_err(|e| e.to_string())?.push(item);
    Ok(dto)
}

pub fn staged_list(state: &StudioState) -> Result<Vec<StagedChangeDto>, String> {
    Ok(state.staged.lock().map_err(|e| e.to_string())?.iter().map(staged_dto).collect())
}

fn staged_dto(item: &StagedChange) -> StagedChangeDto {
    StagedChangeDto {
        id: item.id.clone(),
        kind: item.kind.clone(),
        title: item.title.clone(),
        target: item.target.clone(),
        source: item.source.clone(),
        size_bytes: item.size_bytes,
    }
}

pub fn stage_texture(pool_path: &str, key_hex: &str, png_path: &str, format: &str) -> Result<StagedChange, String> {
    let src = commands::canonical_path(Path::new(png_path))?;
    let image = image::open(&src).map_err(|e| e.to_string())?.to_rgba8();
    let (width, height) = image.dimensions();
    let dxgi = commands::parse_format(format)?;
    let key = commands::parse_key_hex(key_hex)?;
    let bytes = rgba_to_dgtex(&image.into_raw(), width, height, dxgi, ACTION_REPLACE, key, pool_path, 0).map_err(|e| e.to_string())?;
    let size_bytes = bytes.len() as u64;
    let rel = format!("textures/{key_hex}.dgtex");
    Ok(StagedChange {
        id: new_id(),
        kind: "texture".into(),
        title: format!("{key_hex}.dgtex"),
        target: pool_path.into(),
        source: src.display().to_string(),
        size_bytes,
        rel_path: rel,
        bytes,
        rebuild: None,
    })
}

pub fn stage_model(session: &RpfSession, chain: &[String], entry_index: usize, glb_path: &str) -> Result<StagedChange, String> {
    let (archive, entry, bytes, _ext, file) = read_entry(session, chain, entry_index)?;
    let glb_file = commands::canonical_path(Path::new(glb_path))?;
    let glb = fs::read(&glb_file).map_err(|e| e.to_string())?;
    let patched = modeledit::apply(&bytes, entry.virt as usize, &glb).map_err(|e| format!("{e:#}"))?;
    let _ = archive;
    let size_bytes = patched.len() as u64;
    let rel = nested_rel(chain, &file);
    Ok(StagedChange {
        id: new_id(),
        kind: "model".into(),
        title: file.clone(),
        target: chain.join(" / "),
        source: glb_file.display().to_string(),
        size_bytes,
        rel_path: rel,
        bytes: patched,
        rebuild: Some(RebuildJob {
            chain: chain.to_vec(),
            entry_index,
            name: entry.name,
            hash32: entry.hash32,
            ty: entry.ty,
            virt: entry.virt,
        }),
    })
}

pub fn stage_xml(session: &RpfSession, chain: &[String], entry_index: usize, xml_text: &str) -> Result<StagedChange, String> {
    let (_, entry, bytes, _ext, file) = read_entry(session, chain, entry_index)?;
    let mut staged_virt = entry.virt;
    let patched = if bytes.starts_with(rbf::MAGIC) {
        rbf::apply(xml_text).map_err(|e| format!("{e:#}"))?
    } else if bytes.get(0x10..0x14) == Some(b"0DRP") {
        let (built, virt) = pso::build::build(&bytes, entry.virt, xml_text).map_err(|e| format!("{e:#}"))?;
        pso::to_xml(&built, virt, &Dict(&crate::v4::xml_name)).map_err(|e| format!("PSO readback: {e:#}"))?.ok_or("compiled PSO has no root")?;
        staged_virt = virt;
        built
    } else if bytes.starts_with(b"PSIN") {
        pso::apply(&bytes, entry.virt, xml_text).map_err(|e| format!("{e:#}"))?
    } else if std::str::from_utf8(&bytes).is_ok_and(|s| s.trim_start().starts_with('<')) {
        vise_vicerpf::roxmltree::Document::parse(xml_text).map_err(|e| e.to_string())?;
        xml_text.as_bytes().to_vec()
    } else {
        return Err("donor is not editable PSO, PSIN, RBF or UTF-8 XML".into());
    };
    let size_bytes = patched.len() as u64;
    Ok(StagedChange {
        id: new_id(),
        kind: "meta".into(),
        title: file.clone(),
        target: chain.join(" / "),
        source: "editor".into(),
        size_bytes,
        rel_path: nested_rel(chain, &file),
        bytes: patched,
        rebuild: Some(RebuildJob {
            chain: chain.to_vec(),
            entry_index,
            name: entry.name,
            hash32: entry.hash32,
            ty: entry.ty,
            virt: staged_virt,
        }),
    })
}

fn nested_rel(chain: &[String], file: &str) -> String {
    let nested = chain.last().map(|s| s.rsplit(['\\', '/']).next().unwrap_or(s)).unwrap_or("override.rpf");
    if chain.len() <= 1 {
        format!("loose/{file}")
    } else {
        format!("archives/{nested}")
    }
}

pub fn install(state: &StudioState, session: &RpfSession, runner: &Path, mod_name: &str) -> Result<InstallResultDto, String> {
    let safe = mod_name.trim().replace(['\\', '/', ':'], "_");
    if safe.is_empty() {
        return Err("mod name is empty".into());
    }
    let mod_dir = runner.join("packages").join(&safe);
    if mod_dir.starts_with(session.game.as_path()) {
        return Err("refusing to write inside the stock game folder".into());
    }
    fs::create_dir_all(&mod_dir).map_err(|e| e.to_string())?;
    let staged = state.staged.lock().map_err(|e| e.to_string())?.clone();
    let mut groups: Vec<(Vec<String>, Vec<(RebuildJob, Vec<u8>)>)> = Vec::new();
    let mut loose = Vec::new();
    for item in &staged {
        if let Some(job) = &item.rebuild {
            if let Some(group) = groups.iter_mut().find(|(chain, _)| chain == &job.chain) {
                group.1.push((job.clone(), item.bytes.clone()));
            } else {
                groups.push((job.chain.clone(), vec![(job.clone(), item.bytes.clone())]));
            }
        } else {
            loose.push(item);
        }
    }
    let mut written = Vec::new();
    for item in loose {
        let dest = mod_dir.join(&item.rel_path);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&dest, &item.bytes).map_err(|e| e.to_string())?;
        written.push(item.rel_path.replace('\\', "/"));
    }
    for (chain, edits) in groups {
        let (archive, _) = open_chain(session, &chain)?;
        if archive.path.file_name().and_then(|s| s.to_str()) == Some("levels.rpf") && chain.len() == 1 {
            return Err("refusing to rebuild the root levels.rpf".into());
        }
        let changes = edits
            .iter()
            .map(|(job, bytes)| Change {
                name: job.name,
                hash32: job.hash32,
                ty: job.ty,
                bytes: bytes.clone(),
                raw: false,
                virt: Some(job.virt),
            })
            .collect::<Vec<_>>();
        write::check(&session.exe, &archive, changes).map_err(|e| format!("{e:#}"))?;
        let changes = edits
            .iter()
            .map(|(job, bytes)| Change {
                name: job.name,
                hash32: job.hash32,
                ty: job.ty,
                bytes: bytes.clone(),
                raw: false,
                virt: Some(job.virt),
            })
            .collect::<Vec<_>>();
        let rel = nested_rel(&chain, "override.rpf");
        let dest = mod_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let file = File::create(&dest).map_err(|e| e.to_string())?;
        let mut out = BufWriter::new(file);
        write::rebuild(&session.exe, &archive, changes, &mut out).map_err(|e| format!("{e:#}"))?;
        out.flush().map_err(|e| e.to_string())?;
        written.push(rel.replace('\\', "/"));
    }
    let scripts: Vec<String> = written
        .iter()
        .filter(|p| p.ends_with(".luau"))
        .cloned()
        .collect();
    let has_stream = written.iter().any(|p| p.starts_with("stream/"));
    let manifest = serde_json::json!({
        "schema": "vise.mod.v1",
        "id": safe,
        "name": mod_name,
        "version": "1.0.0",
        "scripts": scripts,
        "stream": if has_stream { serde_json::json!("stream") } else { serde_json::Value::Null },
        "files": written,
    });
    fs::write(mod_dir.join("vise.mod.json"), serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let reload = match crate::commands::devbridge_ping().connected {
        true => crate::commands::devbridge_reload().unwrap_or_else(|err| err),
        false => "DevBridge offline".into(),
    };
    Ok(InstallResultDto {
        mod_dir: mod_dir.display().to_string(),
        files: written.len() + 1,
        reload,
    })
}

pub fn export_zip(state: &StudioState, mod_name: &str, out: &Path) -> Result<u64, String> {
    let staged = state.staged.lock().map_err(|e| e.to_string())?.clone();
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let file = File::create(out).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut names = Vec::new();
    for item in &staged {
        let name = item.rel_path.replace('\\', "/");
        zip.start_file(&name, opts).map_err(|e| e.to_string())?;
        zip.write_all(&item.bytes).map_err(|e| e.to_string())?;
        names.push(name);
    }
    let manifest = serde_json::json!({
        "schema": "vise.mod.v1",
        "id": mod_name,
        "name": mod_name,
        "version": "1.0.0",
        "files": names,
    });
    zip.start_file("vise.mod.json", opts).map_err(|e| e.to_string())?;
    zip.write_all(&serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    zip.finish().map_err(|e| e.to_string())?;
    Ok(fs::metadata(out).map(|m| m.len()).unwrap_or(0))
}

pub fn glb_bytes(name: &str, ds: &[Drawable]) -> Result<Vec<u8>, String> {
    model::glb(name, ds, &mut |_hash| None).map_err(|e| format!("{e:#}"))
}

fn new_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("stg-{n}")
}

pub(crate) fn entry_names(exe: &Exe, names: &Names, entry: &Entry) -> (String, String, String) {
    let stem = names.get(entry.name).map(|s| s.to_string()).unwrap_or_else(|| format!("{:016x}", entry.name));
    let ext = entry.ty.and_then(|ty| exe.ext(ty)).unwrap_or("").trim_start_matches('.').to_string();
    let file = if ext.is_empty() { stem.clone() } else { format!("{stem}.{ext}") };
    (stem, ext, file)
}

fn kind_of(ext: &str) -> &'static str {
    match ext {
        "zdr" | "zdd" | "zft" | "zvert" => "model",
        "ztd" | "dds" | "png" => "texture",
        "zmap" | "ztyp" | "zmt" | "meta" | "xml" | "ymt" | "pso" => "meta",
        "awc" | "rel" | "wav" | "ogg" => "audio",
        _ => "other",
    }
}

fn list_rpfs(game: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    push_rpf_dir(game, &mut out);
    let pack = game.join("pack");
    if let Ok(rd) = fs::read_dir(pack) {
        for entry in rd.flatten() {
            if entry.path().is_dir() {
                push_rpf_dir(&entry.path(), &mut out);
            }
        }
    }
    out.sort();
    out
}

fn push_rpf_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        let name = file_name(&path).to_ascii_lowercase();
        if name.ends_with(".dll") || name.ends_with(".exe") || name.ends_with(".xvd") {
            continue;
        }
        if name.ends_with(".rpf") {
            out.push(path);
        }
    }
}

pub(crate) fn list_ttpf(game: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_ttpf(&game.join("data").join("ttdb"), &mut out, 0);
    let pack = game.join("pack");
    if let Ok(rd) = fs::read_dir(&pack) {
        for entry in rd.flatten() {
            walk_ttpf(&entry.path().join("data").join("ttdb"), &mut out, 0);
        }
    }
    out.sort();
    out
}

fn walk_ttpf(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 4 || !dir.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_ttpf(&path, out, depth + 1);
        } else if file_name(&path).to_ascii_lowercase().ends_with(".ttpf") {
            out.push(path);
        }
    }
}

fn ttpf_category(path: &Path) -> String {
    let text = path.display().to_string().to_ascii_lowercase();
    if text.contains("\\ui\\") || text.contains("/ui/") {
        "ui"
    } else if text.contains("prop") {
        "props"
    } else if text.contains("ped") {
        "peds"
    } else if text.contains("terrain") || text.contains("world") {
        "terrain"
    } else {
        "other"
    }
    .into()
}

fn rpf_category(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    if n.contains("level") {
        "world".into()
    } else if n.contains("vehicle") {
        "vehicles".into()
    } else if n.contains("anim") {
        "anim".into()
    } else if n.contains("audio") || n.contains("movie") {
        "audio".into()
    } else if n.contains("texture") || n.contains("shader") {
        "textures".into()
    } else {
        "data".into()
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

pub fn archive_label(chain: &[String]) -> String {
    chain
        .iter()
        .map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p).to_string())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Real-file checks used by `--self-test`. Skips quietly when the install is absent.
pub fn append_real_tests(lines: &mut Vec<String>, state: &StudioState) -> Result<(), String> {
    let Some(game) = hint_game() else {
        lines.push("v3 real-file tests skipped (game folder missing)".into());
        return Ok(());
    };
    eprintln!("self-test: bootstrap real game and catalogue");
    let boot = extras(state, Some(&game));
    if !boot.rpf_unlocked {
        return Err(format!("rpfUnlocked=false {}", boot.rpf_status));
    }
    lines.push(format!(
        "rpfUnlocked=true exeFound={} rpfCount={} ttpfCount={} status={}",
        boot.exe_found, boot.rpf_count, boot.ttpf_count, boot.rpf_status
    ));
    let session = session(state, &game)?;
    for name in ["packs.rpf", "common.rpf"] {
        let path = game.join(name);
        let tree = tree(&session, &[path.display().to_string()], None, None)?;
        let sample = tree
            .entries
            .iter()
            .take(4)
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("studio_rpf_tree {name} entries={} sample=[{sample}]", tree.total));
        if tree.total == 0 {
            return Err(format!("{name} decrypted to zero entries"));
        }
    }
    for cat in ["vehicles", "weapons", "props", "peds", "world"] {
        eprintln!("self-test: catalogue {cat}");
        let page = index_models(state, &game, Some(cat), None, 0, 24, Some(true))?;
        if page.total == 0 || page.items.is_empty() {
            return Err(format!("studio_index_models {cat} total=0"));
        }
        let top = page.items.iter().take(3).map(|m| m.name.as_str()).collect::<Vec<_>>().join(", ");
        lines.push(format!("studio_index_models {cat} total={} top=[{top}]", page.total));
        if cat == "vehicles" || cat == "weapons" {
            let mut proved = false;
            for model in &page.items {
                let (_a, entry, bytes, ext, file) = read_entry(&session, &model.archive_chain, model.entry_index)?;
                let Ok(ds) = decode_drawables(&bytes, entry.virt) else { continue };
                let Ok(mesh) = mesh_from_drawables(&file, &ds) else { continue };
                let tris = mesh.indices.len() / 3;
                if mesh.positions.is_empty() || tris == 0 {
                    continue;
                }
                let vmesh = mesh.to_vmesh1_bytes().map_err(|e| e.to_string())?;
                if &vmesh[..6] != b"VMESH1" {
                    return Err(format!("{cat} {file} VMESH1 magic missing"));
                }
                lines.push(format!(
                    "studio_load_rpf_model_vmesh1 {cat} {file} ext={ext} verts={} tris={} vmesh={}",
                    mesh.positions.len(),
                    tris,
                    vmesh.len()
                ));
                proved = true;
                break;
            }
            if !proved {
                return Err(format!("no indexed {cat} model decoded to vertices and triangles"));
            }
        }
    }
    eprintln!("self-test: document decode");
    let mut xml_hit = None;
    for root in ["common.rpf", "data.rpf"] {
        let path = game.join(root);
        if !path.is_file() {
            continue;
        }
        let listing = tree(&session, &[path.display().to_string()], None, None)?;
        let mut candidates = Vec::new();
        let mut named = Vec::new();
        for entry in &listing.entries {
            let hit = matches!(entry.ext.as_str(), "zmap" | "ztyp" | "zmt" | "meta")
                || entry.name.ends_with(".meta")
                || entry.name.ends_with(".zmap")
                || entry.name.ends_with(".ztyp")
                || entry.name.ends_with(".zmt");
            if hit {
                let slot = (listing.archive_chain.clone(), entry.entry_index);
                if entry.name.contains("zmap") || entry.name.contains("ztyp") || entry.name.contains("zmt") {
                    named.push(slot);
                } else {
                    candidates.push(slot);
                }
            }
        }
        candidates.splice(0..0, named);
        for child in listing.entries.iter().filter(|e| e.is_archive).take(16) {
            let mut chain = listing.archive_chain.clone();
            chain.push(format!("#{}", child.entry_index));
            if let Ok(inner) = tree(&session, &chain, None, None) {
                for entry in &inner.entries {
                    if matches!(entry.ext.as_str(), "zmap" | "ztyp" | "zmt" | "meta") {
                        candidates.push((inner.archive_chain.clone(), entry.entry_index));
                    }
                }
            }
        }
        let mut last_xml = String::new();
        for (chain, index) in candidates.into_iter().take(80) {
            let (_ar, ent, bytes, ext, name) = match read_entry(&session, &chain, index) {
                Ok(v) => v,
                Err(err) => {
                    last_xml = format!("read {index}: {err}");
                    continue;
                }
            };
            match document_of(&name, &ext, &bytes, ent.virt) {
                Ok(doc) if doc.text.contains('<') => {
                    let sample: String = doc.text.chars().take(80).collect();
                    xml_hit = Some(format!("studio_read_rpf_xml {name} format={} sample={sample:?}", doc.format));
                    break;
                }
                Ok(doc) => {
                    let magic: String = bytes.iter().take(8).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ");
                    last_xml = format!("{name} ext={ext} format={} magic={magic} text_len={}", doc.format, doc.text.len());
                }
                Err(err) => last_xml = format!("{name}: {err}"),
            }
        }
        if xml_hit.is_none() && !last_xml.is_empty() {
            xml_hit = Some(format!("studio_read_rpf_xml pending {last_xml}"));
        }
        if xml_hit.is_some() {
            break;
        }
    }
    match xml_hit {
        Some(line) if !line.contains("pending") => lines.push(line),
        Some(line) => return Err(line),
        None => return Err("studio_read_rpf_xml found no PSO/RBF/PSIN text in common.rpf or data.rpf".into()),
    }
    let ui = game.join("data").join("ttdb").join("ui").join("ttdb_ui.ttpf");
    if ui.is_file() {
        let pool = vise_ttpf::TtpfPool::open(&ui).map_err(|e| e.to_string())?;
        let info = pool.info();
        if info.texture_count != 10013 {
            return Err(format!("ttdb_ui textureCount={}", info.texture_count));
        }
        let decoded = pool.decode_rgba(0, None, Some(32)).map_err(|e| e.to_string())?;
        lines.push(format!(
            "open_ttpf_pool ttdb_ui.ttpf textures={} rgba={}x{}",
            info.texture_count, decoded.width, decoded.height
        ));
    }
    eprintln!("self-test: v4 materials and placements");
    crate::v4::append_real_tests(lines, state, &session)?;
    Ok(())
}

pub fn save_or_dialog(out_path: Option<String>, title: &str, file_name: &str, filter: &str, ext: &str) -> Result<Option<PathBuf>, String> {
    match out_path {
        Some(path) => Ok(Some(PathBuf::from(path))),
        None => Ok(commands::save_dialog(title, file_name, filter, ext)),
    }
}

pub(crate) fn game_from(state: &StudioState) -> Result<PathBuf, String> {
    game_dir_of(state)
        .or_else(hint_game)
        .ok_or_else(|| "no game folder (call set_game_folder)".to_string())
}

fn write_out(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::write(path, bytes).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn studio_rpf_tree(
    archive_chain: Vec<String>,
    query: Option<String>,
    filter_kind: Option<String>,
    state: tauri::State<'_, StudioState>,
) -> Result<RpfTreeResponse, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    tree(&session, &archive_chain, query.as_deref(), filter_kind.as_deref())
}

#[tauri::command]
pub fn studio_extract_rpf_entry(
    archive_chain: Vec<String>,
    entry_index: usize,
    out_path: Option<String>,
    state: tauri::State<'_, StudioState>,
) -> Result<ExportResult, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, _e, bytes, _ext, file) = read_entry(&session, &archive_chain, entry_index)?;
    let dest = save_or_dialog(out_path, "Extract entry", &file, "File", "")?;
    let Some(dest) = dest else {
        return Ok(ExportResult { saved: false, path: None, width: 0, height: 0 });
    };
    write_out(&dest, &bytes)?;
    Ok(ExportResult {
        saved: true,
        path: Some(dest.display().to_string()),
        width: 0,
        height: 0,
    })
}

#[tauri::command]
pub fn studio_index_models(
    category: Option<String>,
    query: Option<String>,
    offset: usize,
    limit: usize,
    hide_lod_variants: Option<bool>,
    state: tauri::State<'_, StudioState>,
) -> Result<ModelIndexPage, String> {
    let game = game_from(&state)?;
    index_models(&state, &game, category.as_deref(), query.as_deref(), offset, limit, hide_lod_variants)
}

#[tauri::command]
pub fn studio_load_rpf_model_vmesh1(
    archive_chain: Vec<String>,
    entry_index: usize,
    state: tauri::State<'_, StudioState>,
) -> Result<tauri::ipc::Response, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, entry, bytes, _ext, file) = read_entry(&session, &archive_chain, entry_index)?;
    let ds = decode_drawables(&bytes, entry.virt)?;
    let mesh = mesh_from_drawables(&file, &ds)?;
    let packed = mesh.to_vmesh1_bytes_with_submeshes(&crate::v4::submesh_ranges(&ds)).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(packed))
}

#[tauri::command]
pub fn studio_inspect_rpf_model(
    archive_chain: Vec<String>, entry_index: usize,
    state: tauri::State<'_, StudioState>, cache: tauri::State<'_, crate::state::TtpfCache>,
) -> Result<ModelDetailDto, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    crate::v4::inspect_model(&state, &cache, &session, &archive_chain, entry_index)
}

#[tauri::command]
pub fn studio_export_rpf_model_glb(
    archive_chain: Vec<String>,
    entry_index: usize,
    out_path: Option<String>,
    state: tauri::State<'_, StudioState>,
) -> Result<ExportResult, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, entry, bytes, _ext, file) = read_entry(&session, &archive_chain, entry_index)?;
    let ds = decode_drawables(&bytes, entry.virt)?;
    let glb = glb_bytes(&file, &ds)?;
    let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(&file);
    let dest = save_or_dialog(out_path, "Export glTF", &format!("{stem}.glb"), "glTF", "glb")?;
    let Some(dest) = dest else {
        return Ok(ExportResult { saved: false, path: None, width: 0, height: 0 });
    };
    write_out(&dest, &glb)?;
    Ok(ExportResult {
        saved: true,
        path: Some(dest.display().to_string()),
        width: 0,
        height: 0,
    })
}

#[tauri::command]
pub fn studio_list_ztd_textures(
    archive_chain: Vec<String>,
    entry_index: usize,
    state: tauri::State<'_, StudioState>,
) -> Result<ZtdInfoDto, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, entry, bytes, _ext, file) = read_entry(&session, &archive_chain, entry_index)?;
    ztd_list(&file, session.exe.platform, &bytes, entry.virt)
}

#[tauri::command]
pub fn studio_decode_ztd_texture_vimg1(
    archive_chain: Vec<String>,
    entry_index: usize,
    texture_index: usize,
    state: tauri::State<'_, StudioState>,
) -> Result<tauri::ipc::Response, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, entry, bytes, _ext, _file) = read_entry(&session, &archive_chain, entry_index)?;
    let (w, h, format, rgba) = ztd_rgba(session.exe.platform, &bytes, entry.virt, texture_index)?;
    Ok(tauri::ipc::Response::new(commands::pack_vimg1(w, h, 0, 1, &format, &rgba)))
}

#[tauri::command]
pub fn studio_export_ztd_png(
    archive_chain: Vec<String>,
    entry_index: usize,
    texture_index: usize,
    out_path: Option<String>,
    state: tauri::State<'_, StudioState>,
) -> Result<ExportResult, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, entry, bytes, _ext, file) = read_entry(&session, &archive_chain, entry_index)?;
    let texs = texture::dictionary(session.exe.platform, &bytes, entry.virt as usize).map_err(|e| format!("{e:#}"))?;
    let tex = texs.get(texture_index).ok_or("texture index outside the dictionary")?;
    let lv0 = texture::level0(tex).map_err(|e| format!("{e:#}"))?;
    let png = texture::png(tex, &lv0).map_err(|e| format!("{e:#}"))?;
    let dest = save_or_dialog(out_path, "Export PNG", &format!("{file}_{texture_index}.png"), "PNG", "png")?;
    let Some(dest) = dest else {
        return Ok(ExportResult { saved: false, path: None, width: tex.width, height: tex.height });
    };
    write_out(&dest, &png)?;
    Ok(ExportResult {
        saved: true,
        path: Some(dest.display().to_string()),
        width: tex.width,
        height: tex.height,
    })
}

#[tauri::command]
pub fn studio_read_rpf_xml(
    archive_chain: Vec<String>,
    entry_index: usize,
    state: tauri::State<'_, StudioState>,
) -> Result<RpfDocumentDto, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let (_a, entry, bytes, ext, file) = read_entry(&session, &archive_chain, entry_index)?;
    document_of(&file, &ext, &bytes, entry.virt)
}

#[tauri::command]
pub fn studio_stage_texture_replace(
    pool_path: String,
    key_hex: String,
    png_path: String,
    format: String,
    state: tauri::State<'_, StudioState>,
) -> Result<StagedChangeDto, String> {
    let item = stage_texture(&pool_path, &key_hex, &png_path, &format)?;
    stage_push(&state, item)
}

#[tauri::command]
pub fn studio_stage_model_replace(
    archive_chain: Vec<String>,
    entry_index: usize,
    glb_path: String,
    state: tauri::State<'_, StudioState>,
) -> Result<StagedChangeDto, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let item = stage_model(&session, &archive_chain, entry_index, &glb_path)?;
    stage_push(&state, item)
}

#[tauri::command]
pub fn studio_stage_xml_edit(
    archive_chain: Vec<String>,
    entry_index: usize,
    xml_text: String,
    state: tauri::State<'_, StudioState>,
) -> Result<StagedChangeDto, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    let item = stage_xml(&session, &archive_chain, entry_index, &xml_text)?;
    stage_push(&state, item)
}

#[tauri::command]
pub fn studio_list_staged(state: tauri::State<'_, StudioState>) -> Result<Vec<StagedChangeDto>, String> {
    staged_list(&state)
}

#[tauri::command]
pub fn studio_remove_staged(id: String, state: tauri::State<'_, StudioState>) -> Result<Vec<StagedChangeDto>, String> {
    state.staged.lock().map_err(|e| e.to_string())?.retain(|item| item.id != id);
    staged_list(&state)
}

#[tauri::command]
pub fn studio_clear_staged(state: tauri::State<'_, StudioState>) -> Result<Vec<StagedChangeDto>, String> {
    state.staged.lock().map_err(|e| e.to_string())?.clear();
    staged_list(&state)
}

#[tauri::command]
pub fn studio_install_staged(
    runner_path: String,
    mod_name: String,
    state: tauri::State<'_, StudioState>,
) -> Result<InstallResultDto, String> {
    let game = game_from(&state)?;
    let session = session(&state, &game)?;
    install(&state, &session, Path::new(&runner_path), &mod_name)
}

#[tauri::command]
pub fn studio_export_staged_zip(
    mod_name: String,
    out_path: Option<String>,
    state: tauri::State<'_, StudioState>,
) -> Result<ExportResult, String> {
    let dest = save_or_dialog(out_path, "Export mod zip", &format!("{mod_name}.zip"), "Zip", "zip")?;
    let Some(dest) = dest else {
        return Ok(ExportResult { saved: false, path: None, width: 0, height: 0 });
    };
    let size = export_zip(&state, &mod_name, &dest)?;
    Ok(ExportResult {
        saved: true,
        path: Some(dest.display().to_string()),
        width: size as u32,
        height: 0,
    })
}

fn count_dir_files(dir: &Path, depth: u32) -> usize {
    if depth > 4 {
        return 0;
    }
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            n += count_dir_files(&p, depth + 1);
        } else {
            n += 1;
        }
    }
    n
}

#[tauri::command]
pub fn list_runner_mods(runner_path: String) -> Result<Vec<RunnerModItem>, String> {
    let base = Path::new(&runner_path);
    let mut items = Vec::new();
    for (sub, kind) in [("packages", "package"), ("mods", "folder")] {
        let root = base.join(sub);
        if !root.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let dir_name = file_name(&path);
            let manifest_path = path.join("vise.mod.json");
            let has_manifest = manifest_path.is_file();
            let (mut name, mut version, mut file_count) = (dir_name.clone(), String::new(), 0usize);
            if has_manifest {
                if let Ok(raw) = fs::read_to_string(&manifest_path) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                        if let Some(s) = val.get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                            name = s.to_string();
                        }
                        if let Some(s) = val.get("version").and_then(|v| v.as_str()) {
                            version = s.to_string();
                        }
                        if let Some(arr) = val.get("files").and_then(|v| v.as_array()) {
                            file_count = arr.len();
                        }
                    }
                }
            }
            if file_count == 0 {
                file_count = count_dir_files(&path, 0);
            }
            items.push(RunnerModItem {
                id: dir_name,
                name,
                version,
                file_count,
                kind: kind.to_string(),
                path: path.display().to_string(),
                has_manifest,
            });
        }
    }
    items.sort_by(|a, b| a.kind.cmp(&b.kind).reverse().then(a.name.cmp(&b.name)));
    Ok(items)
}
