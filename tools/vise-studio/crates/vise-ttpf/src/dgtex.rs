//! DGTX v2 (`.dgtex`) files read by `plugins/vise-textures`.
//!
//! 512-byte header plus the tiled BC payload. `record` is the 16-byte ETPF template.
//! The page address inside that record is cleared on write, matching `dgtex.py`.

use crate::bc;
use crate::rds5;
use crate::swizzle;
use serde::{Deserialize, Serialize};
use vise_studio_api::{ImageRgba, StudioError, StudioResult};

pub const HEAD_BYTES: usize = 512;
pub const VERSION: u32 = 2;
pub const ACTION_REPLACE: u32 = 1;
pub const ACTION_ADD: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DgtexFile {
    pub action: u32,
    pub align: u32,
    pub key: u64,
    pub record: [u8; 16],
    pub pieces: Vec<u32>,
    pub pool_rel: String,
    pub data: Vec<u8>,
}

pub fn valid_pool_rel(rel: &str) -> bool {
    if rel.is_empty() || rel.len() > 300 || !rel.is_ascii() {
        return false;
    }
    let b = rel.as_bytes();
    if b[0] == b'\\' || b[0] == b'/' || b[b.len() - 1] == b'\\' || b[b.len() - 1] == b'/' {
        return false;
    }
    let mut start = 0usize;
    for i in 0..=rel.len() {
        if i == rel.len() || b[i] == b'\\' || b[i] == b'/' {
            let part = &rel[start..i];
            if part.is_empty() || part == ".." {
                return false;
            }
            start = i + 1;
            continue;
        }
        let c = b[i];
        if c < 0x20 || c >= 0x7F || c == b':' {
            return false;
        }
    }
    true
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

pub fn read_dgtex(bytes: &[u8]) -> StudioResult<DgtexFile> {
    if bytes.len() < HEAD_BYTES || &bytes[0..4] != b"DGTX" {
        return Err(StudioError::invalid_format("not a .dgtex file"));
    }
    let version = u32_at(bytes, 4);
    if version != VERSION {
        return Err(StudioError::invalid_format(format!(
            "unsupported .dgtex version {version}"
        )));
    }
    let action = u32_at(bytes, 8);
    if action != ACTION_REPLACE && action != ACTION_ADD {
        return Err(StudioError::invalid_format(format!("unknown texture action {action}")));
    }
    let align = u32_at(bytes, 12);
    if align != 4096 && align != 65536 {
        return Err(StudioError::invalid_format(format!("bad texture alignment {align}")));
    }
    let key = u64_at(bytes, 16);
    let mut record = [0u8; 16];
    record.copy_from_slice(&bytes[24..40]);
    let size = u32_at(bytes, 40) as usize;
    let piece_count = u32_at(bytes, 44);
    let pool_len = u16_at(bytes, 176) as usize;
    if piece_count == 0 || piece_count > 32 || pool_len == 0 || pool_len > 300 {
        return Err(StudioError::invalid_format("damaged header"));
    }
    if 48 + piece_count as usize * 4 > 176 || 178 + pool_len > HEAD_BYTES {
        return Err(StudioError::invalid_format("damaged header"));
    }
    let mut pieces = Vec::with_capacity(piece_count as usize);
    let mut sum = 0usize;
    for i in 0..piece_count as usize {
        let piece = u32_at(bytes, 48 + i * 4);
        if piece == 0 || piece % 4096 != 0 {
            return Err(StudioError::invalid_format("a data piece is not a whole number of 4 KiB pages"));
        }
        sum += piece as usize;
        pieces.push(piece);
    }
    let pool_bytes = &bytes[178..178 + pool_len];
    let pool_rel = std::str::from_utf8(pool_bytes)
        .map_err(|_| StudioError::invalid_format("pool path is not ASCII"))?
        .to_string();
    if !valid_pool_rel(&pool_rel) {
        return Err(StudioError::invalid_format(format!("bad pool path '{pool_rel}'")));
    }
    if bytes.len() != HEAD_BYTES + size || sum != size {
        return Err(StudioError::invalid_format("damaged .dgtex data"));
    }
    Ok(DgtexFile {
        action,
        align,
        key,
        record,
        pieces,
        pool_rel,
        data: bytes[HEAD_BYTES..].to_vec(),
    })
}

pub fn write_dgtex(file: &DgtexFile) -> StudioResult<Vec<u8>> {
    if file.action != ACTION_REPLACE && file.action != ACTION_ADD {
        return Err(StudioError::invalid_argument("unknown texture action"));
    }
    if file.align != 4096 && file.align != 65536 {
        return Err(StudioError::invalid_argument("alignment must be 4096 or 65536"));
    }
    if file.record.len() != 16 || file.data.len() % 4096 != 0 || !(1..=32).contains(&file.pieces.len()) {
        return Err(StudioError::invalid_argument("bad .dgtex inputs"));
    }
    let sum: u64 = file.pieces.iter().map(|p| *p as u64).sum();
    if sum != file.data.len() as u64 || file.pieces.iter().any(|p| *p == 0 || p % 4096 != 0) {
        return Err(StudioError::invalid_argument("pieces must be 4 KiB multiples summing to the texture data"));
    }
    let rel = file.pool_rel.replace('/', "\\");
    if !valid_pool_rel(&rel) {
        return Err(StudioError::invalid_argument("bad pool path for .dgtex"));
    }
    let mut rec = file.record;
    let address = u32::from_le_bytes(rec[8..12].try_into().unwrap()) & !0x1F_FFFF;
    rec[8..12].copy_from_slice(&address.to_le_bytes());
    let mut head = vec![0u8; HEAD_BYTES];
    head[0..4].copy_from_slice(b"DGTX");
    head[4..8].copy_from_slice(&VERSION.to_le_bytes());
    head[8..12].copy_from_slice(&file.action.to_le_bytes());
    head[12..16].copy_from_slice(&file.align.to_le_bytes());
    head[16..24].copy_from_slice(&file.key.to_le_bytes());
    head[24..40].copy_from_slice(&rec);
    head[40..44].copy_from_slice(&(file.data.len() as u32).to_le_bytes());
    head[44..48].copy_from_slice(&(file.pieces.len() as u32).to_le_bytes());
    for (i, piece) in file.pieces.iter().enumerate() {
        head[48 + i * 4..52 + i * 4].copy_from_slice(&piece.to_le_bytes());
    }
    let rel_b = rel.as_bytes();
    head[176..178].copy_from_slice(&(rel_b.len() as u16).to_le_bytes());
    head[178..178 + rel_b.len()].copy_from_slice(rel_b);
    head.extend_from_slice(&file.data);
    Ok(head)
}

/// Detile mip 0 and decode it to straight RGBA8.
pub fn decode_dgtex_to_rgba(bytes: &[u8]) -> StudioResult<ImageRgba> {
    let file = read_dgtex(bytes)?;
    let (width, height, mips, format, _depth, _dim, mode, _) = rds5::descriptor_fields(&file.record);
    let element = swizzle::element_bytes(format).ok_or_else(|| {
        StudioError::invalid_argument(format!("unsupported texture format {format}"))
    })?;
    if !matches!(format, bc::BC1_UNORM | bc::BC1_UNORM_SRGB | bc::BC3_UNORM | bc::BC3_UNORM_SRGB | bc::BC5_UNORM | bc::BC5_SNORM | bc::BC7_UNORM | bc::BC7_UNORM_SRGB)
    {
        return Err(StudioError::invalid_argument(format!("no RGBA decoder for format {format}")));
    }
    let tile = swizzle::tile_for_mode(mode);
    if file.align != tile {
        return Err(StudioError::invalid_format(format!(
            "dgtex align {} does not match descriptor tile mode {tile}",
            file.align
        )));
    }
    let linear = swizzle::detile_blocks(&file.data, width, height, element, 4, tile)?;
    let mut image = bc::decode_bc_to_rgba(format, width, height, &linear, &file.pool_rel)?;
    image.mip_count = mips.max(1);
    Ok(image)
}

/// Encode an RGBA8 image as a single-mip tiled `.dgtex` (64 KiB tiles when `mode` selects them).
pub fn rgba_to_dgtex(
    rgba: &[u8],
    width: u32,
    height: u32,
    format: u32,
    action: u32,
    key: u64,
    pool_rel: &str,
    mode: u32,
) -> StudioResult<Vec<u8>> {
    let element = swizzle::element_bytes(format).ok_or_else(|| StudioError::invalid_argument("unsupported texture format"))?;
    let blocks = bc::encode_rgba(format, rgba, width, height)?;
    let tile = swizzle::tile_for_mode(mode);
    let tiled = swizzle::tile_blocks(&blocks, width, height, element, 4, tile)?;
    if tiled.len() % 4096 != 0 {
        return Err(StudioError::invalid_argument("tiled payload is not a multiple of 4 KiB"));
    }
    let mut pieces = Vec::new();
    let mut left = tiled.len();
    while left > 0 {
        let take = left.min(1 << 20);
        let take = take - take % 4096;
        let take = if take == 0 { left } else { take.min(left) };
        pieces.push(take as u32);
        left -= take;
    }
    if pieces.len() > 32 {
        return Err(StudioError::invalid_argument("texture needs more than 32 pieces"));
    }
    let record = rds5::pack_descriptor(width, height, 1, format, mode, 0);
    write_dgtex(&DgtexFile {
        action,
        align: tile,
        key,
        record,
        pieces,
        pool_rel: pool_rel.to_string(),
        data: tiled,
    })
}
