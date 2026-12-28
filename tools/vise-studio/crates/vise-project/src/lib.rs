//! Clean-room studio project worker: workspace files, undo history,
//! timecycle and weapon presets, and the VISE mod packager.
//!
//! On-disk formats match VISE core:
//! `*.timecycle.json` (`vise.timecycle.v1`, see `core/src/timecycle.cpp`),
//! weapon field names from `core/src/weapon_tuning.cpp`, and
//! `vise.mod.json` (`vise.mod.v1`, see `plugins/luau` + `mod_package.hpp`).

#![allow(clippy::too_many_arguments)]

pub use vise_studio_api as api;

pub mod history;
pub mod packager;
pub mod project;
pub mod tuning;

pub use history::{StudioEdit, UndoStack, UNDO_CAP};
pub use packager::{package_project, PackageBuild, PackageRequest, GAME_BUILD};
pub use project::StudioProject;
pub use tuning::{
    timecycle_joaat, TimeCyclePreset, WeaponTuningPreset, TcVarInfo, KNOWN_TC_VARS,
};
