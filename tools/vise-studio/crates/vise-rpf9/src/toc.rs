//! Clear-TOC column parser. Structure only: no CBC, no CTR, no keys.
//!
//! `parse_plain` runs when `crypt == 0` and `buf` is the front `toc_size` bytes
//! (header included), already plaintext. A caller that decrypted `[0x40, toc_size)`
//! outside this crate can pass that buffer through [`TocKeySource`].

use serde::{Deserialize, Serialize};
use vise_inflate::{inflate_raw, inflate_zlib_bounded};
use vise_studio_api::{
    AssetEntry, AssetKind, ConflictStatus, Rpf9HeaderInfo, StudioError, StudioResult, SupportBadge,
};

use crate::header::{parse_rpf9_header, Rpf9Header, PREFIX_LEN, TOC_OFFSET};

pub const COL_CIPHER: u64 = 0x2860_30A3_58A7_89FB;
pub const COL_LOC: u64 = 0x33F7_0DFA_F2C5_0989;
pub const COL_LOC_RSC: u64 = 0xBA18_0AFB_232D_1B4B;
pub const COL_LOC_ALT: u64 = 0x4EAA_16DD_8299_95BC;
pub const COL_NAME: u64 = 0x73BC_B72D_CE74_F11F;
pub const COL_HASH32: u64 = 0xB707_6B62_45D3_5FB5;
pub const COL_CHUNKS: u64 = 0xE0C1_2D7A_5D48_84C5;
pub const COL_DIGEST: u64 = 0xB6F5_BDB2_C66D_A2E9;

/// Opens an RPF9 table of contents.
///
/// `front` is the archive prefix through `toc_size`, header included.
/// Implementors decrypt that range outside this crate, then parse it.
/// `vise-rpf9` does not ship keys or a cipher.
pub trait TocKeySource: Send + Sync {
    fn open_toc(&self, header: &Rpf9HeaderInfo, front: &[u8]) -> StudioResult<Vec<AssetEntry>>;
}

/// Key source that never decrypts. A sealed TOC is refused. A clear TOC is parsed.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoKey;

impl TocKeySource for NoKey {
    fn open_toc(&self, header: &Rpf9HeaderInfo, front: &[u8]) -> StudioResult<Vec<AssetEntry>> {
        if header.encryption.starts_with("sealed") || header.encryption != "none" {
            return Err(StudioError::invalid_format(
                "RPF9 TOC is sealed; vise-rpf9 does not ship keys or ciphers",
            ));
        }
        Ok(entries_to_assets(&parse_plain(front)?))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CipherDesc {
    pub key_id: u32,
    pub iv: [u8; 16],
    /// head, enc, skip, tail. Lengths only. The stripe cipher is not applied here.
    pub stripes: [u64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChunkDesc {
    pub stored: u32,
    pub pad: u32,
    pub size: u32,
    pub codec: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TocEntry {
    pub name: u64,
    pub hash32: Option<u32>,
    /// `None` when the type byte is `0xFF` (untyped). `Some(0)` is a directory / nested archive.
    pub ty: Option<u8>,
    pub offset: u64,
    pub stored: u64,
    pub size: u64,
    pub virt: u64,
    pub chunk_fmt: u8,
    pub chunks: Vec<ChunkDesc>,
    pub cipher: Option<CipherDesc>,
    pub digest: Option<u64>,
}

pub fn entries_to_assets(entries: &[TocEntry]) -> Vec<AssetEntry> {
    entries
        .iter()
        .map(|e| AssetEntry {
            path: format!("{:016x}", e.name),
            name: format!("{:016x}", e.name),
            kind: if e.ty == Some(0) {
                AssetKind::Rpf9
            } else {
                AssetKind::Other
            },
            size: e.size,
            support: vec![if e.cipher.is_none() {
                SupportBadge::View
            } else {
                SupportBadge::Gap
            }],
            archive: None,
            joaat: e.hash32,
            conflict: ConflictStatus::Clean,
        })
        .collect()
}

/// Header and TOC already in the clear.
pub fn parse_plain(buf: &[u8]) -> StudioResult<Vec<TocEntry>> {
    if buf.len() < PREFIX_LEN || &buf[..4] != b"9FPR" {
        return Err(StudioError::invalid_format("not an RPF9 archive"));
    }
    let header = parse_rpf9_header(buf, buf.len() as u64, TOC_OFFSET)?;
    if header.crypt_flag != 0 {
        return Err(StudioError::invalid_format(
            "RPF9 TOC is sealed; vise-rpf9 does not ship keys or ciphers",
        ));
    }
    let size = header.toc_size as usize;
    if !(PREFIX_LEN..=buf.len()).contains(&size) {
        return Err(StudioError::out_of_bounds(format!(
            "TOC size {size:#x} is past the buffer ({})",
            buf.len()
        )));
    }
    parse_toc(&header, &buf[..size])
}

pub fn parse_toc(header: &Rpf9Header, buf: &[u8]) -> StudioResult<Vec<TocEntry>> {
    let (desc, idx, data, tidx, tdata) = sections(header)?;
    let ncol = header.columns as usize;
    let ntr = header.trailer_columns as usize;
    let count = header.entry_count as usize;
    let width = header.index_width as usize;
    let nmain = ncol - ntr;
    let end = header.toc_end as usize;
    if tdata > buf.len() || data > end {
        return Err(StudioError::invalid_format("TOC sections out of range"));
    }
    if ncol > 0 && desc + ncol * 24 > buf.len() {
        return Err(StudioError::invalid_format("column descriptors out of range"));
    }
    if ncol == 0 && count != 0 {
        return Err(StudioError::invalid_format(format!(
            "{count} entries and no columns"
        )));
    }

    let mut cols = Vec::with_capacity(ncol);
    for j in 0..ncol {
        let o = desc + j * 24;
        let hash = rd64(buf, o)?;
        let distinct = rd32(buf, o + 8)?;
        let data_off = rd32(buf, o + 12)?;
        let stride = rd16(buf, o + 16)?;
        let least = match hash {
            COL_LOC => 24,
            COL_LOC_RSC => 0x11,
            COL_LOC_ALT => 0x0F,
            COL_NAME | COL_DIGEST | COL_CHUNKS => 8,
            COL_HASH32 => 4,
            COL_CIPHER => 0x38,
            _ => 0,
        };
        if stride < least {
            return Err(StudioError::invalid_format(format!(
                "column {hash:016x} has values of {stride} bytes, not {least}"
            )));
        }
        cols.push((hash, distinct, data_off, stride));
    }

    let find = |hash: u64| cols.iter().position(|c| c.0 == hash);
    let null = if width == 4 {
        u32::MAX as usize
    } else {
        (1usize << (8 * width)) - 1
    };

    let value = |e: usize, j: usize| -> StudioResult<Option<usize>> {
        let (ib, vb, nc, jj) = if j < nmain {
            (idx, data, nmain, j)
        } else {
            (tidx, tdata, ntr, j - nmain)
        };
        let o = ib + (e * nc + jj) * width;
        if o + width > buf.len() {
            return Err(StudioError::invalid_format("column index out of range"));
        }
        let i = match width {
            1 => buf[o] as usize,
            2 => rd16(buf, o)? as usize,
            _ => rd32(buf, o)? as usize,
        };
        let at = vb + cols[j].2 as usize + i * cols[j].3 as usize;
        if i == null {
            return Ok(None);
        }
        if at + cols[j].3 as usize > buf.len() {
            return Err(StudioError::invalid_format("column value out of range"));
        }
        Ok(Some(at))
    };

    let name_c = find(COL_NAME);
    let hash32_c = find(COL_HASH32);
    let cipher_c = find(COL_CIPHER);
    let chunks_c = find(COL_CHUNKS);
    let loc_c = find(COL_LOC);
    let rsc_c = find(COL_LOC_RSC);
    let alt_c = find(COL_LOC_ALT);
    let digest_c = find(COL_DIGEST);

    let mut entries = Vec::with_capacity(count);
    for e in 0..count {
        let get = |c: Option<usize>| -> StudioResult<Option<usize>> {
            match c {
                Some(j) => value(e, j),
                None => Ok(None),
            }
        };
        let mut virt = 0u64;
        let (offset, stored, size, ty) = if let Some(o) = get(rsc_c)? {
            virt = (rd32(buf, o)? & 0x7FFF_FFF0) as u64;
            let phys = (rd32(buf, o + 4)? & 0xFFFF_FFF0) as u64;
            (
                (rd32(buf, o + 12)? as u64) << 4,
                (rd32(buf, o + 8)? as u64) << 4,
                phys + virt,
                buf[o + 0x10],
            )
        } else if let Some(o) = get(loc_c)? {
            (
                (rd64(buf, o)? & 0xFF_FFFF_FFFF) << 4,
                (rd64(buf, o + 8)? & 0xFF_FFFF_FFFF) << 4,
                rd64(buf, o + 16)? & 0xFFF_FFFF_FFFF,
                buf[o + 5],
            )
        } else if let Some(o) = get(alt_c)? {
            (
                (rd32(buf, o + 4)? as u64) << 4,
                (rd32(buf, o)? as u64) << 4,
                rd64(buf, o + 8)? & 0xFFFF_FFFF_FFFF,
                buf[o + 0x0E],
            )
        } else {
            return Err(StudioError::invalid_format(format!(
                "entry {e} has no location"
            )));
        };

        let cipher = match get(cipher_c)? {
            Some(o) => {
                let key_id = rd32(buf, o)?;
                let alg = rd16(buf, o + 4)?;
                if alg != 0x11 {
                    return Err(StudioError::invalid_format(format!(
                        "entry {e}: file cipher alg {alg:#x} is not described"
                    )));
                }
                let mut iv = [0u8; 16];
                iv.copy_from_slice(&buf[o + 6..o + 22]);
                let stripes = [
                    rd64(buf, o + 0x18)?,
                    rd64(buf, o + 0x20)?,
                    rd64(buf, o + 0x28)?,
                    rd64(buf, o + 0x30)?,
                ];
                Some(CipherDesc { key_id, iv, stripes })
            }
            None => None,
        };

        let (chunks, chunk_fmt) = match get(chunks_c)? {
            Some(o) => {
                let rel = rd32(buf, o)? as usize;
                let n = rd16(buf, o + 4)? as usize;
                let fmt = buf[o + 7];
                let t = o + rel;
                if t + n * 8 > buf.len() {
                    return Err(StudioError::invalid_format(format!(
                        "entry {e}: chunk table out of range"
                    )));
                }
                let mut chunks = Vec::with_capacity(n);
                for k in 0..n {
                    chunks.push(chunk_desc(rd64(buf, t + k * 8)?, fmt)?);
                }
                (chunks, fmt)
            }
            None => (Vec::new(), 0),
        };

        entries.push(TocEntry {
            name: match get(name_c)? {
                Some(o) => rd64(buf, o)?,
                None => e as u64,
            },
            hash32: match get(hash32_c)? {
                Some(o) => Some(rd32(buf, o)?),
                None => None,
            },
            ty: (ty != 0xFF).then_some(ty),
            offset,
            stored,
            size,
            virt,
            chunk_fmt,
            chunks,
            cipher,
            digest: match get(digest_c)? {
                Some(o) => Some(rd64(buf, o)?),
                None => None,
            },
        });
    }
    Ok(entries)
}

/// Decode one chunk descriptor. Codecs other than 0 and 3 are recorded, not inflated.
pub fn chunk_desc(d: u64, fmt: u8) -> StudioResult<ChunkDesc> {
    let lo = d as u32;
    let hi = (d >> 32) as u32;
    let top = (d >> 56) as u8;
    Ok(match fmt {
        2 => {
            let pad = (hi >> 26) & 0xF;
            let total = ((d >> 28) as u32) & 0xFFF_FFF0;
            if total < pad {
                return Err(StudioError::invalid_format("chunk total shorter than pad"));
            }
            ChunkDesc {
                stored: total - pad,
                pad,
                size: (lo & 0xFF_FFFF) << 4,
                codec: top >> 6,
            }
        }
        3 => ChunkDesc {
            stored: 0x10000 - ((d >> 16) as u32 & 0xFFFF),
            pad: (d >> 16) as u32 & 0xF,
            size: 0x10000 - (lo & 0xFFFF),
            codec: (top >> 4) & 3,
        },
        4 => {
            let pad = (hi >> 20) & 0xF;
            let total = ((d >> 24) as u32) & 0xFFF_FFF0;
            if total < pad {
                return Err(StudioError::invalid_format("chunk total shorter than pad"));
            }
            ChunkDesc {
                stored: total - pad,
                pad,
                size: lo & 0xFFF_FFFF,
                codec: top & 3,
            }
        }
        _ => {
            return Err(StudioError::invalid_format(format!(
                "unknown chunk table format {fmt}"
            )))
        }
    })
}

fn sections(h: &Rpf9Header) -> StudioResult<(usize, usize, usize, usize, usize)> {
    let ncol = h.columns as usize;
    let ntr = h.trailer_columns as usize;
    let count = h.entry_count as usize;
    let w = h.index_width as usize;
    if !matches!(w, 1 | 2 | 4) || ntr > ncol {
        return Err(StudioError::invalid_format("unexpected column layout"));
    }
    if h.flags & 1 == 0 {
        return Err(StudioError::invalid_format(
            "section alignment flag 0 is not supported",
        ));
    }
    let desc = align(
        0x40 + align(h.chunk_dir_len as usize * 8, 16) + h.chunk_data_len as usize,
        16,
    );
    let idx = align(desc + ncol * 24, w);
    let data = align(idx + (ncol - ntr) * count * w, 8);
    let tidx = align(h.toc_end as usize, w);
    let tdata = align(tidx + ntr * count * w, 8);
    Ok((desc, idx, data, tidx, tdata))
}

fn align(x: usize, a: usize) -> usize {
    if a == 0 {
        return x;
    }
    x.div_ceil(a) * a
}

fn rd16(b: &[u8], o: usize) -> StudioResult<u16> {
    let s = b.get(o..o + 2).ok_or_else(|| StudioError::out_of_bounds("u16"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn rd32(b: &[u8], o: usize) -> StudioResult<u32> {
    let s = b.get(o..o + 4).ok_or_else(|| StudioError::out_of_bounds("u32"))?;
    Ok(u32::from_le_bytes(s.try_into().unwrap()))
}

fn rd64(b: &[u8], o: usize) -> StudioResult<u64> {
    let s = b.get(o..o + 8).ok_or_else(|| StudioError::out_of_bounds("u64"))?;
    Ok(u64::from_le_bytes(s.try_into().unwrap()))
}

/// Read a plaintext entry body. Codec 0 is a copy. Codec 3 is zlib.
/// No chunk table and `size > stored` is raw deflate. Any other codec is refused.
/// A cipher descriptor is not applied.
pub fn read_plain(entry: &TocEntry, stored_bytes: &[u8]) -> StudioResult<Vec<u8>> {
    if entry.cipher.is_some() {
        return Err(StudioError::invalid_format(
            "entry body is sealed; vise-rpf9 does not ship a content cipher",
        ));
    }
    if entry.stored > stored_bytes.len() as u64 {
        return Err(StudioError::out_of_bounds(format!(
            "entry stored {} bytes but only {} were provided",
            entry.stored,
            stored_bytes.len()
        )));
    }
    if entry.size > isize::MAX as u64 {
        return Err(StudioError::invalid_format("entry size is not a buffer length"));
    }
    let data = &stored_bytes[..entry.stored as usize];
    let chunked: usize = entry
        .chunks
        .iter()
        .map(|c| c.stored as usize + c.pad as usize)
        .sum();
    let mut pos = if entry.chunks.is_empty() {
        0
    } else {
        data.len().checked_sub(chunked).ok_or_else(|| {
            StudioError::invalid_format("chunks larger than the stored data")
        })?
    };
    if entry.chunks.is_empty() && entry.size > entry.stored {
        pos = zero_lead(data);
    }
    if entry.chunks.is_empty() && entry.stored >= entry.size.saturating_add(16) {
        pos = zero_lead(data).min(data.len().saturating_sub(entry.size as usize) & !15);
    }
    if entry.chunks.is_empty() {
        if entry.size > entry.stored {
            let max_out = usize::try_from(entry.size).unwrap_or(usize::MAX);
            let out = inflate_raw(&data[pos..], max_out)?;
            if out.len() as u64 != entry.size {
                return Err(StudioError::invalid_format(format!(
                    "deflate entry inflated to {} bytes, not {}",
                    out.len(),
                    entry.size
                )));
            }
            return Ok(out);
        }
        let start = pos.min(data.len());
        let mut out = data[start..].to_vec();
        let keep = entry.size as usize;
        if out.len() > keep {
            out.truncate(keep);
        }
        return Ok(out);
    }

    let mut out = Vec::new();
    for c in &entry.chunks {
        let piece = data.get(pos..pos + c.stored as usize).ok_or_else(|| {
            StudioError::invalid_format("chunk past the stored data")
        })?;
        match c.codec {
            0 => {
                let n = (c.size as usize).min(piece.len());
                out.extend_from_slice(&piece[..n]);
            }
            3 => {
                let inflated = inflate_zlib_bounded(piece, c.size as usize)?;
                if inflated.len() != c.size as usize {
                    return Err(StudioError::invalid_format(format!(
                        "zlib chunk inflated to {} bytes, not {}",
                        inflated.len(),
                        c.size
                    )));
                }
                out.extend_from_slice(&inflated);
            }
            other => {
                return Err(StudioError::unsupported_compression(format!(
                    "chunk codec {other} is not supported"
                )));
            }
        }
        pos += c.stored as usize + c.pad as usize;
    }
    if out.len() as u64 != entry.size {
        return Err(StudioError::invalid_format(format!(
            "entry decodes to {} bytes, not {}",
            out.len(),
            entry.size
        )));
    }
    Ok(out)
}

fn zero_lead(data: &[u8]) -> usize {
    let mut pos = 0;
    while data.get(pos..pos + 16).is_some_and(|b| b.iter().all(|&x| x == 0)) {
        pos += 16;
    }
    pos
}

/// When the entry is an uncompressed nested archive, return its header.
pub fn nested_header(entry: &TocEntry, archive: &[u8], base: u64) -> Option<Rpf9Header> {
    if entry.cipher.is_some() || !entry.chunks.is_empty() || entry.stored < PREFIX_LEN as u64 {
        return None;
    }
    let at = (base + entry.offset) as usize;
    let end = at.checked_add(PREFIX_LEN)?;
    let window = archive.get(at..end)?;
    if &window[..4] != b"9FPR" {
        return None;
    }
    parse_rpf9_header(window, entry.stored, TOC_OFFSET).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vise_inflate::deflate_stored_zlib;

    /// Two clear entries: location + name. Same shape as a hand-built open TOC.
    fn two_entry_toc() -> Vec<u8> {
        let mut t = vec![0u8; 0xC0];
        t[..4].copy_from_slice(b"9FPR");
        t[4..8].copy_from_slice(&0xC0u32.to_le_bytes());
        t[8..12].copy_from_slice(&0xC0u32.to_le_bytes());
        t[0x19] = b'z';
        t[0x20] = 2;
        t[0x24] = 2;
        t[0x2C] = 1;
        t[0x2D] = 0x0F;
        let cols = [(COL_LOC, 24u16, 0u32), (COL_NAME, 8, 48)];
        for (j, (h, stride, off)) in cols.iter().enumerate() {
            let o = 0x40 + j * 24;
            t[o..o + 8].copy_from_slice(&h.to_le_bytes());
            t[o + 8..o + 12].copy_from_slice(&2u32.to_le_bytes());
            t[o + 12..o + 16].copy_from_slice(&off.to_le_bytes());
            t[o + 16..o + 18].copy_from_slice(&stride.to_le_bytes());
        }
        t[0x70..0x74].copy_from_slice(&[0, 0, 1, 1]);
        // entry 0 location: offset 0x10 (stored in 40-bit units << 4), stored 0x20, size 4, type 0xFF
        // word0 = 1 → offset 0x10
        t[0x78..0x80].copy_from_slice(&1u64.to_le_bytes());
        t[0x80..0x88].copy_from_slice(&2u64.to_le_bytes());
        t[0x88..0x90].copy_from_slice(&4u64.to_le_bytes());
        t[0x78 + 5] = 0xFF;
        // entry 1: name hash lives at data+48 = 0xA8, second name at 0xB0
        t[0xA8..0xB0].copy_from_slice(&0x1111_u64.to_le_bytes());
        t[0xB0..0xB8].copy_from_slice(&0x2222_u64.to_le_bytes());
        t
    }

    #[test]
    fn clear_toc_lists_two_entries() {
        let t = two_entry_toc();
        let entries = parse_plain(&t).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, 0x1111);
        assert_eq!(entries[1].name, 0x2222);
        assert_eq!(entries[0].offset, 0x10);
        assert_eq!(entries[0].stored, 0x20);
        assert_eq!(entries[0].size, 4);
        assert_eq!(entries[0].ty, None);
        let info = parse_rpf9_header(&t, t.len() as u64, TOC_OFFSET).unwrap().to_info();
        let assets = NoKey.open_toc(&info, &t).unwrap();
        assert_eq!(assets.len(), 2);
        assert_eq!(assets[0].name, "0000000000001111");
    }

    #[test]
    fn sealed_header_refuses_parse_plain() {
        let mut t = two_entry_toc();
        t[0x2E] = 0x09;
        let err = parse_plain(&t).unwrap_err();
        assert!(err.detail.contains("does not ship keys"));
        let info = parse_rpf9_header(&t, t.len() as u64, TOC_OFFSET).unwrap().to_info();
        assert!(NoKey.open_toc(&info, &t).is_err());
    }

    #[test]
    fn stored_and_zlib_and_unknown_codec() {
        let plain = b"vise";
        let mut stored_entry = TocEntry {
            name: 1,
            hash32: None,
            ty: None,
            offset: 0,
            stored: 16,
            size: 4,
            virt: 0,
            chunk_fmt: 0,
            chunks: Vec::new(),
            cipher: None,
            digest: None,
        };
        let mut raw = plain.to_vec();
        raw.resize(16, 0);
        assert_eq!(read_plain(&stored_entry, &raw).unwrap(), plain);

        let z = deflate_stored_zlib(plain);
        stored_entry.chunks = vec![ChunkDesc {
            stored: z.len() as u32,
            pad: 0,
            size: 4,
            codec: 3,
        }];
        stored_entry.stored = z.len() as u64;
        stored_entry.chunk_fmt = 3;
        assert_eq!(read_plain(&stored_entry, &z).unwrap(), plain);

        stored_entry.chunks[0].codec = 1;
        let err = read_plain(&stored_entry, &z).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::UnsupportedCompression);
    }

    #[test]
    fn chunk_format_3_round_trip_fields() {
        // stored = 0x10000 - 0x10 = 65520, pad = 0, size = 0x10000 - 4 = 65532, codec 3
        let d = (3u64 << 60) | (0x10u64 << 16) | 4;
        let c = chunk_desc(d, 3).unwrap();
        assert_eq!(c.codec, 3);
        assert_eq!(c.pad, 0);
        assert_eq!(c.stored, 0x10000 - 0x10);
        assert_eq!(c.size, 0x10000 - 4);
        assert!(chunk_desc(0, 9).is_err());
    }
}
