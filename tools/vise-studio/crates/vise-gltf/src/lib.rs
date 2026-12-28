//! Clean-room glTF 2.0 binary interchange for VISE Studio.
//!
//! Positions and normals convert between Z-up (VISE) and Y-up (glTF). UVs,
//! joints, weights, and indices are stored as-is. No third-party glTF crate.

mod axes;
mod export;
mod import;

pub use axes::{aabb_of, y_up_to_z_up, z_up_to_y_up};
pub use export::export_glb;
pub use import::import_glb;

pub use vise_drawable;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-gltf"
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::{StudioErrorKind, StudioResult};
    use vise_drawable::make_calibration_prop_mesh;

    #[test]
    fn vehicle_proxy_round_trip_preserves_geometry() {
        let mesh = make_calibration_prop_mesh("vehicle_proxy");
        assert!(mesh.positions.len() > 8);
        assert_eq!(mesh.normals.len(), mesh.positions.len());
        assert_eq!(mesh.uvs.len(), mesh.positions.len());
        assert!(mesh.indices.len() >= 3);

        let glb = export_glb(&mesh).expect("export");
        assert!(glb.len() >= 20);
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(glb[4..8].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], &0x4E4F_534Au32.to_le_bytes());
        assert_eq!(json_len % 4, 0);
        let bin_at = 20 + json_len;
        let bin_len = u32::from_le_bytes(glb[bin_at..bin_at + 4].try_into().unwrap()) as usize;
        assert_eq!(&glb[bin_at + 4..bin_at + 8], &0x004E_4942u32.to_le_bytes());
        assert_eq!(bin_len % 4, 0);
        assert_eq!(12 + 8 + json_len + 8 + bin_len, glb.len());

        let json = std::str::from_utf8(&glb[20..20 + json_len]).unwrap();
        let root: serde_json::Value = serde_json::from_str(json.trim_end()).unwrap();
        assert_eq!(root["asset"]["version"], "2.0");
        assert_eq!(root["scene"], 0);
        assert!(root["scenes"].is_array());
        assert!(root["nodes"].is_array());
        assert!(root["meshes"].is_array());
        assert!(root["accessors"].is_array());
        assert!(root["bufferViews"].is_array());
        assert!(root["buffers"].is_array());
        let position = root["accessors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["type"] == "VEC3" && a.get("min").is_some() && a.get("max").is_some())
            .expect("POSITION accessor with min/max");
        assert_eq!(position["componentType"], 5126);
        assert_eq!(position["min"].as_array().unwrap().len(), 3);
        assert_eq!(position["max"].as_array().unwrap().len(), 3);

        let back = import_glb(&glb).expect("import");
        assert_eq!(back.positions, mesh.positions);
        assert_eq!(back.normals, mesh.normals);
        assert_eq!(back.uvs, mesh.uvs);
        assert_eq!(back.indices, mesh.indices);
        assert_eq!(back.aabb_min, mesh.aabb_min);
        assert_eq!(back.aabb_max, mesh.aabb_max);
        assert_eq!(back.joints, mesh.joints);
        assert_eq!(back.weights, mesh.weights);
        assert_eq!(back.name, mesh.name);
        assert_eq!(back.material, mesh.material);
        assert_eq!(back, mesh);
    }

    #[test]
    fn skin_and_u32_indices_round_trip() {
        let mut mesh = make_calibration_prop_mesh("cube");
        let target = u16::MAX as usize + 2;
        while mesh.positions.len() < target {
            mesh.positions.push([1.25, -0.5, 0.5]);
            mesh.normals.push([0.0, 1.0, 0.0]);
            mesh.uvs.push([0.25, 0.75]);
        }
        mesh.joints = vec![[0, 1, 2, 3]; mesh.positions.len()];
        mesh.weights = vec![[0.5, 0.5, 0.0, 0.0]; mesh.positions.len()];
        mesh.joints[0] = [4, 5, 6, 7];
        mesh.weights[0] = [0.25, 0.25, 0.25, 0.25];
        let last = (mesh.positions.len() - 1) as u32;
        assert!(last > u16::MAX as u32);
        mesh.indices = vec![0, 1, last];
        let (min, max) = aabb_of(&mesh.positions);
        mesh.aabb_min = min;
        mesh.aabb_max = max;

        let glb = export_glb(&mesh).unwrap();
        let back = import_glb(&glb).unwrap();
        assert_eq!(back, mesh);
    }

    #[test]
    fn rejects_corrupt_and_truncated_glb() {
        let mesh = make_calibration_prop_mesh("cube");
        let glb = export_glb(&mesh).unwrap();

        fn kind(result: StudioResult<api::MeshBuffers>) -> StudioErrorKind {
            result.expect_err("must fail").kind
        }

        assert_eq!(kind(import_glb(&[])), StudioErrorKind::InvalidFormat);
        assert_eq!(kind(import_glb(b"glTF")), StudioErrorKind::InvalidFormat);

        let mut bad_magic = glb.clone();
        bad_magic[0] = b'X';
        assert_eq!(kind(import_glb(&bad_magic)), StudioErrorKind::InvalidFormat);

        let mut bad_version = glb.clone();
        bad_version[4] = 1;
        assert_eq!(kind(import_glb(&bad_version)), StudioErrorKind::InvalidFormat);

        let truncated = &glb[..glb.len() / 2];
        assert_eq!(kind(import_glb(truncated)), StudioErrorKind::InvalidFormat);

        let mut short_len = glb.clone();
        short_len[8..12].copy_from_slice(&12u32.to_le_bytes());
        assert_eq!(kind(import_glb(&short_len)), StudioErrorKind::InvalidFormat);

        let mut long_len = glb.clone();
        long_len[8..12].copy_from_slice(&((glb.len() as u32) + 64).to_le_bytes());
        assert_eq!(kind(import_glb(&long_len)), StudioErrorKind::InvalidFormat);

        let mut overrun = glb.clone();
        // Inflate the JSON chunk length so the chunk claims bytes past EOF
        // while the file length field still matches the buffer.
        overrun[12..16].copy_from_slice(&(u32::MAX - 8).to_le_bytes());
        assert!(matches!(
            kind(import_glb(&overrun)),
            StudioErrorKind::OutOfBounds | StudioErrorKind::InvalidFormat
        ));

        let mut junk = glb.clone();
        junk[20..24].copy_from_slice(b"{{{{");
        assert_eq!(kind(import_glb(&junk)), StudioErrorKind::InvalidFormat);
    }
}
