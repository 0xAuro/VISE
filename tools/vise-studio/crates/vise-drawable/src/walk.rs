//! Read a loose `.zdr` far enough to summarise it.
//!
//! System pointers use `0x50000000`. Graphics pointers use `0x60000000`.
//! The drawable box is three floats at `+0x30` and three at `+0x40`.

use vise_rsc8::unpack_loose;
use vise_studio_api::{DrawableSummary, StudioResult, SupportBadge};

const SYS: u64 = 0x5000_0000;
const GFX: u64 = 0x6000_0000;
const SLOTS: usize = 52;

/// One shader slot. `shader` is the joaat stored on the shader object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialSlot {
    pub index: u32,
    pub shader: u32,
}

/// Drawable summary plus the fields the frozen DTO does not carry.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawableInspect {
    pub summary: DrawableSummary,
    pub version_nibble: u8,
    pub aabb_min: Option<[f32; 3]>,
    pub aabb_max: Option<[f32; 3]>,
    pub materials: Vec<MaterialSlot>,
    pub support: SupportBadge,
}

/// Unpack RSC8 and summarise the drawable.
///
/// [`SupportBadge::View`] when a packed position slot was expanded.
/// [`SupportBadge::Donor`] when a shader group and a vertex format are present
/// but the position layout is not the 8-byte donor encoding.
/// [`SupportBadge::Mount`] when the resource is valid RSC8 and the vertex
/// layout is unknown.
pub fn inspect_drawable(bytes: &[u8], name: &str) -> StudioResult<DrawableInspect> {
    let image = unpack_loose(bytes)?;
    let nibble = version_nibble(&image.header.resource_type).unwrap_or(0);
    let sys = image.system_bytes.as_slice();
    let gfx = image.graphics_bytes.as_slice();
    let (aabb_min, aabb_max) = read_bounds(sys);
    let materials = read_materials(sys);
    let walk = walk_lods(sys, gfx);

    let summary = DrawableSummary {
        name: name.to_string(),
        lod_count: walk.lod_count,
        vertex_count: walk.vertex_count,
        index_count: walk.index_count,
        bone_count: walk.bone_count,
        material_count: materials.len() as u32,
        skinned: walk.skinned,
    };
    let support = if walk.extracted {
        SupportBadge::View
    } else if walk.donor {
        SupportBadge::Donor
    } else {
        SupportBadge::Mount
    };
    Ok(DrawableInspect {
        summary,
        version_nibble: nibble,
        aabb_min,
        aabb_max,
        materials,
        support,
    })
}

struct Walk {
    lod_count: u32,
    vertex_count: u32,
    index_count: u32,
    bone_count: u32,
    skinned: bool,
    extracted: bool,
    donor: bool,
}

fn walk_lods(sys: &[u8], gfx: &[u8]) -> Walk {
    let mut walk = Walk {
        lod_count: 0,
        vertex_count: 0,
        index_count: 0,
        bone_count: 0,
        skinned: false,
        extracted: false,
        donor: false,
    };
    for lod in 0..4 {
        let Some(models) = sp(sys, 0x50 + lod * 8) else {
            continue;
        };
        let Some(count) = u16(sys, models + 8) else {
            continue;
        };
        if count == 0 || count > 64 {
            continue;
        }
        let Some(table) = sp(sys, models) else {
            continue;
        };
        walk.lod_count += 1;
        for i in 0..count as usize {
            let Some(model) = sp(sys, table + i * 8) else {
                continue;
            };
            read_model(sys, gfx, model, &mut walk);
        }
    }
    walk
}

fn read_model(sys: &[u8], gfx: &[u8], model: usize, walk: &mut Walk) {
    let bones = u16(sys, model + 20).unwrap_or(0);
    walk.bone_count = walk.bone_count.saturating_add(u32::from(bones));
    if bones > 0 {
        walk.skinned = true;
    }
    let Some(geo_count) = u16(sys, model + 16) else {
        return;
    };
    if geo_count == 0 || geo_count > 128 {
        return;
    }
    let Some(geos) = sp(sys, model + 8) else {
        return;
    };
    for i in 0..geo_count as usize {
        let Some(geo) = sp(sys, geos + i * 8) else {
            continue;
        };
        read_geometry(sys, gfx, geo, walk);
    }
}

fn read_geometry(sys: &[u8], gfx: &[u8], geo: usize, walk: &mut Walk) {
    let Some(vb) = sp(sys, geo + 8) else {
        return;
    };
    let Some(format) = sp(sys, vb + 64) else {
        return;
    };
    if format + 0x104 + SLOTS > sys.len() {
        return;
    }
    walk.donor = true;
    let Some(data) = gp(sys, vb + 24) else {
        return;
    };
    if let Some(slot) = position_slot(sys, format) {
        if let Some(count) = decode_positions(gfx, data, slot) {
            walk.extracted = true;
            walk.vertex_count = walk.vertex_count.saturating_add(count);
        }
    }
    if let Some(desc) = sp(sys, geo + 64) {
        if let Some(ib) = sp(sys, desc) {
            if let Some(ib_data) = gp(sys, ib + 24) {
                if let Some(tris) = u32(gfx, ib_data + 4) {
                    if tris < 1_000_000 {
                        walk.index_count = walk.index_count.saturating_add(tris.saturating_mul(3));
                    }
                }
            }
        }
    }
}

fn position_slot(sys: &[u8], format: usize) -> Option<u32> {
    let off = u32(sys, format)?;
    let size = *sys.get(format + 0xD0)?;
    if size == 8 {
        Some(off)
    } else {
        None
    }
}

fn decode_positions(gfx: &[u8], data: usize, slot_off: u32) -> Option<u32> {
    if data + 124 > gfx.len() {
        return None;
    }
    let lo = [
        f32(gfx, data + 96)?,
        f32(gfx, data + 100)?,
        f32(gfx, data + 104)?,
    ];
    let scale = [
        f32(gfx, data + 112)?,
        f32(gfx, data + 116)?,
        f32(gfx, data + 120)?,
    ];
    if !lo.iter().chain(scale.iter()).all(|v| v.is_finite()) {
        return None;
    }
    let start = data + slot_off as usize;
    if start >= gfx.len() || (gfx.len() - start) < 8 {
        return None;
    }
    let count = ((gfx.len() - start) / 8).min(8) as u32;
    let mut decoded = 0u32;
    for i in 0..count {
        let q = u64(gfx, start + i as usize * 8)?;
        let parts = [
            ((q >> 8) & 0xFF_FFFF) as f32,
            ((q & 0xFF) | (((q >> 32) & 0xFFFF) << 8)) as f32,
            ((q >> 48) & 0xFFFF) as f32,
        ];
        let mut pos = [0.0f32; 3];
        let axis = [2usize, 1, 0];
        for k in 0..3 {
            pos[axis[k]] = lo[k] + parts[k] * scale[k];
        }
        if pos.iter().all(|v| v.is_finite()) {
            decoded += 1;
        }
    }
    if decoded == 0 {
        None
    } else {
        Some(decoded)
    }
}

fn read_materials(sys: &[u8]) -> Vec<MaterialSlot> {
    let Some(group) = sp(sys, 0x10) else {
        return Vec::new();
    };
    let Some(count) = u16(sys, group + 24) else {
        return Vec::new();
    };
    if count > 256 {
        return Vec::new();
    }
    let Some(list) = sp(sys, group + 16) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let shader = sp(sys, list + i * 8).and_then(|at| u32(sys, at)).unwrap_or(0);
        out.push(MaterialSlot {
            index: i as u32,
            shader,
        });
    }
    out
}

fn read_bounds(sys: &[u8]) -> (Option<[f32; 3]>, Option<[f32; 3]>) {
    let Some(min) = vec3(sys, 0x30) else {
        return (None, None);
    };
    let Some(max) = vec3(sys, 0x40) else {
        return (None, None);
    };
    if min.iter().chain(max.iter()).all(|v| v.is_finite()) && min.iter().zip(max).all(|(a, b)| *a <= b)
    {
        (Some(min), Some(max))
    } else {
        (None, None)
    }
}

fn version_nibble(resource_type: &str) -> Option<u8> {
    let hex = resource_type.rsplit('/').next()?;
    u8::from_str_radix(hex, 16).ok()
}

fn sp(sys: &[u8], at: usize) -> Option<usize> {
    let p = u64(sys, at)?;
    if (SYS..SYS + sys.len() as u64).contains(&p) {
        Some((p - SYS) as usize)
    } else {
        None
    }
}

fn gp(sys: &[u8], at: usize) -> Option<usize> {
    let p = u64(sys, at)?;
    if p >= GFX {
        Some((p - GFX) as usize)
    } else {
        None
    }
}

fn u16(buf: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(buf.get(at..at + 2)?.try_into().ok()?))
}

fn u32(buf: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

fn u64(buf: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(buf.get(at..at + 8)?.try_into().ok()?))
}

fn f32(buf: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(buf.get(at..at + 4)?.try_into().ok()?))
}

fn vec3(buf: &[u8], at: usize) -> Option<[f32; 3]> {
    Some([f32(buf, at)?, f32(buf, at + 4)?, f32(buf, at + 8)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use vise_rsc8::pack_uncompressed;

    fn sys_ptr(offset: usize) -> u64 {
        SYS + offset as u64
    }

    fn gfx_ptr(offset: usize) -> u64 {
        GFX + offset as u64
    }

    #[test]
    fn mount_when_rsc8_has_no_vertex_layout() {
        let mut sys = vec![0u8; 0x80];
        let min = [-1.0f32, -2.0, 0.0];
        let max = [1.5f32, 2.5, 3.0];
        for (i, v) in min.iter().enumerate() {
            sys[0x30 + i * 4..0x30 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in max.iter().enumerate() {
            sys[0x40 + i * 4..0x40 + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        let bytes = pack_uncompressed(0x28, &sys, &[]);
        let inspect = inspect_drawable(&bytes, "prop_test").unwrap();
        assert_eq!(inspect.version_nibble, 0x28);
        assert_eq!(inspect.support, SupportBadge::Mount);
        assert_eq!(inspect.aabb_min, Some(min));
        assert_eq!(inspect.aabb_max, Some(max));
        assert_eq!(inspect.summary.name, "prop_test");
        assert_eq!(inspect.summary.lod_count, 0);
        assert_eq!(inspect.summary.material_count, 0);
        assert!(!inspect.summary.skinned);
    }

    #[test]
    fn invalid_bounds_are_omitted() {
        let mut sys = vec![0u8; 0x80];
        let bad = [2.0f32, 0.0, 0.0];
        let max = [1.0f32, 0.0, 0.0];
        for (i, v) in bad.iter().enumerate() {
            sys[0x30 + i * 4..0x34 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in max.iter().enumerate() {
            sys[0x40 + i * 4..0x44 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        let bytes = pack_uncompressed(1, &sys, &[]);
        let inspect = inspect_drawable(&bytes, "bad").unwrap();
        assert!(inspect.aabb_min.is_none());
        assert_eq!(inspect.support, SupportBadge::Mount);
    }

    #[test]
    fn donor_when_format_has_no_packed_positions() {
        let mut sys = vec![0u8; 0x400];
        let group = 0x100usize;
        let shaders = 0x140usize;
        let shader = 0x160usize;
        let lod = 0x180usize;
        let models = 0x1A0usize;
        let model = 0x1C0usize;
        let geos = 0x220usize;
        let geo = 0x240usize;
        let vb = 0x280usize;
        let format = 0x2A0usize;
        put_u64(&mut sys, 0x10, sys_ptr(group));
        put_u64(&mut sys, group + 16, sys_ptr(shaders));
        put_u16(&mut sys, group + 24, 1);
        put_u64(&mut sys, shaders, sys_ptr(shader));
        put_u32(&mut sys, shader, 0xC0FFEE);
        put_u64(&mut sys, 0x50, sys_ptr(lod));
        put_u64(&mut sys, lod, sys_ptr(models));
        put_u16(&mut sys, lod + 8, 1);
        put_u64(&mut sys, models, sys_ptr(model));
        put_u64(&mut sys, model + 8, sys_ptr(geos));
        put_u16(&mut sys, model + 16, 1);
        put_u16(&mut sys, model + 20, 4);
        put_u64(&mut sys, geos, sys_ptr(geo));
        put_u64(&mut sys, geo + 8, sys_ptr(vb));
        put_u64(&mut sys, vb + 64, sys_ptr(format));
        sys[format + 0xD0] = 12;
        let bytes = pack_uncompressed(0x28, &sys, &[]);
        let inspect = inspect_drawable(&bytes, "donor_cam").unwrap();
        assert_eq!(inspect.support, SupportBadge::Donor);
        assert_eq!(inspect.summary.lod_count, 1);
        assert_eq!(inspect.summary.material_count, 1);
        assert_eq!(inspect.materials[0].shader, 0xC0FFEE);
        assert!(inspect.summary.skinned);
        assert_eq!(inspect.summary.bone_count, 4);
        assert_eq!(inspect.summary.vertex_count, 0);
    }

    #[test]
    fn view_when_packed_positions_decode() {
        let mut sys = vec![0u8; 0x400];
        let lod = 0x100usize;
        let models = 0x120usize;
        let model = 0x140usize;
        let geos = 0x180usize;
        let geo = 0x1A0usize;
        let vb = 0x1C0usize;
        let format = 0x220usize;
        let desc = 0x360usize;
        let ib = 0x380usize;
        put_u64(&mut sys, 0x50, sys_ptr(lod));
        put_u64(&mut sys, lod, sys_ptr(models));
        put_u16(&mut sys, lod + 8, 1);
        put_u64(&mut sys, models, sys_ptr(model));
        put_u64(&mut sys, model + 8, sys_ptr(geos));
        put_u16(&mut sys, model + 16, 1);
        put_u64(&mut sys, geos, sys_ptr(geo));
        put_u64(&mut sys, geo + 8, sys_ptr(vb));
        put_u64(&mut sys, geo + 64, sys_ptr(desc));
        put_u64(&mut sys, vb + 24, gfx_ptr(0));
        put_u64(&mut sys, vb + 64, sys_ptr(format));
        put_u32(&mut sys, format, 128);
        sys[format + 0xD0] = 8;
        put_u64(&mut sys, desc, sys_ptr(ib));
        put_u64(&mut sys, ib + 24, gfx_ptr(256));

        let mut gfx = vec![0u8; 320];
        for (i, v) in [0.0f32, 0.0, 0.0].iter().enumerate() {
            gfx[96 + i * 4..100 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in [1.0f32, 1.0, 1.0].iter().enumerate() {
            gfx[112 + i * 4..116 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        gfx[128..136].copy_from_slice(&1u64.to_le_bytes());
        gfx[260..264].copy_from_slice(&2u32.to_le_bytes());

        let bytes = pack_uncompressed(0x28, &sys, &gfx);
        let inspect = inspect_drawable(&bytes, "view_box").unwrap();
        assert_eq!(inspect.support, SupportBadge::View);
        assert!(inspect.summary.vertex_count >= 1);
        assert_eq!(inspect.summary.index_count, 6);
        assert_eq!(inspect.summary.lod_count, 1);
    }

    #[test]
    fn rejects_a_non_resource() {
        let err = inspect_drawable(b"not a drawable", "x").unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidFormat);
    }

    fn put_u16(buf: &mut [u8], at: usize, v: u16) {
        buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u32(buf: &mut [u8], at: usize, v: u32) {
        buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(buf: &mut [u8], at: usize, v: u64) {
        buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
}
