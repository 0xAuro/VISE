//! Plaintext 64-byte RPF9 prefix. The TOC cipher is not implemented.

use vise_studio_api::{AssetEntry, Rpf9HeaderInfo, StudioError, StudioResult};

/// On-disk magic `9FPR` (`39 46 50 52`), little-endian fourcc `RPF9`.
pub const MAGIC: &[u8; 4] = b"9FPR";
/// Bytes of the plaintext prefix that sit in front of the TOC.
pub const PREFIX_LEN: usize = 0x40;
const ENTRY_COUNT_AT: usize = 0x24;
const CRYPT_AT: usize = 0x2E;

/// Opens an RPF9 table of contents.
///
/// Implementors may supply a key from outside this crate. `vise-rpf9` does not
/// ship keys or a cipher.
pub trait TocKeySource: Send + Sync {
    fn open_toc(&self, header: &Rpf9HeaderInfo, toc: &[u8]) -> StudioResult<Vec<AssetEntry>>;
}

/// Key source that never decrypts. A sealed TOC is refused.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoKey;

impl TocKeySource for NoKey {
    fn open_toc(&self, header: &Rpf9HeaderInfo, _toc: &[u8]) -> StudioResult<Vec<AssetEntry>> {
        if header.encryption.starts_with("sealed") {
            return Err(StudioError::invalid_format(
                "RPF9 TOC is sealed; vise-rpf9 does not ship keys or ciphers",
            ));
        }
        Ok(Vec::new())
    }
}

/// Parse the 64-byte plaintext prefix and decide whether the TOC looks sealed.
///
/// Layout (little-endian):
/// - `0x00` magic `9FPR`
/// - `0x04` `payload_start` (first payload byte; TOC is `0x40..payload_start`)
/// - `0x08` split field, reported as `names_length`
/// - `0x24` candidate `entry_count`
/// - `0x2E` crypt byte
///
/// `toc_sealed` is set when any byte in the TOC is outside tab, LF, CR, and
/// printable ASCII. `encryption` is `sealed/{crypt}`, `open/{crypt}`, or `none`.
pub fn parse_header(bytes: &[u8]) -> StudioResult<Rpf9HeaderInfo> {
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

    let payload_start = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let split = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let entry_count = u32::from_le_bytes(bytes[ENTRY_COUNT_AT..ENTRY_COUNT_AT + 4].try_into().unwrap());
    let crypt = bytes[CRYPT_AT];

    if payload_start < PREFIX_LEN {
        return Err(StudioError::invalid_format(format!(
            "RPF9 payload_start {payload_start:#x} overlaps the 64-byte prefix"
        )));
    }
    if payload_start > bytes.len() {
        return Err(StudioError::out_of_bounds(format!(
            "RPF9 payload_start {payload_start:#x} is past the buffer ({})",
            bytes.len()
        ))
        .with_offset(payload_start as u64));
    }

    let toc = &bytes[PREFIX_LEN..payload_start];
    let sealed = toc.iter().any(|b| !is_toc_plaintext(*b));
    let encryption = if sealed {
        format!("sealed/{crypt:#04x}")
    } else if crypt == 0 {
        "none".to_string()
    } else {
        format!("open/{crypt:#04x}")
    };

    Ok(Rpf9HeaderInfo {
        path: String::new(),
        entry_count,
        names_length: split,
        encryption,
        platform: "rpf9".to_string(),
    })
}

pub(crate) fn payload_start_of(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < PREFIX_LEN || &bytes[0..4] != MAGIC {
        return None;
    }
    let start = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    if start < PREFIX_LEN || start > bytes.len() {
        None
    } else {
        Some(start)
    }
}

fn is_toc_plaintext(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | b'\r' | 0x20..=0x7e)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix(payload_start: u32, split: u32, entries: u32, crypt: u8, toc: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; payload_start as usize];
        buf[0..4].copy_from_slice(b"9FPR");
        buf[4..8].copy_from_slice(&payload_start.to_le_bytes());
        buf[8..12].copy_from_slice(&split.to_le_bytes());
        buf[0x24..0x28].copy_from_slice(&entries.to_le_bytes());
        buf[0x2E] = crypt;
        let toc_end = PREFIX_LEN + toc.len();
        assert!(toc_end <= buf.len());
        buf[PREFIX_LEN..toc_end].copy_from_slice(toc);
        buf
    }

    #[test]
    fn sealed_toc_is_flagged_and_not_opened() {
        let bytes = prefix(0x80, 0x20, 3, 0x09, &[0xFF; 0x40]);
        let header = parse_header(&bytes).unwrap();
        assert_eq!(header.entry_count, 3);
        assert_eq!(header.names_length, 0x20);
        assert_eq!(header.encryption, "sealed/0x09");
        assert_eq!(header.platform, "rpf9");
        let err = NoKey.open_toc(&header, &bytes[PREFIX_LEN..0x80]).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidFormat);
        assert!(err.detail.contains("does not ship keys"));
    }

    #[test]
    fn printable_toc_stays_open() {
        let toc = b"common/data/test.xml\n";
        let bytes = prefix(0x40 + toc.len() as u32, 0x10, 1, 0, toc);
        let header = parse_header(&bytes).unwrap();
        assert_eq!(header.encryption, "none");
        assert!(NoKey.open_toc(&header, b"common/data/test.xml\n").unwrap().is_empty());
    }

    #[test]
    fn bad_magic_and_short_prefix_fail() {
        assert!(parse_header(b"RPF9").is_err());
        let mut bad = vec![0u8; 64];
        bad[0..4].copy_from_slice(b"RPF9");
        bad[4..8].copy_from_slice(&64u32.to_le_bytes());
        assert!(parse_header(&bad).is_err());
    }
}
