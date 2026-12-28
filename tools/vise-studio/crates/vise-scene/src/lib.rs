//! Z-up scene graph for VISE Studio.
//!
//! Clean-room. +Z is up, +X is right, +Y is forward, right-handed. Transforms are
//! column-major `T * R * S` matrices. `.zmap` `CEntityDef` rows become entity nodes.

mod scene;
mod transform;

pub use scene::{NodeKind, Scene, SceneError, DEFAULT_HALF_EXTENT, ROOT_NAME};
pub use transform::{
    degrees_to_radians, euler_deg_to_quat, identity, invert_matrix, invert_trs, matrix_to_trs,
    mul_mat, quat_to_euler_deg, radians_to_degrees, ray_aabb, transform_point, trs_to_matrix, Mat4,
};

pub use vise_meta;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-scene"
}
