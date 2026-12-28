//! Poll the Blender bridge sidecar (`vise.bridge.json`).
//!
//! The addon in `tools/vise-studio/blender/vise_studio_bridge.py` writes this
//! document atomically beside the exported GLB. A poll returns `None` when the
//! file is missing or its `sha256` still matches `last_sha256`.

use std::fs;
use std::path::Path;

use serde::Deserialize;
use vise_studio_api::{StudioError, StudioResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlenderSyncEvent {
    pub schema: u32,
    pub asset_id: String,
    pub glb_path: String,
    pub sha256: String,
    pub triangle_count: u64,
    pub vertex_count: u64,
    pub material_slots: Vec<String>,
    pub lod_hint: String,
    pub timestamp_utc: String,
    pub coordinate_space: String,
}

#[derive(Debug, Deserialize)]
struct Sidecar {
    schema: u32,
    asset_id: String,
    glb_path: String,
    sha256: String,
    #[serde(default)]
    triangle_count: u64,
    #[serde(default)]
    vertex_count: u64,
    #[serde(default)]
    material_slots: Vec<String>,
    #[serde(default)]
    lod_hint: String,
    #[serde(default)]
    timestamp_utc: String,
    #[serde(default)]
    coordinate_space: String,
}

pub fn poll_blender_bridge(
    bridge_json_path: &Path,
    last_sha256: Option<&str>,
) -> StudioResult<Option<BlenderSyncEvent>> {
    if bridge_json_path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(StudioError::safety_refusal(
            "bridge path contains '..' and was refused",
        ));
    }
    match fs::symlink_metadata(bridge_json_path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(StudioError::io(err.to_string()).with_path(bridge_json_path.display().to_string()))
        }
        Ok(meta) => {
            if crate::runners::is_reparse_point(bridge_json_path) || !meta.is_file() {
                return Err(StudioError::safety_refusal(
                    "bridge sidecar must be a regular file, not a link or directory",
                )
                .with_path(bridge_json_path.display().to_string()));
            }
        }
    }
    let text = fs::read_to_string(bridge_json_path).map_err(|err| {
        StudioError::io(err.to_string()).with_path(bridge_json_path.display().to_string())
    })?;
    let side: Sidecar = serde_json::from_str(&text).map_err(|err| {
        StudioError::invalid_format(format!("vise.bridge.json: {err}"))
            .with_path(bridge_json_path.display().to_string())
    })?;
    if side.schema != 1 {
        return Err(StudioError::invalid_format(format!(
            "unsupported blender bridge schema {}",
            side.schema
        )));
    }
    if side.asset_id.trim().is_empty() || side.sha256.trim().is_empty() {
        return Err(StudioError::invalid_format(
            "vise.bridge.json needs asset_id and sha256",
        ));
    }
    if last_sha256.is_some_and(|prev| prev.eq_ignore_ascii_case(&side.sha256)) {
        return Ok(None);
    }
    Ok(Some(BlenderSyncEvent {
        schema: side.schema,
        asset_id: side.asset_id,
        glb_path: side.glb_path,
        sha256: side.sha256,
        triangle_count: side.triangle_count,
        vertex_count: side.vertex_count,
        material_slots: side.material_slots,
        lod_hint: if side.lod_hint.is_empty() {
            "auto".to_string()
        } else {
            side.lod_hint
        },
        timestamp_utc: side.timestamp_utc,
        coordinate_space: side.coordinate_space,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polls_sidecar_until_the_hash_repeats() {
        let dir = std::env::temp_dir().join(format!("vise-push-bridge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vise.bridge.json");
        assert!(poll_blender_bridge(&path, None).unwrap().is_none());

        fs::write(
            &path,
            r#"{
              "asset_id": "adder",
              "coordinate_space": "z_up_source_gltf_yup",
              "glb_path": "C:/tmp/adder.glb",
              "lod_hint": "high",
              "material_slots": ["paint"],
              "schema": 1,
              "sha256": "abc",
              "timestamp_utc": "2026-01-01T00:00:00Z",
              "triangle_count": 12,
              "vertex_count": 8
            }"#,
        )
        .unwrap();
        let event = poll_blender_bridge(&path, None).unwrap().unwrap();
        assert_eq!(event.asset_id, "adder");
        assert_eq!(event.sha256, "abc");
        assert_eq!(event.material_slots, vec!["paint".to_string()]);
        assert!(poll_blender_bridge(&path, Some("abc")).unwrap().is_none());
        assert!(poll_blender_bridge(&path, Some("ABC")).unwrap().is_none());
        assert!(poll_blender_bridge(&path, Some("other")).unwrap().is_some());

        let _ = fs::remove_dir_all(&dir);
    }
}
