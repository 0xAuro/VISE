//! Frozen studio DTOs. Field names serialize as camelCase. Enums serialize as snake_case.
//!
//! These types are the wire contract between the desktop shell, worker crates, and the web UI.
//! Adding a field is a contract change. Prefer `Option` only when the producer may omit it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportBadge {
    /// Readable in the studio viewport.
    View,
    /// Usable as a donor for a transplant / retarget.
    Donor,
    /// Can be mounted into a package or RPF.
    Mount,
    /// Round-trips through the live dev bridge.
    Live,
    /// Known container with no reader yet.
    Gap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Zdr,
    Zdd,
    Zft,
    Ztd,
    Zcd,
    Ztyp,
    Zmap,
    Zbn,
    Psin,
    Rbf0,
    Ttpf,
    Dgtex,
    Glb,
    Rpf9,
    Mrf,
    Json,
    Luau,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictStatus {
    Clean,
    Added,
    Modified,
    Removed,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetEntry {
    pub path: String,
    pub name: String,
    pub kind: AssetKind,
    pub size: u64,
    pub support: Vec<SupportBadge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joaat: Option<u32>,
    pub conflict: ConflictStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rpf9HeaderInfo {
    pub path: String,
    pub entry_count: u32,
    pub names_length: u32,
    pub encryption: String,
    pub platform: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CarvedChunk {
    pub name: String,
    pub kind: AssetKind,
    pub offset: u64,
    pub size: u64,
    pub uncompressed_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rsc8HeaderInfo {
    pub path: String,
    pub version: u32,
    pub virtual_size: u32,
    pub physical_size: u32,
    pub resource_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawableSummary {
    pub name: String,
    pub lod_count: u32,
    pub vertex_count: u32,
    pub index_count: u32,
    pub bone_count: u32,
    pub material_count: u32,
    pub skinned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipSummary {
    pub name: String,
    pub duration: f32,
    pub frame_count: u32,
    pub bone_count: u32,
    pub additive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MrfNode {
    pub id: String,
    pub kind: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MrfEdge {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MrfGraph {
    pub name: String,
    pub nodes: Vec<MrfNode>,
    pub edges: Vec<MrfEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaNode {
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<MetaNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransformDto {
    pub translation: [f32; 3],
    /// Quaternion, xyzw.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityDefDto {
    pub name: String,
    pub archetype: String,
    pub transform: TransformDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lod: Option<String>,
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneNodeDto {
    pub name: String,
    pub transform: TransformDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<EntityDefDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SceneNodeDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeCycleVarDto {
    pub name: String,
    pub value: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeaponTuningDto {
    pub name: String,
    pub field: String,
    pub value: f32,
}

/// One vpatch operation. `payload` is the opaque operand (path, json, or hex), interpreted by `op`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VpatchOpDto {
    pub op: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunnerInstallDto {
    pub runner_id: String,
    pub version: String,
    pub path: String,
    pub installed: bool,
    /// Game folder saved in VISE Manager, when this install was read from settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushResultDto {
    pub ok: bool,
    pub written: Vec<String>,
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevBridgeHealthDto {
    pub reachable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageSpecDto {
    pub name: String,
    pub version: String,
    pub assets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageResultDto {
    pub ok: bool,
    pub output_path: String,
    pub bytes: u64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioProjectDto {
    pub name: String,
    pub root: String,
    pub packages: Vec<PackageSpecDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_runner: Option<String>,
}
