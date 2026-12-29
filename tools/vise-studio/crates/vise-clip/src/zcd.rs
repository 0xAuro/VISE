//! `.zcd` clip dictionary. RSC8 version nibble `0x41`, system base `0x50000000`.
//!
//! The walk follows `scripts/stream-anim/zcd_inspect.py`: dictionary buckets,
//! `crClip` kind 2, one layer animation, and the 12-byte track rows.

use vise_rsc8::unpack_loose;
use vise_studio_api::{ClipSummary, StudioError, StudioResult, SupportBadge};

const VBASE: u64 = 0x5000_0000;
const CLIP_VERSION: u8 = 0x41;

/// Clip summary plus dictionary counts the frozen DTO does not store.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipInspect {
    pub clips: Vec<ClipDetail>,
    pub summary: ClipSummary,
    pub clip_count: u32,
    pub track_count: u32,
    pub bone_ids: Vec<u32>,
    pub version_nibble: u8,
    pub support: SupportBadge,
}

/// Per-clip metadata; aggregate fields on `ClipInspect` remain unchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipDetail {
    pub name: String,
    pub hash: u32,
    pub duration: f32,
    pub frame_count: u32,
    pub track_count: u32,
    pub bone_ids: Vec<u32>,
}

/// Inspect a loose `.zcd`.
///
/// [`SupportBadge::View`] when at least one bone track was read.
/// [`SupportBadge::Donor`] when clips were walked and they have no tracks.
/// [`SupportBadge::Mount`] when the file is RSC8 `0x41` and the dictionary
/// body is not a clip dictionary this reader understands.
pub fn inspect_zcd(bytes: &[u8], name: &str) -> StudioResult<ClipInspect> {
    let image = unpack_loose(bytes)?;
    let nibble = version_nibble(&image.header.resource_type).unwrap_or(0);
    if nibble != CLIP_VERSION {
        return Err(StudioError::invalid_format(format!(
            "resource version nibble is {nibble:#04x}; ClipStore expects 0x41"
        )));
    }
    let sys = image.system_bytes.as_slice();
    match walk(sys) {
        Some(found) => Ok(finish(name, nibble, found)),
        None => Ok(ClipInspect {
            clips: Vec::new(),
            summary: ClipSummary {
                name: name.to_string(),
                duration: 0.0,
                frame_count: 0,
                bone_count: 0,
                additive: false,
            },
            clip_count: 0,
            track_count: 0,
            bone_ids: Vec::new(),
            version_nibble: nibble,
            support: SupportBadge::Mount,
        }),
    }
}

struct Found {
    clips: Vec<ClipDetail>,
    duration: f32,
    frame_count: u32,
    bone_ids: Vec<u32>,
    additive: bool,
    clip_count: u32,
}

fn finish(name: &str, nibble: u8, found: Found) -> ClipInspect {
    let mut unique = found.bone_ids.clone();
    unique.sort_unstable();
    unique.dedup();
    let support = if !found.bone_ids.is_empty() {
        SupportBadge::View
    } else if found.clip_count > 0 {
        SupportBadge::Donor
    } else {
        SupportBadge::Mount
    };
    ClipInspect {
        clips: found.clips,
        summary: ClipSummary {
            name: name.to_string(),
            duration: found.duration,
            frame_count: found.frame_count,
            bone_count: unique.len() as u32,
            additive: found.additive,
        },
        clip_count: found.clip_count,
        track_count: found.bone_ids.len() as u32,
        bone_ids: found.bone_ids,
        version_nibble: nibble,
        support,
    }
}

fn walk(sys: &[u8]) -> Option<Found> {
    if sys.len() < 0xB0 {
        return None;
    }
    sp(sys, 0x08)?;
    let buckets = u32(sys, 0x50)?;
    if buckets == 0 || buckets > 4096 {
        return None;
    }
    let table = sp(sys, 0x48)?;
    let mut found = Found {
        clips: Vec::new(),
        duration: 0.0,
        frame_count: 0,
        bone_ids: Vec::new(),
        additive: false,
        clip_count: 0,
    };
    let mut seen_obj = Vec::new();
    for slot in 0..buckets as usize {
        let mut node = match sp(sys, table + slot * 8) {
            Some(n) => n,
            None => continue,
        };
        let mut guard = 0u32;
        while guard < 4096 {
            guard += 1;
            if node + 0x18 > sys.len() {
                return None;
            }
            let key = u32(sys, node)?;
            let pad = u32(sys, node + 4)?;
            let expect = (((u64::from(pad) << 32) | u64::from(key)) % u64::from(buckets)) as u32;
            if expect != slot as u32 {
                return None;
            }
            let obj = sp(sys, node + 8)?;
            if !seen_obj.contains(&obj) {
                seen_obj.push(obj);
                let before_frames = found.frame_count;
                let before_tracks = found.bone_ids.len();
                read_clip(sys, obj, &mut found)?;
                let name = sp(sys, obj + 0x28)
                    .and_then(|start| {
                        let tail = sys.get(start..start.saturating_add(256).min(sys.len()))?;
                        let end = tail.iter().position(|b| *b == 0)?;
                        Some(String::from_utf8_lossy(&tail[..end]).into_owned())
                    })
                    .unwrap_or_else(|| format!("0x{key:08x}"));
                let name = name
                    .strip_prefix("pack:/")
                    .and_then(|s| s.strip_suffix(".clip"))
                    .unwrap_or(&name)
                    .to_string();
                found.clips.push(ClipDetail {
                    name,
                    hash: u32(sys, obj + 0x58)?,
                    duration: f32(sys, obj + 0x78)?,
                    frame_count: found.frame_count - before_frames,
                    track_count: (found.bone_ids.len() - before_tracks) as u32,
                    bone_ids: found.bone_ids[before_tracks..].to_vec(),
                });
            }
            match sp(sys, node + 0x10) {
                Some(next) => node = next,
                None => break,
            }
        }
    }
    Some(found)
}

fn read_clip(sys: &[u8], off: usize, found: &mut Found) -> Option<()> {
    if off + 0x90 > sys.len() {
        return None;
    }
    if u32(sys, off + 0x20)? != 2 {
        return None;
    }
    sp(sys, off + 0x40)?;
    sp(sys, off + 0x48)?;
    let duration = f32(sys, off + 0x78)?;
    if !duration.is_finite() {
        return None;
    }
    if found.clip_count == 0 {
        found.duration = duration;
    }
    found.clip_count += 1;
    let parts_n = u16(sys, off + 0x70)? as usize;
    if parts_n == 0 {
        return Some(());
    }
    if parts_n > 64 {
        return None;
    }
    let parts = sp(sys, off + 0x68)?;
    for pi in 0..parts_n {
        let part = parts + pi * 0x18;
        if part + 0x18 > sys.len() {
            return None;
        }
        let layers_n = u16(sys, part + 0x08)? as usize;
        if layers_n == 0 {
            continue;
        }
        if layers_n > 64 {
            return None;
        }
        let layers = sp(sys, part)?;
        for li in 0..layers_n {
            let layer = layers + li * 0x38;
            if layer + 0x38 > sys.len() {
                return None;
            }
            let anim = sp(sys, layer)?;
            read_anim(sys, anim, found)?;
        }
    }
    Some(())
}

fn read_anim(sys: &[u8], off: usize, found: &mut Found) -> Option<()> {
    if off + 0x70 > sys.len() {
        return None;
    }
    let flags = u16(sys, off + 0x20)?;
    if flags & 1 != 0 {
        found.additive = true;
    }
    let frames = u32::from(u16(sys, off + 0x24)?);
    found.frame_count = found.frame_count.saturating_add(frames);
    let track_count = u16(sys, off + 0x68)? as usize;
    if track_count == 0 {
        return Some(());
    }
    if track_count > 1024 {
        return None;
    }
    let tracks = sp(sys, off + 0x60)?;
    for i in 0..track_count {
        let row = tracks + i * 12;
        let bone = u32(sys, row)?;
        found.bone_ids.push(bone);
    }
    Some(())
}

fn version_nibble(resource_type: &str) -> Option<u8> {
    let hex = resource_type.rsplit('/').next()?;
    u8::from_str_radix(hex, 16).ok()
}

fn sp(sys: &[u8], at: usize) -> Option<usize> {
    let p = u64(sys, at)?;
    if p == 0 {
        return None;
    }
    if (VBASE..VBASE + sys.len() as u64).contains(&p) {
        Some((p - VBASE) as usize)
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

#[cfg(test)]
mod tests {
    use super::*;
    use vise_rsc8::pack_uncompressed;

    fn put_u16(buf: &mut [u8], at: usize, v: u16) {
        buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u32(buf: &mut [u8], at: usize, v: u32) {
        buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn put_u64(buf: &mut [u8], at: usize, v: u64) {
        buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn put_f32(buf: &mut [u8], at: usize, v: f32) {
        buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn synthetic_zcd() -> Vec<u8> {
        let mut sys = vec![0u8; 0x400];
        let map = 0x100usize;
        let name = 0x120usize;
        let buckets = 0x140usize;
        let node = 0x160usize;
        let clip = 0x180usize;
        let tags = 0x220usize;
        let props = 0x250usize;
        let parts = 0x280usize;
        let layers = 0x2A0usize;
        let anim = 0x2E0usize;
        let tracks = 0x360usize;
        let cstr = b"pack:/wave.clip\0";
        sys[name..name + cstr.len()].copy_from_slice(cstr);
        put_u64(&mut sys, 0x08, VBASE + map as u64);
        put_u64(&mut sys, 0x38, VBASE + name as u64);
        put_u64(&mut sys, 0x48, VBASE + buckets as u64);
        put_u32(&mut sys, 0x50, 1);
        put_u64(&mut sys, buckets, VBASE + node as u64);
        put_u32(&mut sys, node, 0x11);
        put_u32(&mut sys, node + 4, 0x22);
        put_u64(&mut sys, node + 8, VBASE + clip as u64);
        put_u32(&mut sys, clip + 0x20, 2);
        put_u64(&mut sys, clip + 0x28, VBASE + name as u64);
        put_u64(&mut sys, clip + 0x40, VBASE + tags as u64);
        put_u64(&mut sys, clip + 0x48, VBASE + props as u64);
        put_u32(&mut sys, clip + 0x58, 0x11);
        put_u64(&mut sys, clip + 0x68, VBASE + parts as u64);
        put_u16(&mut sys, clip + 0x70, 1);
        put_f32(&mut sys, clip + 0x78, 1.25);
        put_u64(&mut sys, parts, VBASE + layers as u64);
        put_u16(&mut sys, parts + 0x08, 1);
        put_u64(&mut sys, layers, VBASE + anim as u64);
        put_u16(&mut sys, anim + 0x20, 1);
        put_u16(&mut sys, anim + 0x24, 30);
        put_f32(&mut sys, anim + 0x28, 1.25);
        put_u64(&mut sys, anim + 0x60, VBASE + tracks as u64);
        put_u16(&mut sys, anim + 0x68, 2);
        put_u32(&mut sys, tracks, 0xA11);
        put_u32(&mut sys, tracks + 12, 0xB22);
        pack_uncompressed(CLIP_VERSION, &sys, &[])
    }

    #[test]
    fn reads_duration_tracks_and_bones() {
        let inspect = inspect_zcd(&synthetic_zcd(), "custom@wave").unwrap();
        assert_eq!(inspect.version_nibble, 0x41);
        assert_eq!(inspect.support, SupportBadge::View);
        assert_eq!(inspect.clip_count, 1);
        assert_eq!(inspect.summary.duration, 1.25);
        assert_eq!(inspect.summary.frame_count, 30);
        assert_eq!(inspect.summary.bone_count, 2);
        assert!(inspect.summary.additive);
        assert_eq!(inspect.track_count, 2);
        assert_eq!(inspect.bone_ids, vec![0xA11, 0xB22]);
        assert_eq!(inspect.summary.name, "custom@wave");
        assert_eq!(inspect.clips[0].name, "wave");
        assert_eq!(inspect.clips[0].hash, 0x11);
        assert_eq!(inspect.clips[0].frame_count, 30);
        assert_eq!(inspect.clips[0].bone_ids, vec![0xA11, 0xB22]);
    }

    #[test]
    fn mount_when_version_matches_but_body_is_empty() {
        let sys = vec![0u8; 0x20];
        let bytes = pack_uncompressed(CLIP_VERSION, &sys, &[]);
        let inspect = inspect_zcd(&bytes, "empty").unwrap();
        assert_eq!(inspect.support, SupportBadge::Mount);
        assert_eq!(inspect.clip_count, 0);
        assert_eq!(inspect.summary.bone_count, 0);
    }

    #[test]
    fn rejects_the_wrong_version_nibble() {
        let bytes = pack_uncompressed(0x28, &[0u8; 32], &[]);
        let err = inspect_zcd(&bytes, "prop").unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidFormat);
    }
}
