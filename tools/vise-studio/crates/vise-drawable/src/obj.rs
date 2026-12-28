//! Wavefront OBJ in Z-up metres. Normals and the AABB are computed here.

use vise_studio_api::{MeshBuffers, StudioError, StudioResult};

/// Load a mesh from OBJ text. Positions stay Z-up. Faces with more than three
/// corners become a triangle fan. Vertex normals are rebuilt from the faces.
pub fn parse_obj_to_mesh(obj_text: &str, name: &str) -> StudioResult<MeshBuffers> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uvs_src: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut out_pos: Vec<[f32; 3]> = Vec::new();
    let mut out_uv: Vec<[f32; 2]> = Vec::new();
    let mut material = String::new();
    let mut saw_face = false;

    for (line_no, raw) in obj_text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let tag = parts.next().unwrap_or("");
        match tag {
            "v" => {
                let x = num(parts.next(), line_no, "x")?;
                let y = num(parts.next(), line_no, "y")?;
                let z = num(parts.next(), line_no, "z")?;
                positions.push([x, y, z]);
            }
            "vt" => {
                let u = num(parts.next(), line_no, "u")?;
                let v = num(parts.next(), line_no, "v")?;
                uvs_src.push([u, v]);
            }
            "usemtl" => {
                material = parts.next().unwrap_or("").to_string();
            }
            "f" => {
                saw_face = true;
                let corners: Vec<&str> = parts.collect();
                if corners.len() < 3 {
                    return Err(StudioError::invalid_format(format!(
                        "face on line {} needs 3 corners",
                        line_no + 1
                    )));
                }
                let mut face_idx = Vec::with_capacity(corners.len());
                for corner in corners {
                    face_idx.push(push_corner(
                        corner,
                        line_no,
                        &positions,
                        &uvs_src,
                        &mut out_pos,
                        &mut out_uv,
                    )?);
                }
                for i in 1..face_idx.len() - 1 {
                    indices.push(face_idx[0]);
                    indices.push(face_idx[i]);
                    indices.push(face_idx[i + 1]);
                }
            }
            _ => {}
        }
    }

    if positions.is_empty() || !saw_face {
        return Err(StudioError::invalid_format(
            "OBJ needs positions and at least one face",
        ));
    }
    if out_uv.len() != out_pos.len() {
        out_uv.clear();
    }
    let normals = face_normals(&out_pos, &indices);
    let (aabb_min, aabb_max) = aabb_of(&out_pos);
    Ok(MeshBuffers {
        name: name.to_string(),
        material,
        lod: 0,
        positions: out_pos,
        normals,
        uvs: out_uv,
        indices,
        joints: Vec::new(),
        weights: Vec::new(),
        aabb_min,
        aabb_max,
    })
}

/// Write a mesh as Z-up OBJ. One `v`/`vn`/`vt` per vertex, triangles only.
pub fn mesh_to_obj(mesh: &MeshBuffers) -> String {
    let mut out = String::new();
    if !mesh.name.is_empty() {
        out.push_str("o ");
        out.push_str(&one_token(&mesh.name));
        out.push('\n');
    }
    if !mesh.material.is_empty() {
        out.push_str("usemtl ");
        out.push_str(&one_token(&mesh.material));
        out.push('\n');
    }
    for p in &mesh.positions {
        out.push_str(&format!("v {} {} {}\n", fmt_f(p[0]), fmt_f(p[1]), fmt_f(p[2])));
    }
    let normals = if mesh.normals.len() == mesh.positions.len() {
        mesh.normals.clone()
    } else {
        face_normals(&mesh.positions, &mesh.indices)
    };
    for n in &normals {
        out.push_str(&format!("vn {} {} {}\n", fmt_f(n[0]), fmt_f(n[1]), fmt_f(n[2])));
    }
    let has_uv = mesh.uvs.len() == mesh.positions.len();
    if has_uv {
        for uv in &mesh.uvs {
            out.push_str(&format!("vt {} {}\n", fmt_f(uv[0]), fmt_f(uv[1])));
        }
    }
    for tri in mesh.indices.chunks(3) {
        if tri.len() < 3 {
            break;
        }
        out.push('f');
        for index in tri {
            let i = index + 1;
            if has_uv {
                out.push_str(&format!(" {i}/{i}/{i}"));
            } else {
                out.push_str(&format!(" {i}//{i}"));
            }
        }
        out.push('\n');
    }
    out
}

/// Procedural viewport props: `"cube"`, `"vehicle_proxy"`, `"pillar"`.
pub fn make_calibration_prop_mesh(kind: &str) -> MeshBuffers {
    match kind {
        "cube" => solid_box("calib_cube", "calib", [-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]),
        "pillar" => solid_box("calib_pillar", "calib", [-0.2, -0.2, 0.0], [0.2, 0.2, 2.5]),
        "vehicle_proxy" => vehicle_proxy(),
        other => MeshBuffers {
            name: format!("unknown:{other}"),
            material: String::new(),
            lod: 0,
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            indices: Vec::new(),
            joints: Vec::new(),
            weights: Vec::new(),
            aabb_min: [0.0; 3],
            aabb_max: [0.0; 3],
        },
    }
}

fn vehicle_proxy() -> MeshBuffers {
    let body = solid_box("body", "body", [-0.9, -2.2, 0.25], [0.9, 2.2, 0.85]);
    let cabin = solid_box("cabin", "glass", [-0.75, -0.4, 0.85], [0.75, 1.3, 1.55]);
    merge_meshes("calib_vehicle_proxy", "proxy", &body, &cabin)
}

fn merge_meshes(name: &str, material: &str, a: &MeshBuffers, b: &MeshBuffers) -> MeshBuffers {
    let mut positions = a.positions.clone();
    let mut normals = a.normals.clone();
    let mut uvs = a.uvs.clone();
    let mut indices = a.indices.clone();
    let base = positions.len() as u32;
    positions.extend_from_slice(&b.positions);
    normals.extend_from_slice(&b.normals);
    uvs.extend_from_slice(&b.uvs);
    indices.extend(b.indices.iter().map(|i| i + base));
    let (aabb_min, aabb_max) = aabb_of(&positions);
    MeshBuffers {
        name: name.to_string(),
        material: material.to_string(),
        lod: 0,
        positions,
        normals,
        uvs,
        indices,
        joints: Vec::new(),
        weights: Vec::new(),
        aabb_min,
        aabb_max,
    }
}

fn solid_box(name: &str, material: &str, lo: [f32; 3], hi: [f32; 3]) -> MeshBuffers {
    let faces: [([f32; 3], [([f32; 3], [f32; 2]); 4]); 6] = [
        (
            [0.0, 0.0, 1.0],
            [
                ([lo[0], lo[1], hi[2]], [0.0, 0.0]),
                ([hi[0], lo[1], hi[2]], [1.0, 0.0]),
                ([hi[0], hi[1], hi[2]], [1.0, 1.0]),
                ([lo[0], hi[1], hi[2]], [0.0, 1.0]),
            ],
        ),
        (
            [0.0, 0.0, -1.0],
            [
                ([hi[0], lo[1], lo[2]], [0.0, 0.0]),
                ([lo[0], lo[1], lo[2]], [1.0, 0.0]),
                ([lo[0], hi[1], lo[2]], [1.0, 1.0]),
                ([hi[0], hi[1], lo[2]], [0.0, 1.0]),
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [
                ([hi[0], lo[1], lo[2]], [0.0, 0.0]),
                ([hi[0], hi[1], lo[2]], [1.0, 0.0]),
                ([hi[0], hi[1], hi[2]], [1.0, 1.0]),
                ([hi[0], lo[1], hi[2]], [0.0, 1.0]),
            ],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                ([lo[0], hi[1], lo[2]], [0.0, 0.0]),
                ([lo[0], lo[1], lo[2]], [1.0, 0.0]),
                ([lo[0], lo[1], hi[2]], [1.0, 1.0]),
                ([lo[0], hi[1], hi[2]], [0.0, 1.0]),
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [
                ([lo[0], hi[1], lo[2]], [0.0, 0.0]),
                ([lo[0], hi[1], hi[2]], [1.0, 0.0]),
                ([hi[0], hi[1], hi[2]], [1.0, 1.0]),
                ([hi[0], hi[1], lo[2]], [0.0, 1.0]),
            ],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                ([hi[0], lo[1], lo[2]], [0.0, 0.0]),
                ([hi[0], lo[1], hi[2]], [1.0, 0.0]),
                ([lo[0], lo[1], hi[2]], [1.0, 1.0]),
                ([lo[0], lo[1], lo[2]], [0.0, 1.0]),
            ],
        ),
    ];
    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut uvs = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (normal, corners) in faces {
        let base = positions.len() as u32;
        for (pos, uv) in corners {
            positions.push(pos);
            normals.push(normal);
            uvs.push(uv);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    MeshBuffers {
        name: name.to_string(),
        material: material.to_string(),
        lod: 0,
        positions,
        normals,
        uvs,
        indices,
        joints: Vec::new(),
        weights: Vec::new(),
        aabb_min: lo,
        aabb_max: hi,
    }
}

fn push_corner(
    corner: &str,
    line_no: usize,
    positions: &[[f32; 3]],
    uvs_src: &[[f32; 2]],
    out_pos: &mut Vec<[f32; 3]>,
    out_uv: &mut Vec<[f32; 2]>,
) -> StudioResult<u32> {
    let mut bits = corner.split('/');
    let vi = resolve_index(bits.next().unwrap_or(""), positions.len(), line_no, "position")?;
    let vt = bits.next().unwrap_or("");
    let pos = positions[vi];
    let uv = if vt.is_empty() {
        None
    } else {
        let ui = resolve_index(vt, uvs_src.len(), line_no, "uv")?;
        Some(uvs_src[ui])
    };
    let slot = out_pos.len() as u32;
    out_pos.push(pos);
    if let Some(uv) = uv {
        if out_uv.len() == out_pos.len() - 1 {
            out_uv.push(uv);
        }
    }
    Ok(slot)
}

fn resolve_index(token: &str, len: usize, line_no: usize, what: &str) -> StudioResult<usize> {
    if token.is_empty() {
        return Err(StudioError::invalid_format(format!(
            "missing {what} index on line {}",
            line_no + 1
        )));
    }
    let raw: i32 = token.parse().map_err(|_| {
        StudioError::invalid_format(format!("bad {what} index on line {}", line_no + 1))
    })?;
    let idx = if raw > 0 {
        raw as usize - 1
    } else if raw < 0 {
        len.wrapping_add(raw as usize)
    } else {
        return Err(StudioError::invalid_format(format!(
            "zero {what} index on line {}",
            line_no + 1
        )));
    };
    if idx >= len {
        return Err(StudioError::out_of_bounds(format!(
            "{what} index {raw} on line {}",
            line_no + 1
        )));
    }
    Ok(idx)
}

fn num(token: Option<&str>, line_no: usize, axis: &str) -> StudioResult<f32> {
    let token = token.ok_or_else(|| {
        StudioError::invalid_format(format!("line {} is missing {axis}", line_no + 1))
    })?;
    let value: f32 = token.parse().map_err(|_| {
        StudioError::invalid_format(format!("line {} has a bad {axis}", line_no + 1))
    })?;
    if !value.is_finite() {
        return Err(StudioError::invalid_format(format!(
            "line {} {axis} is not finite",
            line_no + 1
        )));
    }
    Ok(value)
}

pub(crate) fn face_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; positions.len()];
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= positions.len() || b >= positions.len() || c >= positions.len() {
            continue;
        }
        let n = cross(sub(positions[b], positions[a]), sub(positions[c], positions[a]));
        acc[a] = add(acc[a], n);
        acc[b] = add(acc[b], n);
        acc[c] = add(acc[c], n);
    }
    acc.into_iter()
        .map(|n| {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len > 1.0e-8 {
                [n[0] / len, n[1] / len, n[2] / len]
            } else {
                [0.0, 0.0, 1.0]
            }
        })
        .collect()
}

pub(crate) fn aabb_of(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    if positions.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    for p in positions {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(i) => &line[..i],
        None => line,
    }
}

fn one_token(text: &str) -> String {
    text.split_whitespace().next().unwrap_or("mesh").to_string()
}

fn fmt_f(v: f32) -> String {
    let mut s = format!("{v:.6}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".to_string();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obj_round_trip_normals_and_aabb() {
        let src = "\
o box
usemtl paint
v 0 0 0
v 1 0 0
v 0 1 0
v 0 0 1
vt 0 0
vt 1 0
vt 0 1
f 1/1 2/2 3/3
f 1 2 4
";
        let mesh = parse_obj_to_mesh(src, "box").unwrap();
        assert_eq!(mesh.name, "box");
        assert_eq!(mesh.material, "paint");
        assert_eq!(mesh.indices.len(), 6);
        assert_eq!(mesh.positions.len(), 6);
        assert_eq!(mesh.normals.len(), mesh.positions.len());
        for n in &mesh.normals {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 1.0e-5, "{len}");
        }
        assert_eq!(mesh.aabb_min, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.aabb_max, [1.0, 1.0, 1.0]);
        let again = parse_obj_to_mesh(&mesh_to_obj(&mesh), "box").unwrap();
        assert_eq!(again.positions, mesh.positions);
        assert_eq!(again.indices.len(), mesh.indices.len());
        for (a, b) in again.normals.iter().zip(mesh.normals.iter()) {
            for k in 0..3 {
                assert!((a[k] - b[k]).abs() < 1.0e-4);
            }
        }
    }

    #[test]
    fn calibration_props_have_outward_normals() {
        for kind in ["cube", "pillar", "vehicle_proxy"] {
            let mesh = make_calibration_prop_mesh(kind);
            assert!(mesh.positions.len() >= 24, "{kind}");
            assert_eq!(mesh.normals.len(), mesh.positions.len());
            assert_eq!(mesh.uvs.len(), mesh.positions.len());
            assert_eq!(mesh.indices.len() % 3, 0);
            let (lo, hi) = aabb_of(&mesh.positions);
            assert_eq!(mesh.aabb_min, lo);
            assert_eq!(mesh.aabb_max, hi);
            let text = mesh_to_obj(&mesh);
            let back = parse_obj_to_mesh(&text, kind).unwrap();
            assert_eq!(back.aabb_min, mesh.aabb_min);
            assert_eq!(back.aabb_max, mesh.aabb_max);
            assert_eq!(back.indices.len(), mesh.indices.len());
        }
        let cube = make_calibration_prop_mesh("cube");
        assert_eq!(cube.aabb_min, [-0.5, -0.5, -0.5]);
        assert_eq!(cube.aabb_max, [0.5, 0.5, 0.5]);
        assert!(cube.normals.contains(&[0.0, 0.0, 1.0]));
        let pillar = make_calibration_prop_mesh("pillar");
        assert_eq!(pillar.aabb_min, [-0.2, -0.2, 0.0]);
        assert_eq!(pillar.aabb_max, [0.2, 0.2, 2.5]);
        let car = make_calibration_prop_mesh("vehicle_proxy");
        assert!(car.aabb_max[1] > 2.0);
        assert!(car.aabb_max[2] > 1.4);
        let unknown = make_calibration_prop_mesh("teapot");
        assert!(unknown.positions.is_empty());
    }
}
