//! Uncompressed and zlib page split for a loose RSC8 resource.
//!
//! Oodle and any other compressor are refused. This file does not decode them.

use vise_inflate::inflate_zlib;
use vise_studio_api::{Rsc8HeaderInfo, StudioError, StudioResult};

use crate::header::{
    info_from, read_prefix, GRAPHICS_SIZE_MASK, HEADER_SIZE, MAGIC, PAGE_SIZE, SYSTEM_SIZE_MASK,
};

/// Decoded loose resource: header plus the two page images (padding included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rsc8Image {
    pub header: Rsc8HeaderInfo,
    pub system_bytes: Vec<u8>,
    pub graphics_bytes: Vec<u8>,
}

/// Split a loose RSC8 file into system and graphics pages.
///
/// A buffer whose payload is exactly the declared pages is returned raw.
/// A shorter payload, or a longer payload that starts with a zlib wrapper, is
/// inflated with [`inflate_zlib`]. Anything else (including Oodle) is
/// [`StudioError::unsupported_compression`](vise_studio_api::StudioError::unsupported_compression).
pub fn unpack_loose(bytes: &[u8]) -> StudioResult<Rsc8Image> {
    let prefix = read_prefix(bytes)?;
    let pages = (prefix.virtual_size as usize)
        .saturating_add(prefix.physical_size as usize);
    let payload = bytes.get(HEADER_SIZE..).unwrap_or_default();
    let raw = if payload.len() == pages {
        payload.to_vec()
    } else if is_zlib(payload) {
        let inflated = inflate_zlib(payload)?;
        if inflated.len() < pages {
            return Err(StudioError::invalid_format(format!(
                "inflated RSC8 is {} bytes; pages need {pages}",
                inflated.len()
            )));
        }
        inflated
    } else if payload.len() > pages {
        payload[..pages].to_vec()
    } else {
        return Err(StudioError::unsupported_compression(
            "RSC8 payload is not zlib and is shorter than the declared pages (Oodle or unknown)",
        ));
    };

    let (system_bytes, rest) = raw.split_at(prefix.virtual_size as usize);
    let graphics_bytes = rest[..prefix.physical_size as usize].to_vec();
    Ok(Rsc8Image {
        header: info_from(&prefix),
        system_bytes: system_bytes.to_vec(),
        graphics_bytes,
    })
}

/// Write an uncompressed RSC8 resource.
///
/// `version` is the resource nibble stored in the low byte of the version dword
/// (`0x1F00 | version`) and split across the system and graphics flag nibbles,
/// matching `scripts/stream-prop/rsc8.py`.
///
/// Panics if a padded section does not fit its size mask.
pub fn pack_uncompressed(version: u8, system: &[u8], graphics: &[u8]) -> Vec<u8> {
    let system = pad(system, SYSTEM_SIZE_MASK);
    let graphics = pad(graphics, GRAPHICS_SIZE_MASK);
    let version_dword = 0x1F00 | u32::from(version);
    let sys_flags = (u32::from(version) >> 4) & 0xF | system.len() as u32;
    let gfx_flags = u32::from(version) & 0xF | graphics.len() as u32;
    let mut out = Vec::with_capacity(HEADER_SIZE + system.len() + graphics.len());
    out.extend_from_slice(&MAGIC.to_le_bytes());
    out.extend_from_slice(&version_dword.to_le_bytes());
    out.extend_from_slice(&sys_flags.to_le_bytes());
    out.extend_from_slice(&gfx_flags.to_le_bytes());
    out.extend_from_slice(&system);
    out.extend_from_slice(&graphics);
    out
}

fn pad(section: &[u8], size_mask: u32) -> Vec<u8> {
    let alignment = if section.len() > PAGE_SIZE as usize {
        PAGE_SIZE as usize
    } else {
        16
    };
    let slack = (alignment - (section.len() % alignment)) % alignment;
    let size = section.len() + slack;
    assert!(
        size <= size_mask as usize,
        "RSC8 section of {size:#x} bytes does not fit size mask {size_mask:#x}"
    );
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(section);
    out.resize(size, 0);
    out
}

fn is_zlib(data: &[u8]) -> bool {
    if data.len() < 6 {
        return false;
    }
    let cmf = data[0];
    let flg = data[1];
    let cm = cmf & 0x0f;
    let cinfo = cmf >> 4;
    cm == 8
        && cinfo <= 7
        && (u16::from(cmf) * 256 + u16::from(flg)) % 31 == 0
        && flg & 0x20 == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use vise_inflate::deflate_stored_zlib;
    use vise_studio_api::StudioErrorKind;

    #[test]
    fn uncompressed_round_trip_and_large_page_pad() {
        let packed = pack_uncompressed(0x2F, b"system-page!!", b"gfx");
        assert_eq!(&packed[0..4], b"RSC8");
        let header = crate::parse_header(&packed).unwrap();
        assert_eq!(header.version, 0x1F2F);
        assert_eq!(header.resource_type, "rsc8/2f");
        assert_eq!(header.virtual_size, 16);
        assert_eq!(header.physical_size, 16);
        let image = unpack_loose(&packed).unwrap();
        assert_eq!(&image.system_bytes[..13], b"system-page!!");
        assert_eq!(image.system_bytes.len(), 16);
        assert_eq!(&image.graphics_bytes[..3], b"gfx");

        let big = vec![0xABu8; 0x1_0001];
        let packed = pack_uncompressed(0x03, &big, b"");
        let image = unpack_loose(&packed).unwrap();
        assert_eq!(image.system_bytes.len(), 0x2_0000);
        assert!(image.graphics_bytes.is_empty());
        assert_eq!(image.header.version, 0x1F03);
        assert_eq!(&image.system_bytes[..0x1_0001], big.as_slice());
    }

    #[test]
    fn zlib_round_trip() {
        let raw = pack_uncompressed(0x41, b"clip-dict", b"bones");
        let z = deflate_stored_zlib(&raw[HEADER_SIZE..]);
        let mut wrapped = raw[..HEADER_SIZE].to_vec();
        wrapped.extend_from_slice(&z);
        assert!(wrapped.len() != raw.len());
        let image = unpack_loose(&wrapped).unwrap();
        assert_eq!(image.system_bytes, raw[HEADER_SIZE..HEADER_SIZE + image.header.virtual_size as usize]);
        assert_eq!(image.graphics_bytes, unpack_loose(&raw).unwrap().graphics_bytes);
    }

    #[test]
    fn oodle_and_bad_magic_are_refused() {
        let err = unpack_loose(b"NOPE").unwrap_err();
        assert_eq!(err.kind, StudioErrorKind::InvalidFormat);

        let mut raw = pack_uncompressed(0x2F, b"system-page!!", b"gfx");
        raw.truncate(HEADER_SIZE);
        raw.extend_from_slice(&[0x8C, 0x0C, 0x00, 0x00, 0x4B, 0x72]);
        let err = unpack_loose(&raw).unwrap_err();
        assert_eq!(err.kind, StudioErrorKind::UnsupportedCompression);
        assert!(err.detail.to_ascii_lowercase().contains("oodle"));
    }
}
