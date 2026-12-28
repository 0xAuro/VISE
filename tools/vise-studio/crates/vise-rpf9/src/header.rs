//! Plaintext 64-byte RPF9 prefix. The TOC cipher is not implemented.
//!
//! Layout matches the measured vicerpf header (little-endian). Byte `+0x04` is
//! `toc_size` (header + TOC + trailer read up front), not a payload cursor.
//! Sealed vs open is the crypt byte at `+0x2E` only. A decrypted TOC is binary,
//! and a sealed TOC can contain ASCII by chance.

use serde::{Deserialize, Serialize};
use vise_studio_api::{Rpf9HeaderInfo, StudioError, StudioResult};

/// On-disk magic `9FPR` (`39 46 50 52`), little-endian fourcc `0x52504639`.
pub const MAGIC: &[u8; 4] = b"9FPR";
/// Little-endian word stored at `+0x00`.
pub const MAGIC_U32: u32 = 0x5250_4639;
/// Bytes of the plaintext prefix that sit in front of the TOC.
pub const PREFIX_LEN: usize = 0x40;
/// TOC bytes begin here in every archive.
pub const TOC_OFFSET: u64 = 0x40;

/// Verified plaintext header. No key material.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rpf9Header {
    pub magic: u32,
    pub entry_count: u32,
    pub toc_size: u32,
    /// Start of the trailer (`+0x08`). End of the main TOC.
    pub toc_end: u32,
    /// Bytes after the last entry (`+0x0C`). Not a name table. Multiple of 16.
    pub trailing_block: u32,
    pub archive_id: u64,
    pub platform_byte: u8,
    /// `'z'` → `"Xbox Series (z)"`, `'y'` → `"PC (y)"`, `'p'` → `"PS5 (p)"`.
    pub platform: String,
    pub chunk_dir_len: u16,
    pub chunk_data_len: u32,
    pub columns: u16,
    pub trailer_columns: u16,
    pub type_hash: u32,
    pub index_width: u8,
    pub flags: u8,
    /// `+0x2E`. `0x00` open, `0x09` Xbox sealed (bootstrap id stays outside this crate).
    pub crypt_flag: u8,
    pub is_encrypted: bool,
    pub digest_len: u32,
    /// Length of the buffer or file this header was read from. `0` when unknown.
    pub file_size: u64,
    /// Byte offset of the TOC. `0x40` for an archive whose header is at the start of `bytes`.
    pub toc_offset: u64,
}

/// Inspector view: honest header fields plus nested plaintext archives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rpf9Report {
    pub magic: String,
    pub entry_count: u32,
    pub toc_size: u32,
    pub platform: String,
    pub crypt_flag: u8,
    pub is_encrypted: bool,
    pub file_size: u64,
    pub toc_offset: u64,
    pub toc_end: u32,
    pub archive_id: u64,
    pub columns: u16,
    pub trailer_columns: u16,
    pub index_width: u8,
    pub nested: Vec<NestedRpf9>,
}

/// A nested `9FPR` recognised from its plaintext header. Not a decrypted child.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NestedRpf9 {
    pub offset: u64,
    pub entry_count: u32,
    pub toc_size: u32,
    pub platform: String,
    pub crypt_flag: u8,
    pub is_encrypted: bool,
}

impl Rpf9Header {
    pub fn to_info(&self) -> Rpf9HeaderInfo {
        Rpf9HeaderInfo {
            path: String::new(),
            entry_count: self.entry_count,
            // Historical shell field. Value is `toc_end` (`+0x08`), not a name table.
            names_length: self.toc_end,
            encryption: encryption_label(self.crypt_flag),
            platform: self.platform.clone(),
        }
    }

    pub fn to_report(&self, nested: Vec<NestedRpf9>) -> Rpf9Report {
        Rpf9Report {
            magic: "9FPR".to_string(),
            entry_count: self.entry_count,
            toc_size: self.toc_size,
            platform: self.platform.clone(),
            crypt_flag: self.crypt_flag,
            is_encrypted: self.is_encrypted,
            file_size: self.file_size,
            toc_offset: self.toc_offset,
            toc_end: self.toc_end,
            archive_id: self.archive_id,
            columns: self.columns,
            trailer_columns: self.trailer_columns,
            index_width: self.index_width,
            nested,
        }
    }
}

pub fn platform_label(byte: u8) -> String {
    match byte {
        b'z' => "Xbox Series (z)".to_string(),
        b'y' => "PC (y)".to_string(),
        b'p' => "PS5 (p)".to_string(),
        other if other.is_ascii_graphic() => format!("unknown ({})", other as char),
        other => format!("unknown ({other:#04x})"),
    }
}

pub fn encryption_label(crypt: u8) -> String {
    if crypt == 0 {
        "none".to_string()
    } else {
        format!("sealed/{crypt:#04x}")
    }
}

/// Parse the 64-byte plaintext prefix into the shell header.
///
/// Does not require the TOC to be present in `bytes`. `file_size` is `bytes.len()`.
pub fn parse_header(bytes: &[u8]) -> StudioResult<Rpf9HeaderInfo> {
    Ok(parse_rpf9_header(bytes, bytes.len() as u64, TOC_OFFSET)?.to_info())
}

pub fn parse_rpf9_header(bytes: &[u8], file_size: u64, toc_offset: u64) -> StudioResult<Rpf9Header> {
    if bytes.len() < PREFIX_LEN {
        return Err(StudioError::invalid_format(format!(
            "RPF9 prefix is {} bytes; need {PREFIX_LEN}",
            bytes.len()
        )));
    }
    if &bytes[0..4] != MAGIC {
        return Err(StudioError::invalid_format(format!(
            "RPF9 magic is {:02X} {:02X} {:02X} {:02X}",
            bytes[0], bytes[1], bytes[2], bytes[3]
        )));
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    if magic != MAGIC_U32 {
        return Err(StudioError::invalid_format("RPF9 magic word mismatch"));
    }
    let toc_size = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if toc_size < PREFIX_LEN as u32 {
        return Err(StudioError::invalid_format(format!(
            "RPF9 toc_size {toc_size:#x} is shorter than the 64-byte prefix"
        )));
    }
    let platform_byte = bytes[0x19];
    let crypt_flag = bytes[0x2E];
    Ok(Rpf9Header {
        magic,
        entry_count: u32::from_le_bytes(bytes[0x24..0x28].try_into().unwrap()),
        toc_size,
        toc_end: u32::from_le_bytes(bytes[0x08..0x0C].try_into().unwrap()),
        trailing_block: u32::from_le_bytes(bytes[0x0C..0x10].try_into().unwrap()),
        archive_id: u64::from_le_bytes(bytes[0x10..0x18].try_into().unwrap()),
        platform_byte,
        platform: platform_label(platform_byte),
        chunk_dir_len: u16::from_le_bytes(bytes[0x1A..0x1C].try_into().unwrap()),
        chunk_data_len: u32::from_le_bytes(bytes[0x1C..0x20].try_into().unwrap()),
        columns: u16::from_le_bytes(bytes[0x20..0x22].try_into().unwrap()),
        trailer_columns: u16::from_le_bytes(bytes[0x22..0x24].try_into().unwrap()),
        type_hash: u32::from_le_bytes(bytes[0x28..0x2C].try_into().unwrap()),
        index_width: bytes[0x2C],
        flags: bytes[0x2D],
        crypt_flag,
        is_encrypted: crypt_flag != 0,
        digest_len: u32::from_le_bytes(bytes[0x30..0x34].try_into().unwrap()),
        file_size,
        toc_offset,
    })
}

/// `toc_size` when `bytes` starts with a plausible prefix. Used as the carve start.
pub(crate) fn toc_size_of(bytes: &[u8]) -> Option<usize> {
    let header = parse_rpf9_header(bytes, bytes.len() as u64, TOC_OFFSET).ok()?;
    let start = header.toc_size as usize;
    if start <= bytes.len() {
        Some(start)
    } else {
        None
    }
}

/// True when a 64-byte window is a nested archive header we are willing to list.
pub(crate) fn is_listable_nested(bytes: &[u8]) -> Option<Rpf9Header> {
    let header = parse_rpf9_header(bytes, 0, TOC_OFFSET).ok()?;
    if bytes[0x18] != 0 {
        return None;
    }
    if !matches!(header.crypt_flag, 0x00 | 0x09) {
        return None;
    }
    if !matches!(header.platform_byte, b'z' | b'p' | b'y') {
        return None;
    }
    Some(header)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix(toc_size: u32, toc_end: u32, entries: u32, crypt: u8, platform: u8) -> Vec<u8> {
        let mut buf = vec![0u8; toc_size.max(PREFIX_LEN as u32) as usize];
        buf[0..4].copy_from_slice(b"9FPR");
        buf[4..8].copy_from_slice(&toc_size.to_le_bytes());
        buf[8..12].copy_from_slice(&toc_end.to_le_bytes());
        buf[0x19] = platform;
        buf[0x24..0x28].copy_from_slice(&entries.to_le_bytes());
        buf[0x2E] = crypt;
        buf
    }

    #[test]
    fn sealed_crypt_is_not_opened_by_ascii() {
        let mut bytes = prefix(0x80, 0x60, 265, 0x09, b'z');
        bytes[PREFIX_LEN..0x80].fill(b'A');
        let header = parse_rpf9_header(&bytes, bytes.len() as u64, TOC_OFFSET).unwrap();
        assert_eq!(header.magic, MAGIC_U32);
        assert_eq!(header.entry_count, 265);
        assert_eq!(header.toc_size, 0x80);
        assert_eq!(header.toc_end, 0x60);
        assert_eq!(header.platform, "Xbox Series (z)");
        assert_eq!(header.crypt_flag, 0x09);
        assert!(header.is_encrypted);
        let info = header.to_info();
        assert_eq!(info.encryption, "sealed/0x09");
        assert_eq!(info.names_length, 0x60);
        assert_eq!(info.platform, "Xbox Series (z)");
    }

    #[test]
    fn crypt_zero_is_open_even_when_toc_is_binary() {
        let mut bytes = prefix(0x80, 0x80, 2, 0x00, b'y');
        bytes[PREFIX_LEN] = 0xFF;
        let header = parse_header(&bytes).unwrap();
        assert_eq!(header.encryption, "none");
        assert_eq!(header.platform, "PC (y)");
        assert_eq!(header.entry_count, 2);
    }

    #[test]
    fn header_only_slice_does_not_need_the_toc() {
        let full = prefix(0x4660, 0x3C00, 265, 0x09, b'z');
        let header = parse_rpf9_header(&full[..64], 4_407_626_384, TOC_OFFSET).unwrap();
        assert_eq!(header.toc_size, 0x4660);
        assert_eq!(header.entry_count, 265);
        assert_eq!(header.file_size, 4_407_626_384);
        assert!(header.is_encrypted);
    }

    #[test]
    fn bad_magic_and_short_prefix_fail() {
        assert!(parse_header(b"RPF9").is_err());
        let mut bad = vec![0u8; 64];
        bad[0..4].copy_from_slice(b"RPF9");
        bad[4..8].copy_from_slice(&64u32.to_le_bytes());
        assert!(parse_header(&bad).is_err());
        let mut short_toc = vec![0u8; 64];
        short_toc[0..4].copy_from_slice(b"9FPR");
        short_toc[4..8].copy_from_slice(&32u32.to_le_bytes());
        assert!(parse_header(&short_toc).is_err());
    }
}
