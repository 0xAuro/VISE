//! RFC 1950 zlib wrapper around the raw DEFLATE decoder.

use vise_studio_api::{StudioError, StudioResult};

use crate::deflate::inflate_raw_window;
use crate::MAX_INFLATE_BYTES;

const ADLER_BASE: u64 = 65521;

/// Adler-32 checksum used by zlib. The empty input checksums to 1.
pub fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u64;
    let mut b = 0u64;
    // Reduce often enough that `a` and `b` cannot approach 2^64.
    for chunk in data.chunks(4096) {
        for &byte in chunk {
            a += u64::from(byte);
            b += a;
        }
        a %= ADLER_BASE;
        b %= ADLER_BASE;
    }
    ((b as u32) << 16) | (a as u32)
}

fn invalid(detail: impl Into<String>) -> StudioError {
    StudioError::invalid_format(detail)
}

/// Inflate a zlib wrapper, capping output at [`MAX_INFLATE_BYTES`].
pub fn inflate_zlib(data: &[u8]) -> StudioResult<Vec<u8>> {
    inflate_zlib_bounded(data, MAX_INFLATE_BYTES)
}

/// Inflate a zlib wrapper, refusing output larger than `max_out`.
///
/// The effective cap is `min(max_out, MAX_INFLATE_BYTES)`.
pub fn inflate_zlib_bounded(data: &[u8], max_out: usize) -> StudioResult<Vec<u8>> {
    if data.len() < 6 {
        return Err(invalid("zlib stream shorter than header plus checksum"));
    }
    let cmf = data[0];
    let flg = data[1];
    let cm = cmf & 0x0f;
    let cinfo = cmf >> 4;
    if cm != 8 {
        return Err(StudioError::unsupported_compression(
            "zlib compression method is not deflate",
        ));
    }
    if cinfo > 7 {
        return Err(invalid("zlib CINFO window is larger than 32 KiB"));
    }
    if (u16::from(cmf) * 256 + u16::from(flg)) % 31 != 0 {
        return Err(invalid("zlib FCHECK failed"));
    }
    if flg & 0x20 != 0 {
        return Err(invalid("zlib preset dictionary is not supported"));
    }

    let (body, checksum_bytes) = data.split_at(data.len() - 4);
    let body = &body[2..];
    let expected = u32::from_be_bytes([
        checksum_bytes[0],
        checksum_bytes[1],
        checksum_bytes[2],
        checksum_bytes[3],
    ]);
    let window = 1usize << (usize::from(cinfo) + 8);
    let out = inflate_raw_window(body, max_out, Some(window))?;
    let actual = adler32(&out);
    if actual != expected {
        return Err(invalid(format!(
            "zlib Adler-32 mismatch (stream {expected:#010x}, data {actual:#010x})"
        )));
    }
    Ok(out)
}

/// Wrap `data` in a valid zlib stream of stored DEFLATE blocks.
///
/// Useful for fixtures. Blocks are split at 65,535 bytes, the stored-block maximum.
pub fn deflate_stored_zlib(data: &[u8]) -> Vec<u8> {
    // CMF/FLG = 0x78 0x01. CM=8, CINFO=7, FDICT=0, and FCHECK makes the header % 31 == 0.
    let mut out = Vec::with_capacity(data.len() + 16 + data.len() / 65535 * 5);
    out.push(0x78);
    out.push(0x01);
    if data.is_empty() {
        // Final stored block, LEN = 0, NLEN = 0xFFFF.
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xff, 0xff]);
    } else {
        let chunks = data.chunks(65535);
        let count = chunks.len();
        for (i, chunk) in chunks.enumerate() {
            let is_last = i + 1 == count;
            out.push(if is_last { 0x01 } else { 0x00 });
            let len = chunk.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_INFLATE_BYTES;

    fn decode_hex(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn adler32_known_vectors() {
        assert_eq!(adler32(b""), 1);
        assert_eq!(adler32(b"hello"), 0x062c_0215);
        assert_eq!(adler32(b"a"), 0x0062_0062);
    }

    #[test]
    fn stored_writer_round_trip_including_multiple_blocks() {
        let small = b"hello";
        assert_eq!(inflate_zlib(&deflate_stored_zlib(small)).unwrap(), small);

        let big = vec![0x5au8; 70_000];
        assert_eq!(inflate_zlib(&deflate_stored_zlib(&big)).unwrap(), big);

        assert_eq!(inflate_zlib(&deflate_stored_zlib(b"")).unwrap(), b"");
    }

    #[test]
    fn fixed_huffman_zlib_vector() {
        // zlib.compressobj(..., Z_FIXED) of b"hello hello hello".
        let bytes = decode_hex("7801cb48cdc9c957c84090003a2e067d");
        assert_eq!(inflate_zlib(&bytes).unwrap(), b"hello hello hello");
    }

    #[test]
    fn dynamic_huffman_precomputed_vectors() {
        // zlib.compress(..., 9) output. These are real compressor bytes, not our stored writer.
        let cases: &[(&str, &[u8])] = &[
            ("78da030000000001", b""),
            ("78da4b040000620062", b"a"),
            ("78dacb48cdc9c90700062c0215", b"hello"),
            (
                "78daf348cdc9c9d75128cf2fca495154f040e6010081fb0933",
                b"Hello, world! Hello, world!",
            ),
            (
                "78da4b4c4a4ec4860072e00931",
                b"abcabcabcabcabcabcabcabc",
            ),
        ];
        for (hex, expect) in cases {
            let bytes = decode_hex(hex);
            assert_eq!(inflate_zlib(&bytes).unwrap(), *expect, "{hex}");
        }
    }

    #[test]
    fn dynamic_huffman_binary_vector() {
        // zlib.compress(bytes(range(256)) * 4, 9)
        let hex = "78da6360646266616563e7e0e4e2e6e1e5e3171014121611151397909492969195935750545256515553d7d0d4d2d6d1d5d33730343236313533b7b0b4b2b6b1b5b37770747276717573f7f0f4f2f6f1f5f30f080c0a0e090d0b8f888c8a8e898d8b4f484c4a4e494d4bcfc8cccacec9cdcb2f282c2a2e292d2bafa8acaaaea9adab6f686c6a6e696d6befe8eceaeee9edeb9f3071d2e42953a74d9f3173d6ec3973e7cd5fb070d1e2254b972d5fb172d5ea356bd7addfb071d3e62d5bb76ddfb173d7ee3d7bf7ed3f70f0d0e123478f1d3f71f2d4e93367cf9dbf70f1d2e52b57af5dbf71f3d6ed3b77efdd7ff0f0d1e3274f9f3d7ff1f2d5eb376fdfbdfff0f1d3e72f5fbf7dfff1f3d7ef3f7ffffd6718f5ffa8ff47b0ff01e4c9fe10";
        let mut expect = Vec::with_capacity(1024);
        for _ in 0..4 {
            expect.extend(0u8..=255);
        }
        assert_eq!(inflate_zlib(&decode_hex(hex)).unwrap(), expect);
    }

    #[test]
    fn adler_mismatch_is_rejected() {
        let mut bytes = deflate_stored_zlib(b"hello");
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        let err = inflate_zlib(&bytes).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidFormat);
        assert!(err.detail.contains("Adler-32"));
    }

    #[test]
    fn truncated_stream_is_rejected() {
        let bytes = deflate_stored_zlib(b"hello hello hello");
        assert!(inflate_zlib(&bytes[..bytes.len() / 2]).is_err());
        assert!(inflate_zlib(&bytes[..4]).is_err());
        // Header and a cut-off stored LEN.
        assert!(inflate_zlib(&bytes[..6]).is_err());
    }

    #[test]
    fn max_out_bomb_is_rejected() {
        let bytes = decode_hex("78dacb48cdc9c90700062c0215");
        let err = inflate_zlib_bounded(&bytes, 4).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::OutOfBounds);

        let err = inflate_zlib_bounded(&bytes, MAX_INFLATE_BYTES + 50).unwrap();
        assert_eq!(err, b"hello");
    }

    #[test]
    fn header_checks() {
        let mut bytes = deflate_stored_zlib(b"hello");
        bytes[0] = 0x79; // CM != 8, and this also breaks FCHECK
        assert!(inflate_zlib(&bytes).is_err());

        let mut bytes = deflate_stored_zlib(b"hello");
        bytes[1] ^= 0x01; // break FCHECK only
        let err = inflate_zlib(&bytes).unwrap_err();
        assert!(err.detail.contains("FCHECK") || err.kind == vise_studio_api::StudioErrorKind::UnsupportedCompression);

        let mut bytes = deflate_stored_zlib(b"hello");
        // Set FDICT and repair FCHECK. CMF=0x78, FLG with FDICT (bit 5) set.
        // (0x78 << 8 | flg) % 31 == 0 and flg & 0x20 != 0.
        bytes[1] = 0x20 | 0x01; // 0x21; verify below if the test adjusts
        let header = u16::from(bytes[0]) * 256 + u16::from(bytes[1]);
        // 0x7821 % 31 may not be 0. Search a valid FDICT flag byte.
        let cmf = bytes[0];
        let flg = (0u16..256)
            .map(|v| v as u8)
            .find(|flg| flg & 0x20 != 0 && (u16::from(cmf) * 256 + u16::from(*flg)) % 31 == 0)
            .unwrap();
        bytes[1] = flg;
        let _ = header;
        let err = inflate_zlib(&bytes).unwrap_err();
        assert!(err.detail.contains("dictionary"));
    }
}
