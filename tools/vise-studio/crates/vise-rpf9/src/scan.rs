//! Bounded nested-archive scan and a small header preview.
//!
//! The scan never reads past `max_scan_bytes` and only looks on 4 KiB boundaries,
//! so a multi-gigabyte archive does not have to be walked byte by byte.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use vise_studio_api::{StudioError, StudioResult};

use crate::header::{is_listable_nested, parse_rpf9_header, NestedRpf9, Rpf9Report, TOC_OFFSET};

const PAGE: u64 = 4096;
const CHUNK: u64 = 1024 * 1024;
/// Hard cap on a single preview read.
const PREVIEW_MAX: usize = 64 * 1024;

/// Scan `path` for embedded plaintext `9FPR` headers.
///
/// `max_scan_bytes` bounds the read (32 MiB is enough for the nested archives
/// at the front of a large animation pack). The archive at offset 0 is the
/// file itself and is not listed. Hits are not decrypted children.
pub fn scan_nested_rpf9(path: &Path, max_scan_bytes: u64) -> StudioResult<Vec<NestedRpf9>> {
    let mut file = File::open(path).map_err(|e| {
        StudioError::io(format!("opening {}: {e}", path.display()))
    })?;
    let file_len = file.metadata().map_err(|e| StudioError::io(e.to_string()))?.len();
    let window = max_scan_bytes.min(file_len);
    let mut hits = Vec::new();
    let mut off = 0u64;
    while off < window {
        let n = ((window - off).min(CHUNK)) as usize;
        let buf = read_exact_at(&mut file, off, n)?;
        let mut i = 0usize;
        while i + 64 <= buf.len() {
            let abs = off + i as u64;
            if abs != 0 && abs % PAGE == 0 && buf[i..].starts_with(b"9FPR") {
                if let Some(header) = is_listable_nested(&buf[i..i + 64]) {
                    hits.push(NestedRpf9 {
                        offset: abs,
                        entry_count: header.entry_count,
                        toc_size: header.toc_size,
                        platform: header.platform,
                        crypt_flag: header.crypt_flag,
                        is_encrypted: header.is_encrypted,
                    });
                }
            }
            i += PAGE as usize;
        }
        off += n as u64;
    }
    Ok(hits)
}

/// Header report for a file. Reads 64 bytes plus length. Does not scan the payload.
pub fn report_file(path: &Path) -> StudioResult<Rpf9Report> {
    let mut file = File::open(path).map_err(|e| {
        StudioError::io(format!("opening {}: {e}", path.display()))
    })?;
    let file_len = file.metadata().map_err(|e| StudioError::io(e.to_string()))?.len();
    let buf = read_exact_at(&mut file, 0, 64)?;
    Ok(parse_rpf9_header(&buf, file_len, TOC_OFFSET)?.to_report(Vec::new()))
}

/// Read `len` bytes at `offset` for the inspector hex view.
pub fn read_hex_preview(path: &Path, offset: u64, len: usize) -> StudioResult<Vec<u8>> {
    if len > PREVIEW_MAX {
        return Err(StudioError::invalid_argument(format!(
            "hex preview of {len} bytes exceeds {PREVIEW_MAX}"
        )));
    }
    let mut file = File::open(path).map_err(|e| {
        StudioError::io(format!("opening {}: {e}", path.display()))
    })?;
    let file_len = file.metadata().map_err(|e| StudioError::io(e.to_string()))?.len();
    let end = offset.saturating_add(len as u64);
    if end > file_len {
        return Err(StudioError::out_of_bounds(format!(
            "preview {offset:#x}+{len:#x} is past {} ({file_len:#x})",
            path.display()
        ))
        .with_offset(offset));
    }
    read_exact_at(&mut file, offset, len)
}

fn read_exact_at(file: &mut File, offset: u64, len: usize) -> StudioResult<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| StudioError::io(e.to_string()).with_offset(offset))?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)
        .map_err(|e| StudioError::io(e.to_string()).with_offset(offset))?;
    Ok(buf)
}

#[cfg(test)]
mod real_files {
    use super::*;
    use crate::header::MAGIC;

    const ANIM: &str = r"F:\gta6\GTA6.Xbox.v1.0.2.1-CYBERLEEK\anim.rpf";
    const COMMON: &str = r"F:\gta6\GTA6.Xbox.v1.0.2.1-CYBERLEEK\common.rpf";
    const APPDATA: &str = r"F:\gta6\GTA6.Xbox.v1.0.2.1-CYBERLEEK\appdata0.rpf";
    const SCAN: u64 = 32 * 1024 * 1024;

    fn existing(path: &str) -> Option<&Path> {
        let p = Path::new(path);
        p.is_file().then_some(p)
    }

    #[test]
    fn anim_common_appdata_headers_and_nested() {
        let Some(anim) = existing(ANIM) else {
            eprintln!("skip anim.rpf (not on this machine)");
            return;
        };
        let report = report_file(anim).unwrap();
        assert_eq!(report.magic, "9FPR");
        assert_eq!(report.entry_count, 265);
        assert_eq!(report.toc_size, 0x4660);
        assert_eq!(report.crypt_flag, 0x09);
        assert!(report.is_encrypted);
        assert_eq!(report.platform, "Xbox Series (z)");
        assert_eq!(report.file_size, 4_407_626_384);
        let preview = read_hex_preview(anim, 0, 16).unwrap();
        assert_eq!(&preview[..4], MAGIC);
        let nested = scan_nested_rpf9(anim, SCAN).unwrap();
        assert_eq!(nested.len(), 7, "{nested:?}");
        let offsets: Vec<u64> = nested.iter().map(|n| n.offset).collect();
        assert_eq!(
            offsets,
            vec![0x5000, 0x7000, 0x94C000, 0x95A000, 0xA2C000, 0xA30000, 0xA34000]
        );
        let counts: Vec<u32> = nested.iter().map(|n| n.entry_count).collect();
        assert_eq!(counts, vec![1, 722, 3, 42, 1, 1, 16384]);
        assert!(nested.iter().all(|n| n.crypt_flag == 0x09 && n.is_encrypted));
        assert!(nested.iter().all(|n| n.platform == "Xbox Series (z)"));

        let Some(common) = existing(COMMON) else {
            eprintln!("skip common.rpf");
            return;
        };
        let common_r = report_file(common).unwrap();
        assert_eq!(common_r.magic, "9FPR");
        assert_eq!(common_r.entry_count, 418);
        assert_eq!(common_r.crypt_flag, 0x09);
        assert!(common_r.is_encrypted);
        assert_eq!(common_r.platform, "Xbox Series (z)");
        assert!(scan_nested_rpf9(common, SCAN).unwrap().is_empty());

        let Some(app) = existing(APPDATA) else {
            eprintln!("skip appdata0.rpf");
            return;
        };
        let app_r = report_file(app).unwrap();
        assert_eq!(app_r.magic, "9FPR");
        assert_eq!(app_r.entry_count, 2);
        assert_eq!(app_r.crypt_flag, 0x09);
        assert!(app_r.is_encrypted);
        assert_eq!(app_r.toc_size, 0x360);
        let head = read_hex_preview(app, 0, 4).unwrap();
        assert_eq!(head, b"9FPR");
    }
}
