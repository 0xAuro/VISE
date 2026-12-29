//! Clean-room clip dictionary and MoVE v19 inspectors, plus a live FK snippet.
//!
//! `.zcd` is RSC8 version nibble `0x41` (`scripts/stream-anim/zcd_inspect.py`).
//! `.mrf` is a raw MoVE v19 network (`mrf_inspect.py` / `mrf_v19.py`).

mod mrf;
mod pose;
mod zcd;

pub use mrf::{
    inspect_mrf, inspect_mrf_details, mrf_node_type_name, MrfConditionInspect, MrfInspectDetails,
    MrfMachineInspect, MrfNodeInspect, MrfTransitionInspect,
};
pub use pose::{build_fk_pose_luau, build_fk_pose_luau_checked};
pub use zcd::{inspect_zcd, ClipDetail, ClipInspect};

pub use vise_rsc8;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-clip"
}
