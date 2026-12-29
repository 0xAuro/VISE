//! Z-up mesh buffers and the frozen `VMESH1` little-endian blob.
//!
//! ```text
//! magic            6s   b"VMESH1"
//! version          u16  = 1
//! flags            u32  bit0 normals, bit1 uvs, bit2 skin
//! lod              u32
//! name             u16 length + utf-8
//! material         u16 length + utf-8
//! vertex_count     u32
//! positions        vertex_count * [f32; 3]
//! normals          vertex_count * [f32; 3]   if flags.normals
//! uvs              vertex_count * [f32; 2]   if flags.uvs
//! joints           vertex_count * [u16; 4]   if flags.skin
//! weights          vertex_count * [f32; 4]   if flags.skin
//! index_count      u32
//! indices          index_count * u32
//! aabb_min         [f32; 3]
//! aabb_max         [f32; 3]
//! ```
//!
//! Optional flag bit3 adds the submesh table documented on [`Submesh`].
//! No other trailing bytes. Strings longer than `u16::MAX` are rejected.

use crate::{StudioError, StudioResult};
use serde::{Deserialize, Serialize};

const MAGIC: &[u8; 6] = b"VMESH1";
const VERSION: u16 = 1;
const FLAG_NORMALS: u32 = 1 << 0;
const FLAG_UVS: u32 = 1 << 1;
const FLAG_SKIN: u32 = 1 << 2;
const FLAG_SUBMESHES: u32 = 1 << 3;

/// Optional VMESH1 flag 0x8 extension after aabb_max: u32 count, then each
/// { u32 index_start, u32 index_count, u16+UTF8 name, u16+UTF8 material }.
/// Indices address the combined vertex buffer; starts/counts are index units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Submesh {
    pub index_start: u32,
    pub index_count: u32,
    pub name: String,
    pub material: String,
}

/// Interchange mesh. Positions and normals are Z-up, right-handed, meters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshBuffers {
    pub name: String,
    pub material: String,
    pub lod: u32,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub aabb_min: [f32; 3],
    pub aabb_max: [f32; 3],
}

impl MeshBuffers {
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    fn validate(&self) -> StudioResult<()> {
        let n = self.positions.len();
        if self.normals.len() != 0 && self.normals.len() != n {
            return Err(StudioError::invalid_argument(
                "normals length must be 0 or vertex_count",
            ));
        }
        if self.uvs.len() != 0 && self.uvs.len() != n {
            return Err(StudioError::invalid_argument(
                "uvs length must be 0 or vertex_count",
            ));
        }
        let skinned = !self.joints.is_empty() || !self.weights.is_empty();
        if skinned && (self.joints.len() != n || self.weights.len() != n) {
            return Err(StudioError::invalid_argument(
                "joints and weights must both match vertex_count when skin is present",
            ));
        }
        if self.name.len() > u16::MAX as usize || self.material.len() > u16::MAX as usize {
            return Err(StudioError::invalid_argument(
                "name and material must fit in a u16 length",
            ));
        }
        for (i, index) in self.indices.iter().copied().enumerate() {
            if n == 0 || index as usize >= n {
                return Err(StudioError::out_of_bounds(format!(
                    "index {index} at slot {i} is outside 0..{n}"
                )));
            }
        }
        Ok(())
    }

    pub fn to_vmesh1_bytes(&self) -> StudioResult<Vec<u8>> {
        self.validate()?;
        let mut w = Writer::with_capacity(64 + self.positions.len() * 32 + self.indices.len() * 4);
        w.bytes(MAGIC);
        w.u16(VERSION);
        let mut flags = 0u32;
        if !self.normals.is_empty() {
            flags |= FLAG_NORMALS;
        }
        if !self.uvs.is_empty() {
            flags |= FLAG_UVS;
        }
        if !self.joints.is_empty() {
            flags |= FLAG_SKIN;
        }
        w.u32(flags);
        w.u32(self.lod);
        w.str(&self.name)?;
        w.str(&self.material)?;
        w.u32(self.positions.len() as u32);
        for p in &self.positions {
            w.f32x3(*p);
        }
        if flags & FLAG_NORMALS != 0 {
            for n in &self.normals {
                w.f32x3(*n);
            }
        }
        if flags & FLAG_UVS != 0 {
            for uv in &self.uvs {
                w.f32x2(*uv);
            }
        }
        if flags & FLAG_SKIN != 0 {
            for j in &self.joints {
                for c in j {
                    w.u16(*c);
                }
            }
            for wt in &self.weights {
                w.f32x4(*wt);
            }
        }
        w.u32(self.indices.len() as u32);
        for index in &self.indices {
            w.u32(*index);
        }
        w.f32x3(self.aabb_min);
        w.f32x3(self.aabb_max);
        Ok(w.buf)
    }

    pub fn to_vmesh1_bytes_with_submeshes(&self, submeshes: &[Submesh]) -> StudioResult<Vec<u8>> {
        validate_submeshes(submeshes, self.indices.len())?;
        let mut bytes = self.to_vmesh1_bytes()?;
        let flags = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) | FLAG_SUBMESHES;
        bytes[8..12].copy_from_slice(&flags.to_le_bytes());
        let mut w = Writer { buf: bytes };
        w.u32(
            submeshes
                .len()
                .try_into()
                .map_err(|_| StudioError::invalid_argument("too many submeshes"))?,
        );
        for sub in submeshes {
            w.u32(sub.index_start);
            w.u32(sub.index_count);
            w.str(&sub.name)?;
            w.str(&sub.material)?;
        }
        Ok(w.buf)
    }

    pub fn from_vmesh1_bytes(bytes: &[u8]) -> StudioResult<Self> {
        Self::from_vmesh1_bytes_with_submeshes(bytes).map(|(mesh, _)| mesh)
    }

    pub fn from_vmesh1_bytes_with_submeshes(bytes: &[u8]) -> StudioResult<(Self, Vec<Submesh>)> {
        let mut r = Reader::new(bytes);
        let magic = r.bytes(6)?;
        if magic != MAGIC {
            return Err(StudioError::invalid_format("VMESH1 magic mismatch").with_offset(0));
        }
        let version = r.u16()?;
        if version != VERSION {
            return Err(StudioError::invalid_format(format!(
                "unsupported VMESH1 version {version}"
            ))
            .with_offset(6));
        }
        let flags = r.u32()?;
        if flags & !(FLAG_NORMALS | FLAG_UVS | FLAG_SKIN | FLAG_SUBMESHES) != 0 {
            return Err(
                StudioError::invalid_format(format!("unknown VMESH1 flags {flags:#x}"))
                    .with_offset((r.offset - 4) as u64),
            );
        }
        let lod = r.u32()?;
        let name = r.str()?;
        let material = r.str()?;
        let vertex_count = r.u32()? as usize;
        let positions = r.vec_f32x3(vertex_count)?;
        let normals = if flags & FLAG_NORMALS != 0 {
            r.vec_f32x3(vertex_count)?
        } else {
            Vec::new()
        };
        let uvs = if flags & FLAG_UVS != 0 {
            r.vec_f32x2(vertex_count)?
        } else {
            Vec::new()
        };
        let (joints, weights) = if flags & FLAG_SKIN != 0 {
            let mut joints = Vec::with_capacity(vertex_count);
            for _ in 0..vertex_count {
                joints.push([r.u16()?, r.u16()?, r.u16()?, r.u16()?]);
            }
            (joints, r.vec_f32x4(vertex_count)?)
        } else {
            (Vec::new(), Vec::new())
        };
        let index_count = r.u32()? as usize;
        let mut indices = Vec::with_capacity(index_count);
        for _ in 0..index_count {
            indices.push(r.u32()?);
        }
        let aabb_min = r.f32x3()?;
        let aabb_max = r.f32x3()?;
        let mut submeshes = Vec::new();
        if flags & FLAG_SUBMESHES != 0 {
            let count = r.u32()? as usize;
            if count > r.remaining() / 12 {
                return Err(StudioError::invalid_format("truncated submesh table"));
            }
            for _ in 0..count {
                submeshes.push(Submesh {
                    index_start: r.u32()?,
                    index_count: r.u32()?,
                    name: r.str()?,
                    material: r.str()?,
                });
            }
            validate_submeshes(&submeshes, index_count)?;
        }
        if r.remaining() != 0 {
            return Err(StudioError::invalid_format(format!(
                "{} trailing VMESH1 bytes",
                r.remaining()
            ))
            .with_offset(r.offset as u64));
        }
        let mesh = Self {
            name,
            material,
            lod,
            positions,
            normals,
            uvs,
            indices,
            joints,
            weights,
            aabb_min,
            aabb_max,
        };
        mesh.validate()?;
        Ok((mesh, submeshes))
    }
}

fn validate_submeshes(subs: &[Submesh], index_count: usize) -> StudioResult<()> {
    let mut end = 0usize;
    for sub in subs {
        if sub.index_start as usize != end || sub.index_count % 3 != 0 || sub.index_count == 0 {
            return Err(StudioError::invalid_argument(
                "submeshes must partition triangles in draw order",
            ));
        }
        end = end
            .checked_add(sub.index_count as usize)
            .ok_or_else(|| StudioError::out_of_bounds("submesh range overflow"))?;
        if end > index_count {
            return Err(StudioError::out_of_bounds("submesh outside index buffer"));
        }
    }
    if end != index_count {
        return Err(StudioError::invalid_argument(
            "submeshes must cover the index buffer",
        ));
    }
    Ok(())
}

struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }
    fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }
    fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f32x2(&mut self, v: [f32; 2]) {
        self.f32(v[0]);
        self.f32(v[1]);
    }
    fn f32x3(&mut self, v: [f32; 3]) {
        self.f32(v[0]);
        self.f32(v[1]);
        self.f32(v[2]);
    }
    fn f32x4(&mut self, v: [f32; 4]) {
        self.f32(v[0]);
        self.f32(v[1]);
        self.f32(v[2]);
        self.f32(v[3]);
    }
    fn str(&mut self, s: &str) -> StudioResult<()> {
        let len = u16::try_from(s.len())
            .map_err(|_| StudioError::invalid_argument("string longer than u16::MAX"))?;
        self.u16(len);
        self.bytes(s.as_bytes());
        Ok(())
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }
    fn take(&mut self, n: usize) -> StudioResult<&'a [u8]> {
        let end = self.offset.checked_add(n).ok_or_else(|| {
            StudioError::out_of_bounds("read size overflow").with_offset(self.offset as u64)
        })?;
        if end > self.bytes.len() {
            return Err(StudioError::out_of_bounds(format!(
                "need {n} bytes at {}, have {}",
                self.offset,
                self.remaining()
            ))
            .with_offset(self.offset as u64));
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }
    fn bytes(&mut self, n: usize) -> StudioResult<&'a [u8]> {
        self.take(n)
    }
    fn u16(&mut self) -> StudioResult<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> StudioResult<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self) -> StudioResult<f32> {
        let b = self.take(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32x2(&mut self) -> StudioResult<[f32; 2]> {
        Ok([self.f32()?, self.f32()?])
    }
    fn f32x3(&mut self) -> StudioResult<[f32; 3]> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
    fn f32x4(&mut self) -> StudioResult<[f32; 4]> {
        Ok([self.f32()?, self.f32()?, self.f32()?, self.f32()?])
    }
    fn str(&mut self) -> StudioResult<String> {
        let start = self.offset;
        let len = self.u16()? as usize;
        let raw = self.take(len)?;
        String::from_utf8(raw.to_vec()).map_err(|_| {
            StudioError::invalid_format("string is not utf-8").with_offset(start as u64)
        })
    }
    fn vec_f32x2(&mut self, n: usize) -> StudioResult<Vec<[f32; 2]>> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.f32x2()?);
        }
        Ok(out)
    }
    fn vec_f32x3(&mut self, n: usize) -> StudioResult<Vec<[f32; 3]>> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.f32x3()?);
        }
        Ok(out)
    }
    fn vec_f32x4(&mut self, n: usize) -> StudioResult<Vec<[f32; 4]>> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.f32x4()?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MeshBuffers {
        MeshBuffers {
            name: "bumper_a".into(),
            material: "vehicle_generic".into(),
            lod: 0,
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.5, 0.25]],
            normals: vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            indices: vec![0, 1, 2],
            joints: vec![[0, 1, 0, 0], [0, 1, 0, 0], [2, 0, 0, 0]],
            weights: vec![
                [1.0, 0.0, 0.0, 0.0],
                [0.5, 0.5, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0],
            ],
            aabb_min: [0.0, 0.0, 0.0],
            aabb_max: [1.0, 1.5, 0.25],
        }
    }

    #[test]
    fn vmesh1_round_trip() {
        let mesh = sample();
        let bytes = mesh.to_vmesh1_bytes().expect("encode");
        assert_eq!(&bytes[..6], b"VMESH1");
        let back = MeshBuffers::from_vmesh1_bytes(&bytes).expect("decode");
        assert_eq!(back, mesh);
    }

    #[test]
    fn vmesh1_rejects_bad_magic_and_trailing_bytes() {
        let bytes = sample().to_vmesh1_bytes().unwrap();
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert_eq!(
            MeshBuffers::from_vmesh1_bytes(&bad).unwrap_err().kind,
            crate::StudioErrorKind::InvalidFormat
        );
        let mut extra = bytes;
        extra.push(0);
        assert_eq!(
            MeshBuffers::from_vmesh1_bytes(&extra).unwrap_err().kind,
            crate::StudioErrorKind::InvalidFormat
        );
    }

    #[test]
    fn submesh_extension_roundtrip_and_range_validation() {
        let mut mesh = sample();
        mesh.indices.extend([2, 1, 0]);
        let subs = vec![
            Submesh {
                index_start: 0,
                index_count: 3,
                name: "body".into(),
                material: "paint".into(),
            },
            Submesh {
                index_start: 3,
                index_count: 3,
                name: "glass".into(),
                material: "window".into(),
            },
        ];
        let bytes = mesh.to_vmesh1_bytes_with_submeshes(&subs).unwrap();
        assert_eq!(
            MeshBuffers::from_vmesh1_bytes_with_submeshes(&bytes).unwrap(),
            (mesh.clone(), subs.clone())
        );
        for end in bytes.len() - 8..bytes.len() {
            assert!(MeshBuffers::from_vmesh1_bytes_with_submeshes(&bytes[..end]).is_err());
        }
        let mut invalid = subs;
        invalid[1].index_start = 2;
        assert!(mesh.to_vmesh1_bytes_with_submeshes(&invalid).is_err());
        assert!(mesh.to_vmesh1_bytes_with_submeshes(&invalid[..1]).is_err());
    }

    #[test]
    fn vmesh1_rejects_oob_index() {
        let mut mesh = sample();
        mesh.indices = vec![0, 1, 9];
        assert_eq!(
            mesh.to_vmesh1_bytes().unwrap_err().kind,
            crate::StudioErrorKind::OutOfBounds
        );
    }
}
