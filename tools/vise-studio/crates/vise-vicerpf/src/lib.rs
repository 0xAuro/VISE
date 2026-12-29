//! MIT bridge over vicerpf 0.16: RPF9, GTA VI drawables, XML and texture dictionaries.
//! Cipher keys are never compiled in. Callers load them at runtime with
//! `vicerpf_core::exe::Exe::load` from the user's own `game_scarlett_master.exe`.
//!
//! Geometry decode has positions, normals, UV sets, indices, bones and skins.
//! Upstream `model` does not decode tangents, vertex colours, or lower LODs.

pub mod fragment;
mod jointlimit;
pub mod model;
pub mod modeledit;
pub mod nameset;
pub mod psin;
pub mod pso;
pub mod rbf;
mod tables;
pub mod texttable;
pub mod texture;
pub mod ttpf;
mod world;

pub use vicerpf_core;

// Share the bridge XML parser with its desktop consumer.
pub use roxmltree;
