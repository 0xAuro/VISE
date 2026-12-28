//! Magic scan of an RPF9 payload for day-1 recovery browsing.

use vise_inflate::inflate_zlib;
use vise_studio_api::{AssetKind, CarvedChunk};

use crate::header::payload_start_of;

struct Needle {
    bytes: &'static [u8],
    name: &'static str,
    kind: AssetKind,
}

const NEEDLES: &[Needle] = &[
    Needle { bytes: b"9FPR", name: "9FPR", kind: AssetKind::Rpf9 },
    Needle { bytes: &[0x78, 0xDA], name: "zlib", kind: AssetKind::Other },
    Needle { bytes: b"PSIN", name: "PSIN", kind: AssetKind::Psin },
    Needle { bytes: b"RBF0", name: "RBF0", kind: AssetKind::Rbf0 },
    Needle { bytes: b"RDS5", name: "RDS5", kind: AssetKind::Other },
    Needle { bytes: b"ADAT", name: "ADAT", kind: AssetKind::Other },
    Needle { bytes: b"RSC8", name: "RSC8", kind: AssetKind::Other },
];

/// Scan the payload for container magics.
///
/// When `bytes` is an RPF9 archive the scan starts at `payload_start`. Otherwise
/// the whole buffer is scanned. Hits are ordered by offset. `size` is the run
/// until the next hit, or a tighter RSC8 page length when that header fits.
/// A complete zlib member (`78 DA`) also fills `uncompressed_size`.
pub fn carve_magics(bytes: &[u8], max_hits: usize) -> Vec<CarvedChunk> {
    if max_hits == 0 || bytes.is_empty() {
        return Vec::new();
    }
    let start = payload_start_of(bytes).unwrap_or(0);
    if start >= bytes.len() {
        return Vec::new();
    }

    let mut hits: Vec<(usize, &'static Needle)> = Vec::new();
    let mut i = start;
    while i < bytes.len() && hits.len() < max_hits {
        if let Some(needle) = match_at(bytes, i) {
            let width = needle.bytes.len();
            hits.push((i, needle));
            i += width;
        } else {
            i += 1;
        }
    }

    let mut out = Vec::with_capacity(hits.len());
    for (n, (offset, needle)) in hits.iter().enumerate() {
        let next = hits.get(n + 1).map(|(o, _)| *o).unwrap_or(bytes.len());
        let mut size = next - offset;
        if needle.bytes == b"RSC8" {
            if let Some(pages) = rsc8_span(&bytes[*offset..]) {
                if pages <= size {
                    size = pages;
                }
            }
        }
        let uncompressed_size = if needle.bytes == [0x78, 0xDA] {
            inflate_zlib(&bytes[*offset..*offset + size])
                .ok()
                .map(|plain| plain.len() as u64)
        } else {
            None
        };
        out.push(CarvedChunk {
            name: needle.name.to_string(),
            kind: needle.kind,
            offset: *offset as u64,
            size: size as u64,
            uncompressed_size,
        });
    }
    out
}

fn match_at(bytes: &[u8], at: usize) -> Option<&'static Needle> {
    NEEDLES.iter().find(|n| bytes[at..].starts_with(n.bytes))
}

/// Header plus system and graphics pages when both lengths obey the RSC8 masks.
fn rsc8_span(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 16 || &bytes[0..4] != b"RSC8" {
        return None;
    }
    let sys = u32::from_le_bytes(bytes[8..12].try_into().ok()?) & 0x7FFF_FFF0;
    let gfx = u32::from_le_bytes(bytes[12..16].try_into().ok()?) & 0xFFFF_FFF0;
    if !page_ok(sys) || !page_ok(gfx) {
        return None;
    }
    let total = 16usize.saturating_add(sys as usize).saturating_add(gfx as usize);
    if total > bytes.len() {
        None
    } else {
        Some(total)
    }
}

fn page_ok(size: u32) -> bool {
    if size > 0x1_0000 && size % 0x1_0000 != 0 {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carves_payload_magics_in_order() {
        let mut buf = vec![0u8; 0x40];
        buf[0..4].copy_from_slice(b"9FPR");
        let payload_at = 0x40u32;
        buf[4..8].copy_from_slice(&payload_at.to_le_bytes());
        buf.extend_from_slice(b"RSC8");
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&[0u8; 16]);
        buf.extend_from_slice(b"PSIN");
        buf.extend_from_slice(b"RBF0");
        buf.extend_from_slice(&[0x78, 0xDA, 0x00]);
        buf.extend_from_slice(b"RDS5");
        buf.extend_from_slice(b"ADAT");
        buf.extend_from_slice(b"9FPR");

        let hits = carve_magics(&buf, 16);
        let names: Vec<_> = hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["RSC8", "PSIN", "RBF0", "zlib", "RDS5", "ADAT", "9FPR"]);
        assert!(hits.iter().all(|h| h.offset >= 0x40));
        assert_eq!(hits[0].size, 16 + 16);
        assert_eq!(hits[0].kind, AssetKind::Other);
        assert_eq!(hits[1].kind, AssetKind::Psin);
        assert_eq!(hits[2].kind, AssetKind::Rbf0);
        assert_eq!(hits[6].kind, AssetKind::Rpf9);
        assert_eq!(carve_magics(&buf, 2).len(), 2);
        assert!(carve_magics(&buf, 0).is_empty());
    }
}
