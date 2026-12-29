//! Frozen shared contract for VISE Studio.
//!
//! Worker crates depend on this crate and must not invent parallel DTOs for the same objects.
//! `VMESH1` and `VIMG1` byte layouts live next to [`MeshBuffers`] and [`ImageRgba`].

mod error;
mod image;
mod mesh;
mod types;

pub use error::{StudioError, StudioErrorKind, StudioResult};
pub use image::ImageRgba;
pub use mesh::{MeshBuffers, Submesh};
pub use types::{
    AssetEntry, AssetKind, CarvedChunk, ClipSummary, ConflictStatus, DevBridgeHealthDto,
    DrawableSummary, EntityDefDto, MetaNode, MrfEdge, MrfGraph, MrfNode, PackageResultDto,
    PackageSpecDto, PushResultDto, Rpf9HeaderInfo, Rsc8HeaderInfo, RunnerInstallDto, SceneNodeDto,
    StudioProjectDto, SupportBadge, TimeCycleVarDto, TransformDto, VpatchOpDto, WeaponTuningDto,
};
