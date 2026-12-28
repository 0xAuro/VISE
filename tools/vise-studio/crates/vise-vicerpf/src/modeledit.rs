//! The other direction of `convert` for models: the `.glb` it wrote (`<entry>.glb`), edited, back into the
//! drawable resource it came from (`.zdr`, `.zdd`, `.zft`). The original entry is the template: only the
//! vertex values the file changes are written, and an unedited file gives the entry's own bytes.
//!
//! What goes back, for geometries whose triangles are the ones `convert` wrote (the same vertices and
//! the same triangles, the vertices in the same order or in another one that the triangles show):
//! - positions, quantized again; where a new position leaves the range of the buffer's offsets and scales
//!   (`positions`: +0x60 and +0x70 of the vertex data) those are fitted again, per axis;
//! - normals, in the slot's own format (the octahedral 32-bit form, the three 10-bit fields, floats);
//! - the first set of texture coordinates (16-bit integers, 8192 a texture, or floats);
//! - the bounds: the model's boxes, the drawable's box and sphere, and each meshlet's radius (widened by
//!   what its vertices moved).
//!
//! What is refused, with what to do: a changed number of vertices or triangles (the topology), a missing
//! or an added mesh, another material, another skeleton. Bone numbers and weights, tangents, colours and
//! the lower levels of detail are left as the entry has them. Only a tangent in the normal's own word turns
//! with the normal.
//!
//! shortcut: a meshlet's other culling values (its centre and its cone) are not known (docs/FORMAT.md,
//! "Meshlets"), so they stay; a vertex moved far from its meshlet's old sphere may be culled early.

use crate::model::{self, Drawable, R};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A glTF binary read: its JSON and its first binary chunk.
struct Gltf {
    doc: Value,
    bin: Vec<u8>,
}

/// A primitive of the file, in the game's axes with its node's transform applied.
struct Prim {
    /// What the file says it is: the extras `convert` wrote, else the material's name.
    drawable: Option<usize>,
    geometry: Option<usize>,
    material: Option<String>,
    mesh: String,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    /// `TEXCOORD_1` and on, each empty where the file has none.
    more_uvs: Vec<Vec<[f32; 2]>>,
    indices: Vec<u32>,
}

impl Gltf {
    fn parse(b: &[u8]) -> Result<Gltf> {
        ensure!(b.len() >= 20 && &b[..4] == b"glTF", "not a glTF binary: in Blender, export as glTF Binary (.glb)");
        let (mut doc, mut bin, mut at) = (None, None, 12);
        while at + 8 <= b.len() {
            let n = u32::from_le_bytes(b[at..at + 4].try_into()?) as usize;
            let body = b.get(at + 8..at + 8 + n).context("the glTF file is cut short")?;
            match &b[at + 4..at + 8] {
                b"JSON" if doc.is_none() => doc = Some(serde_json::from_slice(body).context("the glTF JSON does not read")?),
                b"BIN\0" if bin.is_none() => bin = Some(body.to_vec()),
                _ => {}
            }
            at += 8 + n.next_multiple_of(4);
        }
        Ok(Gltf { doc: doc.context("no JSON chunk")?, bin: bin.unwrap_or_default() })
    }

    /// An accessor's values, flat: `components` of each element, ints and normalized ints as numbers.
    fn accessor(&self, i: usize) -> Result<(Vec<f64>, usize)> {
        let a = self.doc["accessors"].get(i).with_context(|| format!("accessor {i} is missing"))?;
        ensure!(a["sparse"].is_null(), "accessor {i} is sparse: export without sparse accessors");
        let comps = match a["type"].as_str().unwrap_or_default() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            t => bail!("accessor {i} has the type {t}"),
        };
        let (n, ty) = (a["count"].as_u64().unwrap_or(0) as usize, a["componentType"].as_u64().unwrap_or(0));
        let size = match ty {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            t => bail!("accessor {i} has the component type {t}"),
        };
        let norm = a["normalized"].as_bool().unwrap_or(false);
        let v = self.doc["bufferViews"].get(a["bufferView"].as_u64().context("an accessor without a buffer view")? as usize).context("buffer view is missing")?;
        let stride = v["byteStride"].as_u64().map_or(comps * size, |s| s as usize);
        let base = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let mut out = Vec::with_capacity(n * comps);
        for e in 0..n {
            for c in 0..comps {
                let at = base + e * stride + c * size;
                let b = self.bin.get(at..at + size).context("accessor past the end of the binary chunk")?;
                out.push(match (ty, norm) {
                    (5126, _) => f32::from_le_bytes(b.try_into()?) as f64,
                    (5125, _) => u32::from_le_bytes(b.try_into()?) as f64,
                    (5123, false) => u16::from_le_bytes(b.try_into()?) as f64,
                    (5123, true) => u16::from_le_bytes(b.try_into()?) as f64 / 65535.0,
                    (5121, false) => b[0] as f64,
                    (5121, true) => b[0] as f64 / 255.0,
                    (5122, false) => i16::from_le_bytes(b.try_into()?) as f64,
                    (5122, true) => (i16::from_le_bytes(b.try_into()?) as f64 / 32767.0).max(-1.0),
                    (_, false) => b[0] as i8 as f64,
                    (_, true) => (b[0] as i8 as f64 / 127.0).max(-1.0),
                });
            }
        }
        Ok((out, comps))
    }

    /// The world matrix of each node that has a mesh, with whether it has a skin (a skinned mesh stays
    /// where its bones put it: its node's matrix does not count).
    fn mesh_nodes(&self) -> Result<Vec<(usize, [f64; 16], bool)>> {
        let nodes = self.doc["nodes"].as_array().context("no nodes")?;
        let scene = self.doc["scene"].as_u64().unwrap_or(0) as usize;
        let roots: Vec<usize> = match self.doc["scenes"].get(scene) {
            Some(s) => s["nodes"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|n| n as usize).collect(),
            None => (0..nodes.len()).collect(),
        };
        let (mut out, mut stack) = (Vec::new(), roots.into_iter().map(|n| (n, IDENTITY, 0)).collect::<Vec<_>>());
        while let Some((n, parent, depth)) = stack.pop() {
            ensure!(depth < 256, "nodes nested more than 256 deep");
            let node = nodes.get(n).with_context(|| format!("node {n} is missing"))?;
            let world = mul(&parent, &local(node));
            if let Some(m) = node["mesh"].as_u64() {
                out.push((m as usize, world, !node["skin"].is_null()));
            }
            stack.extend(node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|c| (c as usize, world, depth + 1)));
        }
        Ok(out)
    }

    /// Every triangle primitive of the scene's meshes.
    fn primitives(&self) -> Result<Vec<Prim>> {
        let meshes = self.doc["meshes"].as_array().context("no meshes")?;
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (m, world, skinned) in self.mesh_nodes()? {
            let mesh = meshes.get(m).with_context(|| format!("mesh {m} is missing"))?;
            let mname = mesh["name"].as_str().map_or(format!("mesh {m}"), str::to_string);
            ensure!(seen.insert(m), "the mesh {mname} is used by more than one node (a linked duplicate): make each mesh its own, or delete the copy");
            for (pi, p) in mesh["primitives"].as_array().into_iter().flatten().enumerate() {
                let what = format!("{mname}, primitive {pi}");
                ensure!(p["mode"].as_u64().unwrap_or(4) == 4, "{what}: only triangles are taken (its mode is {})", p["mode"]);
                let at = |name: &str| p["attributes"][name].as_u64().map(|a| a as usize);
                let (pos, _) = self.accessor(at("POSITION").with_context(|| format!("{what}: no positions"))?)?;
                let (indices, _) = self.accessor(p["indices"].as_u64().with_context(|| format!("{what}: no triangle indices"))? as usize)?;
                let n = pos.len() / 3;
                ensure!(indices.len() % 3 == 0 && indices.iter().all(|&i| (i as usize) < n), "{what}: its triangles do not fit its vertices");
                let normals = match at("NORMAL") {
                    Some(a) => self.accessor(a)?.0.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(),
                    None => Vec::new(),
                };
                let uv_set = |set: usize| -> Result<Vec<[f32; 2]>> {
                    Ok(match at(&format!("TEXCOORD_{set}")) {
                        Some(a) => self.accessor(a)?.0.chunks_exact(2).map(|c| [c[0] as f32, c[1] as f32]).collect(),
                        None => Vec::new(),
                    })
                };
                let uvs = uv_set(0)?;
                let more_uvs = (1..model::UV_SETS).map(uv_set).collect::<Result<_>>()?;
                // the node's matrix on the positions, its inverse transpose on the normals; then glTF's axes
                // (Y up) back to the game's (Z up): the inverse of what `convert` wrote
                let normal_m = inverse_transpose3(&world);
                let ident = skinned || world == IDENTITY;
                let to_game = |v: [f32; 3]| [v[0], -v[2], v[1]];
                let positions = pos
                    .chunks_exact(3)
                    .map(|c| {
                        let v = if ident { [c[0], c[1], c[2]] } else { (0..3).map(|r| world[r] * c[0] + world[4 + r] * c[1] + world[8 + r] * c[2] + world[12 + r]).collect::<Vec<_>>().try_into().unwrap() };
                        to_game([v[0] as f32, v[1] as f32, v[2] as f32])
                    })
                    .collect();
                let normals = normals
                    .into_iter()
                    .map(|v: [f32; 3]| {
                        let v = if ident { v.map(f64::from) } else { (0..3).map(|r| normal_m[r] * v[0] as f64 + normal_m[3 + r] * v[1] as f64 + normal_m[6 + r] * v[2] as f64).collect::<Vec<_>>().try_into().unwrap() };
                        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                        to_game(if l > 0.0 { [(v[0] / l) as f32, (v[1] / l) as f32, (v[2] / l) as f32] } else { [0.0; 3] })
                    })
                    .collect();
                let x = &p["extras"]["vicerpf"];
                let material = p["material"].as_u64().and_then(|m| self.doc["materials"].get(m as usize)).and_then(|m| m["name"].as_str()).map(str::to_string);
                out.push(Prim {
                    drawable: x["drawable"].as_u64().map(|d| d as usize),
                    geometry: x["geometry"].as_u64().map(|d| d as usize),
                    material,
                    mesh: what,
                    positions,
                    normals,
                    uvs,
                    more_uvs,
                    indices: indices.into_iter().map(|i| i as u32).collect(),
                });
            }
        }
        Ok(out)
    }
}

const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `a` after `b`, 4x4 matrices by columns.
fn mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut c = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            c[col * 4 + row] = (0..4).map(|k| a[k * 4 + row] * b[col * 4 + k]).sum();
        }
    }
    c
}

/// A node's own matrix: `matrix`, or translation, rotation (quaternion) and scale.
fn local(n: &Value) -> [f64; 16] {
    let f = |k: &str, d: &[f64]| -> Vec<f64> { n[k].as_array().map_or(d.to_vec(), |a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect()) };
    let m = f("matrix", &[]);
    if let Ok(m) = <[f64; 16]>::try_from(m) {
        return m;
    }
    let (t, q, s) = (f("translation", &[0.0; 3]), f("rotation", &[0.0, 0.0, 0.0, 1.0]), f("scale", &[1.0; 3]));
    if t.len() != 3 || q.len() != 4 || s.len() != 3 {
        return IDENTITY;
    }
    let l = q.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    let (x, y, z, w) = (q[0] / l, q[1] / l, q[2] / l, q[3] / l);
    [
        (1.0 - 2.0 * (y * y + z * z)) * s[0], (2.0 * (x * y + z * w)) * s[0], (2.0 * (x * z - y * w)) * s[0], 0.0,
        (2.0 * (x * y - z * w)) * s[1], (1.0 - 2.0 * (x * x + z * z)) * s[1], (2.0 * (y * z + x * w)) * s[1], 0.0,
        (2.0 * (x * z + y * w)) * s[2], (2.0 * (y * z - x * w)) * s[2], (1.0 - 2.0 * (x * x + y * y)) * s[2], 0.0,
        t[0], t[1], t[2], 1.0,
    ]
}

/// The inverse transpose of the upper 3x3 of `m`, by columns; the matrix itself when it has no inverse.
fn inverse_transpose3(m: &[f64; 16]) -> [f64; 9] {
    let a = |r: usize, c: usize| m[c * 4 + r];
    let cof = |r: usize, c: usize| {
        let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
        a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1)
    };
    let det = a(0, 0) * cof(0, 0) + a(0, 1) * cof(0, 1) + a(0, 2) * cof(0, 2);
    if det.abs() < 1e-18 {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }
    // the cofactor matrix over the determinant is the inverse transpose; by columns: [c * 3 + r]
    let mut out = [0.0; 9];
    for c in 0..3 {
        for r in 0..3 {
            out[c * 3 + r] = cof(r, c) / det;
        }
    }
    out
}

/// Which geometry (drawable, geometry) a primitive stands for: the numbers `convert` wrote into it, else
/// the ones its material's name has (Blender keeps those; the numbers it drops), the triangle count telling
/// apart geometries of one shader.
fn identify(p: &Prim, ds: &[Drawable], taken: &BTreeSet<(usize, usize)>) -> Result<(usize, usize)> {
    if let (Some(d), Some(g)) = (p.drawable, p.geometry) {
        return Ok((d, g));
    }
    let name = p.material.as_deref().with_context(|| format!("{}: it has no material, so what it is cannot be told. Export from the file `convert` wrote and keep its materials", p.mesh))?;
    let rest = name.strip_prefix("drawable").and_then(|r| r.split_once("_shader"));
    let (di, shader) = match rest.and_then(|(d, s)| Some((d.parse::<usize>().ok()?, s))) {
        Some(x) => x,
        None => bail!("{}: its material {name} is not one `convert` wrote (drawable<N>_shader<M>), so this is not a mesh of the entry. A material change is not handled: change a texture with its .png in <entry>.ztd, or give the mesh its old material back", p.mesh),
    };
    let (shader, geometry) = match shader.split_once('_') {
        Some((s, g)) => (s.parse::<usize>().ok(), g.parse::<usize>().ok()),
        None => (shader.parse::<usize>().ok(), None),
    };
    // past the entry's own drawables: the wheels of a vehicle, which are other entries
    let Some(d) = ds.get(di) else { return Ok((di, usize::MAX)) };
    if let Some(g) = geometry {
        return Ok((di, g));
    }
    let shader = shader.with_context(|| format!("{}: material {name} is not one `convert` wrote", p.mesh))?;
    let of: Vec<usize> = (0..d.geometries.len()).filter(|&g| d.geometries[g].shader == shader && !d.geometries[g].positions.is_empty() && !taken.contains(&(di, g))).collect();
    match &of[..] {
        [g] => Ok((di, *g)),
        [] => bail!("{}: drawable {di} has no geometry of shader {shader} that is not another mesh's: it is a new mesh, and new geometry is not handled", p.mesh),
        _ => {
            let by_count: Vec<usize> = of.iter().copied().filter(|&g| d.geometries[g].indices.len() == p.indices.len()).collect();
            match &by_count[..] {
                [g] => Ok((di, *g)),
                _ => bail!("{}: drawable {di}'s geometries {of:?} use shader {shader}, and the file does not say which this is: export again, keeping the primitives' extras, or give each geometry its own material", p.mesh),
            }
        }
    }
}

/// For each vertex of the entry, the vertex of the primitive that stands for it: the triangles are the same
/// list in the same order, so what a corner is in one is what it is in the other. The primitive may hold the
/// vertices in another order, and more of them (Blender writes a vertex again where its normal or texture
/// coordinates differ between faces); the copies of one vertex must be at one place. None for a vertex no
/// triangle uses.
fn order(p: &Prim, old: &model::Geometry, what: &str) -> Result<Vec<Option<usize>>> {
    ensure!(
        p.indices.len() == old.indices.len(),
        "{what}: it has {} triangles, and the entry's has {}. Changing the number of triangles is not handled yet: move, sculpt and paint vertices, but do not add or delete faces (in Blender: no loop cuts, no extrude, no deleting faces, no remove doubles)",
        p.indices.len() / 3,
        old.indices.len() / 3
    );
    let (lo, hi) = bounds(&old.positions);
    let tol = 1e-4 * (0..3).map(|k| hi[k] - lo[k]).fold(0.0f32, f32::max) + 1e-6;
    let mut from_old: Vec<Option<usize>> = vec![None; old.positions.len()];
    for (&new, &was) in p.indices.iter().zip(&old.indices) {
        let (new, was) = (new as usize, was as usize);
        match from_old[was] {
            None => from_old[was] = Some(new),
            Some(first) => ensure!(
                p.positions[first].iter().zip(p.positions[new]).all(|(a, b)| (a - b).abs() <= tol),
                "{what}: its triangles are not the entry's (the faces were changed or came out in another order): edit the vertices of the mesh as it was exported, without changing its faces"
            ),
        }
    }
    Ok(from_old)
}

/// The skeleton of the file is the entry's: as many skins, the same bones by name, none moved.
fn check_skeleton(g: &Gltf, ds: &[Drawable]) -> Result<()> {
    let want: Vec<&Drawable> = ds.iter().filter(|d| !d.bones.is_empty()).collect();
    let skins = g.doc["skins"].as_array().map_or(&[][..], |s| &s[..]);
    ensure!(skins.len() >= want.len(), "the file has {} skins and the entry {} skeletons: a different skeleton is not handled; keep the armature `convert` wrote", skins.len(), want.len());
    let nodes = g.doc["nodes"].as_array().context("no nodes")?;
    for (d, skin) in want.iter().zip(skins) {
        let joints: Vec<usize> = skin["joints"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(|j| j as usize).collect();
        ensure!(joints.len() == d.bones.len(), "the skeleton has {} bones in the file and {} in the entry: new or deleted bones are not handled; keep the armature `convert` wrote", joints.len(), d.bones.len());
        let by_name: BTreeMap<&str, &Value> = joints.iter().filter_map(|&j| nodes.get(j)).filter_map(|n| Some((n["name"].as_str()?, n))).collect();
        for b in &d.bones {
            let name = if b.name.is_empty() { format!("{:08x}", b.hash) } else { b.name.clone() };
            let n = by_name.get(name.as_str()).with_context(|| format!("the bone {name} is not in the file: renamed or deleted bones are not handled; keep the armature `convert` wrote"))?;
            let get = |k: &str, len: usize| n[k].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect::<Vec<_>>()).filter(|a| a.len() == len);
            let (t, s) = (get("translation", 3).unwrap_or(vec![0.0; 3]), get("scale", 3).unwrap_or(vec![1.0; 3]));
            let want_t = [b.translation[0], b.translation[2], -b.translation[1]];
            let want_s = [b.scale[0], b.scale[2], b.scale[1]];
            let far = |a: &[f64], b: [f32; 3]| a.iter().zip(b).any(|(a, b)| (a - b as f64).abs() > 1e-3 + 1e-3 * b.abs() as f64);
            ensure!(!far(&t, want_t) && !far(&s, want_s), "the bone {name} was moved or scaled: a different skeleton is not handled; edit the mesh, not the armature");
        }
    }
    Ok(())
}

// ---- values in the vertex data -----------------------------------------------------------------

/// The octahedral map of a unit vector: x and y in -1..1 (the form `model::normals` unfolds).
pub fn oct(n: [f32; 3]) -> [f32; 2] {
    let l = n[0].abs() + n[1].abs() + n[2].abs();
    if l == 0.0 {
        return [0.0, 0.0];
    }
    let (x, y) = (n[0] / l, n[1] / l);
    if n[2] >= 0.0 {
        [x, y]
    } else {
        let s = |v: f32| if v >= 0.0 { 1.0 } else { -1.0 };
        [(1.0 - y.abs()) * s(x), (1.0 - x.abs()) * s(y)]
    }
}

/// A unit vector from its octahedral map: what `model::normals` does with the fields.
pub fn unoct(p: [f32; 2]) -> [f32; 3] {
    let (x, y) = (p[0], p[1]);
    let z = 1.0 - x.abs() - y.abs();
    let fold = (-z).max(0.0);
    let v = [x - fold.copysign(x), y - fold.copysign(y), z];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

/// A field of `bits` bits for a value of -1 to 1 (`v / max * 2 - 1` is the way back).
fn field(v: f32, bits: u32) -> u32 {
    let max = ((1u32 << bits) - 1) as f32;
    ((v.clamp(-1.0, 1.0) + 1.0) / 2.0 * max).round() as u32
}

/// The vertex normal word `w` of the slot's format with the normal `n` in it, the bits that are not the
/// fields kept; None for a format that is not known. Format 0x29, bit 31 set: 10-bit fields at bits 0 and
/// 10; clear: 8-bit fields at bits 0 and 8. Format 0x18: three 10-bit fields.
pub fn encode_normal(ty: u8, w: u32, n: [f32; 3]) -> Option<u32> {
    match ty {
        0x29 => {
            let (bits, keep) = if w >> 31 == 1 { (10, !0xF_FFFFu32) } else { (8, !0xFFFFu32) };
            let p = oct(n);
            Some(w & keep | field(p[0], bits) | field(p[1], bits) << bits)
        }
        0x18 => Some(w & !0x3FFF_FFFF | field(n[0], 10) | field(n[1], 10) << 10 | field(n[2], 10) << 20),
        _ => None,
    }
}

/// The word `w` of format 0x29 (bit 31 set, the normal in it) with the way U runs along the surface in bits 20 to 29, and
/// in bit 30 whether V runs along normal x tangent. The angle goes around the normal the word holds, 1024 steps a turn.
/// `tangent` is a direction, then a side below 0 where V runs along normal x tangent.
pub fn encode_tangent(w: u32, tangent: [f64; 4]) -> u32 {
    let [_, zero, quarter] = frame(w);
    let turn = dot(quarter, tangent).atan2(dot(zero, tangent)) / std::f64::consts::TAU;
    w & !(0x7FF << 20) | ((-turn * 1024.0).round() as i32 as u32 & 0x3FF) << 20 | ((tangent[3] < 0.0) as u32) << 30
}

/// The normal the word `w` of format 0x29 holds (bit 31 set), and the ways of the angle 0 and of a quarter turn around it.
fn frame(w: u32) -> [[f64; 3]; 3] {
    let part = |k: u32| (w >> (10 * k) & 0x3FF) as f32 / 1023.0 * 2.0 - 1.0;
    let [x, y, z] = unoct([part(0), part(1)]).map(f64::from);
    // two ways at right angles to the normal, without a square root (Duff and others, 2017)
    let s = if z >= 0.0 { 1.0 } else { -1.0 };
    let a = -1.0 / (s + z);
    let b = x * y * a;
    [[x, y, z], [1.0 + s * x * x * a, s * b, -s * x], [b, s + y * y * a, -y]]
}

/// The first three numbers of `a` and `b`.
fn dot<const N: usize>(a: [f64; 3], b: [f64; N]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The word `w`, which holds a new normal, with the tangent of the word `was` turned the same way as the normal. The
/// angle alone would not do: it counts from a way that itself depends on the normal. A normal that now points to the
/// other side is a surface turned over: U and V keep their ways along it, so V changes its side of normal x tangent.
fn carry_tangent(was: u32, w: u32) -> u32 {
    let [n, zero, quarter] = frame(was);
    let (sin, cos) = ((was >> 20 & 0x3FF) as f64 / -1024.0 * std::f64::consts::TAU).sin_cos();
    let t: [f64; 3] = std::array::from_fn(|k| zero[k] * cos + quarter[k] * sin);
    let new = frame(w)[0];
    let over = dot(n, new) < 0.0;
    let to = if over { new.map(|v| -v) } else { new };
    // the shortest turn from n to `to`, of a way at right angles to n
    let f = dot(t, to) / (1.0 + dot(n, to));
    let [x, y, z] = std::array::from_fn(|k| t[k] - f * (n[k] + to[k]));
    encode_tangent(w, [x, y, z, if (was >> 30 & 1 == 1) != over { -1.0 } else { 1.0 }])
}

/// How the position fields are laid out: the axis (0 x, 1 y, 2 z) each of the three fields holds, from the
/// axis order word at +0x6C of the vertex data.
pub(crate) fn field_axes(mode: u32) -> Result<[usize; 3]> {
    Ok(match mode {
        0 => [2, 1, 0],
        1 => [2, 0, 1],
        2 => [0, 1, 2],
        m => bail!("position axis order {m} is not known"),
    })
}

pub(crate) const FIELD_MAX: [f64; 3] = [16_777_215.0, 16_777_215.0, 65_535.0];

pub(crate) fn fields(q: u64) -> [u64; 3] {
    [(q >> 8) & 0xFF_FFFF, ((q >> 32) & 0xFFFF) << 8 | (q & 0xFF), q >> 48]
}

pub(crate) fn pack(f: [u64; 3]) -> u64 {
    f[0] << 8 | (f[1] >> 8) << 32 | (f[1] & 0xFF) | f[2] << 48
}

/// The field a value takes with offset `o` and scale `s`, and whether it fell outside the field's range.
fn quantize(v: f32, k: usize, o: f32, s: f32) -> (u64, bool) {
    let q = ((v as f64 - o as f64) / s as f64).round();
    (q.clamp(0.0, FIELD_MAX[k]) as u64, q < -0.5 || q > FIELD_MAX[k] + 0.5)
}

fn unquantize(q: u64, o: f32, s: f32) -> f32 {
    q as f32 * s + o
}

/// A position value is the entry's own when it differs by less than the field's half step, or by what another
/// program's float arithmetic adds (3e-6 of the geometry's size: 0.01 mm in a model of 4 m).
fn same(a: f32, b: f32, s: f32, size: f32) -> bool {
    (a - b).abs() <= 0.5 * s.abs() + 3e-6 * size
}

/// Writes `pos` (the entry's `n` first vertices, in the entry's order) into the position stream of the vertex
/// data at `vd`, declaration `decl`, vertex buffer `vb`. Only a vertex that moved is written; offsets and scales
/// are fitted again, per axis, where a new position does not fit. Returns whether anything was written.
fn write_positions(out: &mut [u8], r: &R, vb: usize, vd: usize, decl: usize, old: &[[f32; 3]], pos: &[[f32; 3]]) -> Result<bool> {
    let (size, ty) = (r.d[decl + 0xD0], r.d[decl + 0x104]);
    let (start, n) = (r.u32(decl)? as usize, pos.len());
    let at = vd + start;
    let size3 = {
        let (lo, hi) = bounds(old);
        (0..3).map(|k| hi[k] - lo[k]).fold(0.0f32, f32::max)
    };
    match (size, ty) {
        (12, 6) => {
            let mut any = false;
            for i in (0..n).filter(|&i| pos[i].iter().zip(old[i]).any(|(a, b)| !same(*a, b, 0.0, size3))) {
                for k in 0..3 {
                    out[at + 12 * i + 4 * k..at + 12 * i + 4 * k + 4].copy_from_slice(&pos[i][k].to_le_bytes());
                }
                any = true;
            }
            Ok(any)
        }
        (8, 0x10) => {
            let bytes = r.u32(vb + 8)? as usize * (r.u16(vb + 0xC)? & 0xFFF) as usize;
            let end = (1..52).filter(|&s| r.d[decl + 0xD0 + s] != 0).filter_map(|s| r.u32(decl + 4 * s).ok()).map(|o| o as usize).filter(|&o| o > start).min().unwrap_or(bytes);
            let total = (end.saturating_sub(start)) / 8;
            ensure!(total >= n, "the vertex data holds {total} positions, fewer than the {n} the triangles use");
            let mut o = [r.f32(vd + 0x60)?, r.f32(vd + 0x64)?, r.f32(vd + 0x68)?];
            let mut s = [r.f32(vd + 0x70)?, r.f32(vd + 0x74)?, r.f32(vd + 0x78)?];
            let axes = field_axes(r.u32(vd + 0x6C)?)?;
            let raw: Vec<u64> = (0..total).map(|i| r.u64(at + 8 * i)).collect::<Result<_>>()?;
            // what each stored vertex is, as the reader decodes it (the ones past `n` no triangle uses too)
            let decoded = |i: usize, o: &[f32; 3], s: &[f32; 3]| -> [f32; 3] {
                let f = fields(raw[i]);
                let mut v = [0.0; 3];
                for k in 0..3 {
                    v[axes[k]] = unquantize(f[k], o[k], s[k]);
                }
                v
            };
            let (o0, s0) = (o, s);
            let value = |i: usize, k: usize| if i < n { pos[i][axes[k]] } else { decoded(i, &o0, &s0)[axes[k]] };
            // a field is fitted again when a vertex leaves its range
            let mut refit = [false; 3];
            for k in 0..3 {
                refit[k] = (0..n).any(|i| !same(pos[i][axes[k]], old[i][axes[k]], s[k], size3) && quantize(pos[i][axes[k]], k, o[k], s[k]).1);
            }
            let old_params = (o0, s0);
            for k in (0..3).filter(|&k| refit[k]) {
                let (lo, hi) = (0..total).map(|i| value(i, k)).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
                o[k] = lo;
                s[k] = if hi > lo { ((hi as f64 - lo as f64) / FIELD_MAX[k]) as f32 } else { s[k].max(1e-6) };
            }
            let mut any = refit.iter().any(|&b| b);
            for i in 0..total {
                let mut f = fields(raw[i]);
                let was = f;
                let old_value = if i < n { old[i] } else { decoded(i, &old_params.0, &old_params.1) };
                for k in 0..3 {
                    let a = axes[k];
                    if refit[k] {
                        // from the new value, or for a vertex that did not move from the old decode
                        let v = if i < n && !same(pos[i][a], old_value[a], old_params.1[k], size3) { pos[i][a] } else { old_value[a] };
                        f[k] = quantize(v, k, o[k], s[k]).0;
                    } else if i < n && !same(pos[i][a], old_value[a], s[k], size3) {
                        f[k] = quantize(pos[i][a], k, o[k], s[k]).0;
                    }
                }
                if f != was {
                    out[at + 8 * i..at + 8 * i + 8].copy_from_slice(&pack(f).to_le_bytes());
                    any = true;
                }
            }
            for k in 0..3 {
                out[vd + 0x60 + 4 * k..vd + 0x64 + 4 * k].copy_from_slice(&o[k].to_le_bytes());
                out[vd + 0x70 + 4 * k..vd + 0x74 + 4 * k].copy_from_slice(&s[k].to_le_bytes());
            }
            Ok(any)
        }
        (s, t) => bail!("positions of {s} bytes, format 0x{t:x}, are not handled"),
    }
}

/// Writes the normals `nor` (unit vectors, or zeros for none) of the first vertices into slot 4. A normal within a degree of
/// the entry's is left as it is. Where the normal's word holds the tangent too (no slot 9), that turns with the normal.
fn write_normals(out: &mut [u8], r: &R, vd: usize, decl: usize, old: &[[f32; 3]], nor: &[[f32; 3]]) -> Result<bool> {
    let (size, ty) = (r.d[decl + 0xD0 + 4], r.d[decl + 0x104 + 4]);
    if size == 0 || old.len() != nor.len() {
        return Ok(false);
    }
    let at = vd + r.u32(decl + 16)? as usize;
    let mut any = false;
    for (i, (n, was)) in nor.iter().zip(old).enumerate() {
        // a normal within a degree of the entry's is the entry's (another program's own rounding goes that far)
        let dot: f32 = n.iter().zip(was).map(|(a, b)| a * b).sum();
        if dot > 0.99985 || n.iter().all(|v| *v == 0.0) {
            continue;
        }
        match (size, ty) {
            (4, 0x29 | 0x18) => {
                let was = r.u32(at + 4 * i)?;
                let mut w = encode_normal(ty, was, *n).unwrap();
                if ty == 0x29 && was >> 31 == 1 && r.d[decl + 0xD0 + 9] == 0 {
                    w = carry_tangent(was, w);
                }
                out[at + 4 * i..at + 4 * i + 4].copy_from_slice(&w.to_le_bytes());
            }
            (12, 6) => (0..3).for_each(|k| out[at + 12 * i + 4 * k..at + 12 * i + 4 * k + 4].copy_from_slice(&n[k].to_le_bytes())),
            (s, t) => bail!("normals of {s} bytes, format 0x{t:x}, are not handled"),
        }
        any = true;
    }
    Ok(any)
}

/// True for a float no texture coordinate has: packed bits read as one. Every geometry of the two cars checked has
/// some in set 5 (65 geometries), and none in another set.
fn packed(v: f32) -> bool {
    v != 0.0 && !(1e-20..=1e6).contains(&v.abs())
}

/// Writes the texture coordinates `uv` of the first vertices into UV set `set`, slot 28 and on (16-bit integers at
/// 8192 a texture, or floats). A set of packed bits stays the entry's own: Blender hands a pair with a NaN back as
/// (0, 1), so what comes back is not an edit.
fn write_uvs(out: &mut [u8], r: &R, vd: usize, decl: usize, set: usize, old: &[[f32; 2]], uv: &[[f32; 2]]) -> Result<bool> {
    let s = 28 + set;
    let (size, ty) = (r.d[decl + 0xD0 + s], r.d[decl + 0x104 + s]);
    if old.len() != uv.len() {
        return Ok(false);
    }
    if size == 8 && old.iter().flatten().any(|&v| packed(v)) {
        return Ok(false);
    }
    let at = vd + r.u32(decl + 4 * s)? as usize;
    let mut any = false;
    for (i, (t, was)) in uv.iter().zip(old).enumerate() {
        // a float is let off by its own size, since Blender turns v over (1 - v) on the way in and out
        let tol = |b: f32| if size == 4 { 0.5 / 8192.0 + 1e-6 } else { 1e-6 * b.abs().max(1.0) };
        if t.iter().zip(was).all(|(a, b)| (a - b).abs() <= tol(*b)) {
            continue;
        }
        match (size, ty) {
            (4, 0x26) => {
                for k in 0..2 {
                    let q = (t[k] * 8192.0).round();
                    ensure!((-32768.0..=32767.0).contains(&q), "a texture coordinate of {} is out of range: this form holds -4 to 4", t[k]);
                    out[at + 4 * i + 2 * k..at + 4 * i + 2 * k + 2].copy_from_slice(&(q as i16).to_le_bytes());
                }
            }
            (8, 0x10) => {
                ensure!(t.iter().all(|v| v.is_finite()), "a texture coordinate is not a number");
                (0..2).for_each(|k| out[at + 8 * i + 4 * k..at + 8 * i + 4 * k + 4].copy_from_slice(&t[k].to_le_bytes()));
            }
            (s, t) => bail!("texture coordinates of {s} bytes, format 0x{t:x}, are not handled"),
        }
        any = true;
    }
    Ok(any)
}

/// The meshlets of the geometry at `g`: for each, the offset of its 16-byte record and its vertex references.
fn meshlets(r: &R, g: usize) -> Result<Vec<(usize, Vec<usize>)>> {
    let ml = r.v(r.v(g + 0x40).context("no meshlets")?).context("no meshlet buffer")?;
    let md = r.p(ml + 0x18).context("meshlets not in the physical block")?;
    let md_len = r.u32(ml + 8)? as usize * (r.u16(ml + 0xC)? & 0xFFF) as usize;
    let (cnt, ntri, nref) = (r.u16(md)? as usize, r.u32(md + 4)? as usize, r.u32(md + 8)? as usize);
    let refs = md + 12 + 16 * cnt + 4 * ntri;
    let wide = 12 + 16 * cnt + 4 * ntri + 2 * nref > md_len.max(1) && md_len > 0;
    let (mut starts, mut last) = (Vec::with_capacity(cnt), 0usize);
    for k in 0..cnt {
        let mut v = r.u16(md + 12 + 16 * k + 4)? as usize;
        while v < last {
            v += 1 << 16;
        }
        starts.push(v);
        last = v;
    }
    (0..cnt)
        .map(|k| {
            let end = starts.get(k + 1).copied().unwrap_or(nref);
            ensure!(starts[k] <= end && end <= nref, "meshlet {k} out of range");
            let list = (starts[k]..end).map(|i| Ok(if wide { r.u32(refs + 4 * i)? as usize } else { r.u16(refs + 2 * i)? as usize })).collect::<Result<_>>()?;
            Ok((md + 12 + 16 * k, list))
        })
        .collect()
}

/// The last 8 bytes of a meshlet record that has no culling values (docs/FORMAT.md, "Meshlets").
const UNSET: [u8; 8] = [0xFF, 0xF7, 0x7F, 0x00, 0xFF, 0x07, 0x00, 0x00];

/// A meshlet's radius is the half-float at +2 of its record (checked against the vertices of 4 archives'
/// meshlets: docs/FORMAT.md). Where its vertices moved, it grows by the most any moved, rounded up, so the
/// sphere around the old centre still holds them.
fn widen(out: &mut [u8], r: &R, g: usize, old: &[[f32; 3]], new: &[[f32; 3]]) -> Result<()> {
    for (rec, list) in meshlets(r, g)? {
        // 8 bytes the same in every meshlet of the entries that hold them (with the radius 0.0541): no bounds were made
        if r.d[rec + 8..rec + 16] == UNSET {
            continue;
        }
        let moved = list.iter().filter(|&&i| i < old.len()).map(|&i| (0..3).map(|k| (new[i][k] - old[i][k]).powi(2)).sum::<f32>().sqrt()).fold(0.0f32, f32::max);
        if moved > 1e-6 {
            let radius = half::f16::from_bits(r.u16(rec + 2)?).to_f32();
            let mut h = half::f16::from_f32(radius + moved * 1.001);
            if h.to_f32() < radius + moved {
                h = half::f16::from_bits(h.to_bits() + 1);
            }
            ensure!(h.is_finite(), "a meshlet's radius would pass the half-float range");
            out[rec + 2..rec + 4].copy_from_slice(&h.to_bits().to_le_bytes());
        }
    }
    Ok(())
}

/// The box (minimum and maximum) of positions.
fn bounds(p: &[[f32; 3]]) -> Box3 {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in p {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    (lo, hi)
}

fn put_box(out: &mut [u8], at: usize, lo: [f32; 3], hi: [f32; 3], w: [f32; 2]) {
    for (k, v) in lo.iter().chain(&[w[0]]).chain(&hi).chain(&[w[1]]).enumerate() {
        out[at + 4 * k..at + 4 * k + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// The glb `glb` written into the drawable resource `data` (virtual block `virt` bytes).
pub fn apply(data: &[u8], virt: usize, glb: &[u8]) -> Result<Vec<u8>> {
    let ds = model::drawables(data, virt)?;
    ensure!(!ds.is_empty(), "the entry has no drawable");
    let places = model::locate(data, virt)?;
    let g = Gltf::parse(glb)?;
    check_skeleton(&g, &ds)?;
    let prims = g.primitives()?;
    let mut claimed: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (k, p) in prims.iter().enumerate() {
        let (di, gi) = identify(p, &ds, &claimed.keys().copied().collect())?;
        if di >= ds.len() {
            continue; // a wheel of a vehicle: another entry's
        }
        let geo = ds[di].geometries.get(gi).with_context(|| format!("{}: drawable {di} has {} geometries, so there is no geometry {gi}: more geometries than the model has is not handled", p.mesh, ds[di].geometries.len()))?;
        ensure!(!geo.positions.is_empty(), "{}: the entry's geometry {gi} of drawable {di} has no vertices", p.mesh);
        if let Some(prev) = claimed.insert((di, gi), k) {
            bail!("{} and {}: two meshes for geometry {gi} of drawable {di}", prims[prev].mesh, p.mesh);
        }
        let want = model::material_name(&ds[di], di, gi);
        ensure!(p.material == want, "{}: its material is {:?} and the entry's is {:?}: a material change is not handled. Change a texture with its .png in <entry>.ztd (convert writes it), or give the mesh its old material back", p.mesh, p.material, want);
    }
    for (di, d) in ds.iter().enumerate() {
        for gi in (0..d.geometries.len()).filter(|&g| !d.geometries[g].positions.is_empty()) {
            ensure!(claimed.contains_key(&(di, gi)), "the file has no mesh for geometry {gi} of drawable {di} (a mesh was deleted?): removing geometry is not handled; put it back, or move its vertices out of sight");
        }
    }
    let r = R { d: data, virt };
    let mut out = data.to_vec();
    let (mut written, mut edited): (BTreeSet<usize>, BTreeMap<usize, BTreeMap<usize, Box3>>) = (BTreeSet::new(), BTreeMap::new());
    for (&(di, gi), &k) in &claimed {
        let (p, geo) = (&prims[k], &ds[di].geometries[gi]);
        let (model_at, g) = places[di].1[gi];
        let vb = r.v(g + 8).context("no vertex buffer")?;
        let (vd, decl) = (r.p(vb + 0x18).context("vertex data not in the physical block")?, r.v(vb + 0x40).context("no vertex declaration")?);
        let from_old = order(p, geo, &p.mesh)?;
        let n = geo.positions.len();
        // the entry's own value stays for a vertex no triangle uses
        let pick = |new: &[[f32; 3]], keep: &[[f32; 3]]| -> Vec<[f32; 3]> { (0..n).map(|i| from_old[i].map_or(keep[i], |j| new[j])).collect() };
        let pos = pick(&p.positions, &geo.positions);
        let nor = if p.normals.len() == p.positions.len() && geo.normals.len() == n { pick(&p.normals, &geo.normals) } else { Vec::new() };
        // one vertex buffer under two geometries would be written twice
        ensure!(written.insert(vd), "{}: its vertex data is shared with another geometry: not handled", p.mesh);
        let moved = write_positions(&mut out, &r, vb, vd, decl, &geo.positions, &pos).with_context(|| p.mesh.clone())?;
        if !nor.is_empty() {
            write_normals(&mut out, &r, vd, decl, &geo.normals, &nor).with_context(|| p.mesh.clone())?;
        }
        // a program numbers the sets it has from 0, so with one gone nothing says which the others are
        let (has, had) = (1 + p.more_uvs.iter().filter(|s| !s.is_empty()).count(), 1 + geo.more_uvs.len());
        ensure!(has == 1 || has >= had, "{}: it has {has} UV sets and the entry has {had}, and the file does not say which is gone: put it back in its place, or keep only the first", p.mesh);
        for (set, new) in std::iter::once(&p.uvs).chain(&p.more_uvs).enumerate().filter(|(_, new)| new.len() == p.positions.len()) {
            let old = if set == 0 { geo.uvs.as_ref() } else { geo.more_uvs.get(set - 1).and_then(Option::as_ref) };
            let Some(old) = old else {
                // `convert` writes a set the entry skips as zeros: only one that was filled in is worth a line
                if new.iter().flatten().any(|&c| c != 0.0) {
                    eprintln!("{}: the entry has no UV set {set} here, so the file's TEXCOORD_{set} is not written", p.mesh);
                }
                continue;
            };
            let uvs: Vec<[f32; 2]> = (0..n).map(|i| from_old[i].map_or(old[i], |j| new[j])).collect();
            write_uvs(&mut out, &r, vd, decl, set, old, &uvs).with_context(|| format!("{}, TEXCOORD_{set}", p.mesh))?;
        }
        if moved {
            // what the entry now holds: the box and the meshlets' radii follow it
            let now = model::positions(&R { d: &out, virt }, vd, decl, n)?;
            widen(&mut out, &r, g, &geo.positions, &now)?;
            let local = places[di].1[..gi].iter().filter(|x| x.0 == model_at).count();
            edited.entry(model_at).or_default().insert(local, bounds(&now));
        }
    }
    update_bounds(&mut out, data, virt, &places, &edited)?;
    Ok(out)
}

/// The boxes of the models that were edited (`edited`: per model, the new box of each edited geometry by its place
/// in the model), then the drawables': a model's bounds (+0x18) point to a box for the model and one for each
/// geometry (32 bytes: the minimum and the maximum, each with a fourth float that is the x of its own in the
/// entries seen), a drawable has a sphere at +0x20 (the box's centre and half its diagonal) and its box at +0x30
/// and +0x40.
fn update_bounds(out: &mut [u8], data: &[u8], virt: usize, places: &[(usize, Vec<(usize, usize)>)], edited: &BTreeMap<usize, BTreeMap<usize, Box3>>) -> Result<()> {
    if edited.is_empty() {
        return Ok(());
    }
    let old = R { d: data, virt };
    let mut writes: Vec<(usize, Box3, [f32; 2])> = Vec::new();
    let mut touched: BTreeSet<usize> = BTreeSet::new();
    for (&m, geos) in edited {
        let Some(b) = old.v(m + 0x18) else { continue };
        let count = old.u16(m + 0x36)? as usize;
        // a model of one geometry has the model's box alone; a model of several has one for each geometry after it
        let boxes = if count == 1 { 1 } else { count + 1 };
        ensure!(b + 32 * boxes <= virt, "model bounds past the virtual block");
        let read = |e: usize| -> Result<(Box3, [f32; 2])> {
            let f = |k: usize| old.f32(b + 32 * e + 4 * k);
            Ok((([f(0)?, f(1)?, f(2)?], [f(4)?, f(5)?, f(6)?]), [f(3)?, f(7)?]))
        };
        // the w floats follow the x of their own, as they do in the entries seen
        let with_w = |was: (Box3, [f32; 2]), now: Box3| [if was.1[0] == was.0 .0[0] { now.0[0] } else { was.1[0] }, if was.1[1] == was.0 .1[0] { now.1[0] } else { was.1[1] }];
        let (mut union, mut old_union): (Option<Box3>, Option<Box3>) = (None, None);
        if count == 1 {
            // the model's box is the geometry's
            let bx = *geos.get(&0).context("an edited geometry")?;
            let was = read(0)?;
            writes.push((b, bx, with_w(was, bx)));
            touched.insert(m);
            continue;
        }
        for gi in 0..count {
            let was = read(gi + 1)?;
            old_union = Some(old_union.map_or(was.0, |u| (min3(u.0, was.0 .0), max3(u.1, was.0 .1))));
            let now = match geos.get(&gi) {
                Some(&bx) => {
                    writes.push((b + 32 * (gi + 1), bx, with_w(was, bx)));
                    bx
                }
                None => was.0,
            };
            union = Some(union.map_or(now, |u| (min3(u.0, now.0), max3(u.1, now.1))));
        }
        let was = read(0)?;
        let union = union.context("a model without geometries")?;
        // the model's own box is the union of its geometries' where it was in the entry; else it only grows
        let bx = if old_union == Some(was.0) { union } else { (min3(was.0 .0, union.0), max3(was.0 .1, union.1)) };
        writes.push((b, bx, with_w(was, bx)));
        touched.insert(m);
    }
    for (at, bx, w) in writes {
        put_box(out, at, bx.0, bx.1, w);
    }
    // the drawables with an edited model: the box of all their models (every level of detail), the sphere round it.
    // A drawable's fourth model list is also taken for the first of a drawable 0x10 bytes on (its +0x50): that one is
    // not a drawable, and its +0x20 to +0x50 are the real one's fields.
    let new = R { d: &*out, virt };
    let all_boxes = |r: &R, o: usize| -> Result<(Option<Box3>, bool)> {
        let (mut all, mut hit): (Option<Box3>, bool) = (None, false);
        for list in [0x50, 0x58, 0x60, 0x68] {
            for m in r.v(o + list).and_then(|l| r.models(l)).into_iter().flatten() {
                hit |= touched.contains(&m);
                let Some(b) = r.v(m + 0x18) else { continue };
                let bx = ([r.f32(b)?, r.f32(b + 4)?, r.f32(b + 8)?], [r.f32(b + 16)?, r.f32(b + 20)?, r.f32(b + 24)?]);
                all = Some(all.map_or(bx, |u| (min3(u.0, bx.0), max3(u.1, bx.1))));
            }
        }
        Ok((all, hit))
    };
    let mut drawables = Vec::new();
    for (o, _) in places.iter().filter(|(o, _)| !places.iter().any(|(p, _)| p + 0x10 == *o)) {
        let ((all, hit), (was, _)) = (all_boxes(&new, *o)?, all_boxes(&old, *o)?);
        // only a drawable whose box is in its models' space (it holds their boxes: 8,347 of the 10,072 seen; the others, map
        // tiles, give it in the world's) and has one (1 of 10,072 has none, all zeros: that is left so)
        let hold = |bx: Option<Box3>| {
            let r = |k: usize| data[o + 0x30 + 4 * k..o + 0x34 + 4 * k].try_into().map(f32::from_le_bytes).unwrap_or(0.0);
            bx.is_some_and(|(lo, hi)| (0..3).all(|k| r(k) <= lo[k] + 1e-3 && r(4 + k) >= hi[k] - 1e-3))
        };
        if let (true, Some((lo, hi)), true) = (hit, all, hold(was)) {
            drawables.push((*o, lo, hi));
        }
    }
    for (o, lo, hi) in drawables {
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let radius = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() / 2.0;
        for (k, v) in [c[0], c[1], c[2], radius].iter().enumerate() {
            out[o + 0x20 + 4 * k..o + 0x24 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        for (at, v) in [(0x30, lo), (0x40, hi)] {
            for (k, f) in v.iter().enumerate() {
                out[o + at + 4 * k..o + at + 4 * k + 4].copy_from_slice(&f.to_le_bytes());
            }
        }
    }
    Ok(())
}

/// A box: its minimum and its maximum.
type Box3 = ([f32; 3], [f32; 3]);

fn min3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]
}

fn max3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]
}

/// A corner of a triangle of the model `fit` places: position and normal in the game's axes, texture coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

/// The triangles of a model to place with `fit`: a glTF binary (every mesh, its node's transform applied) or a
/// Wavefront OBJ (faces of more than three corners cut into fans; its texture v turned to glTF's). A corner without a
/// normal (an OBJ with no `vn`, a glb with no NORMAL) gets its triangle's face normal.
pub fn model_triangles(b: &[u8]) -> Result<Vec<[Corner; 3]>> {
    let mut tris = read_model(b)?;
    for t in &mut tris {
        let (a, b, c) = (t[0].pos, t[1].pos, t[2].pos);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        // a triangle with no area has no face normal: up
        let face = if l > 0.0 { [n[0] / l, n[1] / l, n[2] / l] } else { [0.0, 0.0, 1.0] };
        for corner in t.iter_mut() {
            let m = &corner.normal;
            if m[0] * m[0] + m[1] * m[1] + m[2] * m[2] < 1e-12 {
                corner.normal = face;
            }
        }
    }
    Ok(tris)
}

fn read_model(b: &[u8]) -> Result<Vec<[Corner; 3]>> {
    if b.starts_with(b"glTF") {
        let mut out = Vec::new();
        for p in Gltf::parse(b)?.primitives()? {
            for t in p.indices.chunks_exact(3) {
                let c = |i: u32| {
                    let i = i as usize;
                    Corner { pos: p.positions[i], normal: p.normals.get(i).copied().unwrap_or([0.0; 3]), uv: p.uvs.get(i).copied().unwrap_or([0.0; 2]) }
                };
                out.push([c(t[0]), c(t[1]), c(t[2])]);
            }
        }
        return Ok(out);
    }
    let text = std::str::from_utf8(b).context("neither a glTF binary nor an OBJ text file")?;
    let (mut v, mut vt, mut vn, mut out) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let nums = |w: &mut std::str::SplitWhitespace, n: usize, line: usize| -> Result<Vec<f32>> {
        let x: Vec<f32> = w.take(n).map(str::parse).collect::<std::result::Result<_, _>>().with_context(|| format!("OBJ line {line}: a number does not read"))?;
        ensure!(x.len() == n, "OBJ line {line}: {n} numbers wanted");
        Ok(x)
    };
    for (k, l) in text.lines().enumerate() {
        let mut w = l.split_whitespace();
        match w.next() {
            // OBJ is Y up like glTF: the same turn to the game's Z up as glTF's
            Some("v") => { let x = nums(&mut w, 3, k + 1)?; v.push([x[0], -x[2], x[1]]) }
            Some("vn") => { let x = nums(&mut w, 3, k + 1)?; vn.push([x[0], -x[2], x[1]]) }
            Some("vt") => { let x = nums(&mut w, 2, k + 1)?; vt.push([x[0], 1.0 - x[1]]) }
            Some("f") => {
                let corners = w
                    .map(|c| {
                        let mut f = c.split('/');
                        let mut idx = |len: usize| -> Result<Option<usize>> {
                            match f.next().filter(|s| !s.is_empty()) {
                                None => Ok(None),
                                Some(s) => {
                                    let i: i64 = s.parse().with_context(|| format!("OBJ line {}: {s} is not an index", k + 1))?;
                                    let at = if i < 0 { len as i64 + i } else { i - 1 };
                                    ensure!(at >= 0 && (at as usize) < len, "OBJ line {}: index {i} is out of range", k + 1);
                                    Ok(Some(at as usize))
                                }
                            }
                        };
                        let p = idx(v.len())?.with_context(|| format!("OBJ line {}: a corner without a position", k + 1))?;
                        let (t, n) = (idx(vt.len())?, idx(vn.len())?);
                        Ok(Corner { pos: v[p], normal: n.map_or([0.0; 3], |n| vn[n]), uv: t.map_or([0.0; 2], |t| vt[t]) })
                    })
                    .collect::<Result<Vec<Corner>>>()?;
                ensure!(corners.len() >= 3, "OBJ line {}: a face of fewer than 3 corners", k + 1);
                for i in 1..corners.len() - 1 {
                    out.push([corners[0], corners[i], corners[i + 1]]);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// `convert`'s `.glb` of a donor prop (`donor`) with its vertices moved so that it draws `model` instead, for
/// `apply` to write back: the vertex and triangle counts stay the donor's. Each triangle of the model takes a
/// triangle of the donor's largest mesh that shares no corner with another taken one (its three corners get the
/// model's positions, normals and texture coordinates, in order, so the facing stays); every other vertex of every
/// mesh goes to the centre of the model's box, so the triangles left over are folded away. Returns the file and how
/// many of the donor's triangles were taken, of how many it could give.
///
/// shortcut: a left-over triangle that reaches two placed corners lies between them and the centre, inside a convex
/// model but possibly showing through a hollow in one that is not; the donor's lower levels of detail are not in
/// the file, so far away the donor still shows. A mesh of its own (another vertex count) is the later step.
pub fn fit(donor: &[u8], model: &[[Corner; 3]]) -> Result<(Vec<u8>, usize, usize)> {
    ensure!(!model.is_empty(), "the model has no triangles");
    let mut g = Gltf::parse(donor)?;
    for (_, world, skinned) in g.mesh_nodes()? {
        ensure!(world == IDENTITY && !skinned, "the donor's meshes must be as `convert` wrote them: no node moved or skinned (a prop, not a ped)");
    }
    // the box of the model, its centre where the rest of the donor goes
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for c in model.iter().flatten() {
        (lo, hi) = (min3(lo, c.pos), max3(hi, c.pos));
    }
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    // every primitive's accessors: positions, normals, texture coordinates, indices
    let mut prims = Vec::new();
    for mesh in g.doc["meshes"].as_array().context("no meshes")? {
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            let at = |n: &str| p["attributes"][n].as_u64().map(|a| a as usize);
            prims.push((at("POSITION").context("a primitive without positions")?, at("NORMAL"), at("TEXCOORD_0"), p["indices"].as_u64().context("a primitive without indices")? as usize));
        }
    }
    // a vertex accessor shared by two primitives would be written twice, the second pass undoing the first
    let mut seen = BTreeSet::new();
    for &(pos, nor, uv, _) in &prims {
        for a in [Some(pos), nor, uv].into_iter().flatten() {
            ensure!(seen.insert(a), "accessor {a} is used by two primitives: give the donor's .glb from `convert` (each primitive has its own vertices)");
        }
    }
    // in each primitive, the triangles that share no corner, first come first taken
    let mut best: Option<(usize, Vec<[usize; 3]>)> = None;
    for (k, &(_, _, _, ind)) in prims.iter().enumerate() {
        let idx: Vec<usize> = g.accessor(ind)?.0.into_iter().map(|i| i as usize).collect();
        let (mut used, mut free) = (BTreeSet::new(), Vec::new());
        for t in idx.chunks_exact(3) {
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] && t.iter().all(|i| !used.contains(i)) {
                used.extend(t.iter().copied());
                free.push([t[0], t[1], t[2]]);
            }
        }
        if best.as_ref().is_none_or(|b| free.len() > b.1.len()) {
            best = Some((k, free));
        }
    }
    let (chosen, free) = best.context("the donor has no meshes")?;
    ensure!(free.len() >= model.len(), "the model has {} triangles and the donor's largest mesh can give {}: take a donor with more triangles, or a simpler model", model.len(), free.len());
    let to_gltf = |v: [f32; 3]| [v[0], v[2], -v[1]];
    for (k, &(pos, nor, uv, _)) in prims.iter().enumerate() {
        let n = g.accessor(pos)?.0.len() / 3;
        let mut p = vec![to_gltf(centre); n];
        let mut nm = vec![[0.0, 1.0, 0.0]; n];
        let mut t: Vec<[f32; 2]> = match uv {
            Some(a) => g.accessor(a)?.0.chunks_exact(2).map(|c| [c[0] as f32, c[1] as f32]).collect(),
            None => Vec::new(),
        };
        if k == chosen {
            for (tri, slots) in model.iter().zip(&free) {
                for (c, &i) in tri.iter().zip(slots) {
                    p[i] = to_gltf(c.pos);
                    nm[i] = to_gltf(c.normal);
                    if let Some(x) = t.get_mut(i) {
                        *x = c.uv;
                    }
                }
            }
        }
        g.write_f32(pos, p.as_flattened())?;
        if let Some(a) = nor {
            g.write_f32(a, nm.as_flattened())?;
        }
        if let Some(a) = uv {
            g.write_f32(a, t.as_flattened())?;
        }
    }
    Ok((g.to_glb()?, model.len(), free.len()))
}

impl Gltf {
    /// Float values written over an accessor's own (5126, the same count and components).
    fn write_f32(&mut self, i: usize, values: &[f32]) -> Result<()> {
        let (old, comps) = self.accessor(i)?;
        ensure!(old.len() == values.len(), "accessor {i}: {} values for {}", values.len(), old.len());
        let a = &self.doc["accessors"][i];
        ensure!(a["componentType"].as_u64() == Some(5126), "accessor {i} is not floats: export the donor again with `convert`");
        let v = &self.doc["bufferViews"][a["bufferView"].as_u64().context("an accessor without a buffer view")? as usize];
        let stride = v["byteStride"].as_u64().map_or(comps * 4, |s| s as usize);
        let base = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        for (e, chunk) in values.chunks_exact(comps).enumerate() {
            for (c, f) in chunk.iter().enumerate() {
                let at = base + e * stride + c * 4;
                self.bin[at..at + 4].copy_from_slice(&f.to_le_bytes());
            }
        }
        // the bounds glTF asks of a position accessor
        if self.doc["accessors"][i]["min"].is_array() && comps == 3 {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for c in values.chunks_exact(3) {
                (lo, hi) = (min3(lo, [c[0], c[1], c[2]]), max3(hi, [c[0], c[1], c[2]]));
            }
            self.doc["accessors"][i]["min"] = serde_json::json!(lo);
            self.doc["accessors"][i]["max"] = serde_json::json!(hi);
        }
        Ok(())
    }

    /// The file again: its JSON and binary chunks.
    fn to_glb(&self) -> Result<Vec<u8>> {
        let mut js = serde_json::to_vec(&self.doc)?;
        while js.len() % 4 != 0 {
            js.push(b' ');
        }
        let mut bin = self.bin.clone();
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let total = 12 + 8 + js.len() + 8 + bin.len();
        Ok([b"glTF".to_vec(), 2u32.to_le_bytes().to_vec(), (total as u32).to_le_bytes().to_vec(), (js.len() as u32).to_le_bytes().to_vec(), b"JSON".to_vec(), js, (bin.len() as u32).to_le_bytes().to_vec(), b"BIN\0".to_vec(), bin].concat())
    }
}

