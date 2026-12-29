//! Clean-room clip dictionary and MoVE v19 inspectors, plus a live FK snippet.
//!
//! `.zcd` is RSC8 version nibble `0x41` (`scripts/stream-anim/zcd_inspect.py`).
//! `.mrf` is a raw MoVE v19 network (`mrf_inspect.py` / `mrf_v19.py`).

mod mrf;
mod mrf_write;
mod pose;
mod zcd;
mod zcd_write;

pub use mrf::{
    inspect_mrf, inspect_mrf_details, mrf_node_type_name, MrfConditionInspect, MrfInspectDetails,
    MrfMachineInspect, MrfNodeInspect, MrfTransitionInspect,
};
pub use mrf_write::{
    compile_mrf_graph, MrfCompileGuard, MrfCompileSignal, MrfCompileSpec, MrfCompileState,
    MrfCompileTransition,
};
pub use pose::{build_fk_pose_luau, build_fk_pose_luau_checked};
pub use zcd::{inspect_zcd, ClipDetail, ClipInspect};
pub use zcd_write::{
    compile_fk_anim_zcd, compile_fk_pose_zcd, compile_vanim_json, compile_vanim_spec,
    FkAnimKeyframe, VanimClipSpec, VanimSpec, VanimTrackSpec,
};

pub use vise_rsc8;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-clip"
}
