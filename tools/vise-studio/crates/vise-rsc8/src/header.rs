//! Loose RSC8 envelope. Layout matches `scripts/stream-prop/rsc8.py`.

use vise_studio_api::{Rsc8HeaderInfo, StudioError, StudioResult};

/// Little-endian `RSC8` (`0x38435352`).
pub const MAGIC: u32 = 0x3843_5352;
pub const HEADER_SIZE: usize = 16;
pub const PAGE_SIZE: u32 = 0x1_0000;
pub const SYSTEM_SIZE_MASK: u32 = 0x7FFF_FFF0;
pub const GRAPHICS_SIZE_MASK: u32 = 0xFFFF_FFF0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prefix {
    pub version: u32,
    pub version_nibble: u8,
    pub sys_flags: u32,
    pub gfx_flags: u32,
    pub virtual_size: u32,
    pub physical_size: u32,
}

pub fn parse_header(bytes: &[u8]) -> StudioResult<Rsc8HeaderInfo> {
    let prefix = read_prefix(bytes)?;
    Ok(info_from(&prefix))
}

pub(crate) fn read_prefix(bytes: &[u8]) -> StudioResult<Prefix> {
    if bytes.len() < HEADER_SIZE {
        return Err(StudioError::invalid_format(format!(
            "RSC8 header is {} bytes; need {HEADER_SIZE}",
            bytes.len()
        )));
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    if magic != MAGIC {
        return Err(StudioError::invalid_format(format!(
            "RSC8 magic is {magic:#010x}"
        )));
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let sys_flags = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let gfx_flags = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    let version_nibble = (((sys_flags & 0xF) << 4) | (gfx_flags & 0xF)) as u8;
    let virtual_size = page_len(sys_flags & SYSTEM_SIZE_MASK, "system")?;
    let physical_size = page_len(gfx_flags & GRAPHICS_SIZE_MASK, "graphics")?;
    Ok(Prefix {
        version,
        version_nibble,
        sys_flags,
        gfx_flags,
        virtual_size,
        physical_size,
    })
}

pub(crate) fn info_from(prefix: &Prefix) -> Rsc8HeaderInfo {
    Rsc8HeaderInfo {
        path: String::new(),
        version: prefix.version,
        virtual_size: prefix.virtual_size,
        physical_size: prefix.physical_size,
        resource_type: format!("rsc8/{:02x}", prefix.version_nibble),
    }
}

/// Pages up to 64 KiB stay 16-byte aligned (the size masks already clear the
/// low nibble). A page larger than 64 KiB must be a whole 64 KiB block.
pub(crate) fn page_len(size: u32, label: &str) -> StudioResult<u32> {
    if size > PAGE_SIZE && size % PAGE_SIZE != 0 {
        return Err(StudioError::invalid_format(format!(
            "{label} page {size:#x} is larger than 64 KiB and is not a whole 64 KiB block"
        )));
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_magic_and_unaligned_large_page() {
        assert!(parse_header(b"XXXX").is_err());
        let mut bad = vec![0u8; 16];
        bad[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        bad[8..12].copy_from_slice(&0x1_0010u32.to_le_bytes());
        let err = parse_header(&bad).unwrap_err();
        assert!(err.detail.contains("64 KiB"));
    }
}
