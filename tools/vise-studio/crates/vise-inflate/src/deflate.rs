//! RFC 1951 raw DEFLATE decoder.
//!
//! Stored, fixed-Huffman, and dynamic-Huffman blocks. Bit order is LSB-first
//! inside each byte. Canonical codes are matched MSB-first, which is the first
//! bit on the wire.

use vise_studio_api::{StudioError, StudioResult};

use crate::MAX_INFLATE_BYTES;

/// Length bases for literal/length symbols 257..=285.
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];

const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];

const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Order of the code-length code lengths in a dynamic block.
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

struct BitReader<'a> {
    data: &'a [u8],
    index: usize,
    acc: u32,
    bits: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            index: 0,
            acc: 0,
            bits: 0,
        }
    }

    fn get(&mut self, n: u8) -> StudioResult<u32> {
        debug_assert!(n <= 16);
        if n == 0 {
            return Ok(0);
        }
        while self.bits < n {
            if self.index >= self.data.len() {
                return Err(truncated());
            }
            self.acc |= (self.data[self.index] as u32) << self.bits;
            self.index += 1;
            self.bits += 8;
        }
        let value = self.acc & ((1u32 << n) - 1);
        self.acc >>= n;
        self.bits -= n;
        Ok(value)
    }

    /// Drop bits up to the next byte boundary. Remainder is always < 8.
    fn align_byte(&mut self) {
        let drop = self.bits % 8;
        if drop != 0 {
            self.acc >>= drop;
            self.bits -= drop;
        }
    }

    fn read_bytes(&mut self, len: usize) -> StudioResult<&'a [u8]> {
        self.align_byte();
        debug_assert_eq!(self.bits, 0);
        let end = self
            .index
            .checked_add(len)
            .filter(|end| *end <= self.data.len())
            .ok_or_else(truncated)?;
        let slice = &self.data[self.index..end];
        self.index = end;
        self.acc = 0;
        Ok(slice)
    }
}

struct Huff {
    /// Number of symbols for each code length, index 0 unused for decoding.
    counts: [u16; 16],
    /// Symbols grouped by increasing code length, canonical order inside a length.
    symbols: Vec<u16>,
    max_bits: usize,
}

impl Huff {
    fn build(lengths: &[u8]) -> StudioResult<Self> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err(invalid("Huffman code length exceeds 15"));
            }
            counts[len as usize] = counts[len as usize]
                .checked_add(1)
                .ok_or_else(|| invalid("Huffman code length histogram overflow"))?;
        }

        // Kraft inequality. `left > 0` is an incomplete tree, which is legal as long
        // as the missing codes are never decoded. `left < 0` is oversubscribed.
        let mut left = 1i32;
        for len in 1..16 {
            left = left
                .checked_shl(1)
                .ok_or_else(|| invalid("Huffman tree overflow"))?;
            left -= i32::from(counts[len]);
            if left < 0 {
                return Err(invalid("oversubscribed Huffman tree"));
            }
        }

        let used = lengths.len() - counts[0] as usize;
        let mut symbols = vec![0u16; used];
        let mut offsets = [0usize; 16];
        for len in 1..15 {
            offsets[len + 1] = offsets[len] + counts[len] as usize;
        }
        for (symbol, &len) in lengths.iter().enumerate() {
            if len != 0 {
                let slot = offsets[len as usize];
                symbols[slot] = symbol as u16;
                offsets[len as usize] = slot + 1;
            }
        }

        let max_bits = (1..16).rev().find(|&len| counts[len] != 0).unwrap_or(0);
        Ok(Self {
            counts,
            symbols,
            max_bits,
        })
    }

    fn decode(&self, bits: &mut BitReader<'_>) -> StudioResult<u16> {
        if self.max_bits == 0 {
            return Err(invalid("empty Huffman tree"));
        }
        let mut code = 0u32;
        let mut first = 0u32;
        let mut index = 0usize;
        for len in 1..=self.max_bits {
            let bit = bits.get(1)?;
            code |= bit;
            let count = u32::from(self.counts[len]);
            if code < first + count {
                let slot = index + (code - first) as usize;
                return self
                    .symbols
                    .get(slot)
                    .copied()
                    .ok_or_else(|| invalid("Huffman symbol index out of range"));
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(invalid("invalid Huffman code"))
    }
}

fn invalid(detail: &str) -> StudioError {
    StudioError::invalid_format(detail)
}

fn truncated() -> StudioError {
    invalid("truncated deflate stream")
}

fn bomb() -> StudioError {
    StudioError::out_of_bounds(format!(
        "inflate output exceeds cap ({MAX_INFLATE_BYTES} bytes max)"
    ))
}

fn ensure_room(out_len: usize, add: usize, max_out: usize) -> StudioResult<()> {
    if add > max_out || out_len > max_out - add {
        Err(bomb())
    } else {
        Ok(())
    }
}

fn fixed_lit_lengths() -> Vec<u8> {
    let mut lengths = vec![0u8; 288];
    for len in &mut lengths[0..144] {
        *len = 8;
    }
    for len in &mut lengths[144..256] {
        *len = 9;
    }
    for len in &mut lengths[256..280] {
        *len = 7;
    }
    for len in &mut lengths[280..288] {
        *len = 8;
    }
    lengths
}

/// Inflate one raw DEFLATE bitstream.
///
/// `max_out` is clamped to [`MAX_INFLATE_BYTES`]. Crossing it is [`StudioErrorKind::OutOfBounds`](vise_studio_api::StudioErrorKind::OutOfBounds).
/// `window` limits match distances (zlib CINFO). `None` allows any distance that
/// already exists in the output.
pub(crate) fn inflate_raw_window(
    data: &[u8],
    max_out: usize,
    window: Option<usize>,
) -> StudioResult<Vec<u8>> {
    let max_out = max_out.min(MAX_INFLATE_BYTES);
    let mut bits = BitReader::new(data);
    let mut out: Vec<u8> = Vec::new();
    let fixed_lit = Huff::build(&fixed_lit_lengths())?;
    let fixed_dist = Huff::build(&[5u8; 32])?;

    loop {
        let bfinal = bits.get(1)?;
        let btype = bits.get(2)?;
        match btype {
            0 => inflate_stored(&mut bits, &mut out, max_out)?,
            1 => inflate_codes(&mut bits, &fixed_lit, &fixed_dist, &mut out, max_out, window)?,
            2 => {
                let (lit, dist) = read_dynamic(&mut bits)?;
                inflate_codes(&mut bits, &lit, &dist, &mut out, max_out, window)?;
            }
            _ => return Err(invalid("reserved deflate block type")),
        }
        if bfinal == 1 {
            break;
        }
    }
    Ok(out)
}

/// Inflate a raw RFC 1951 stream, refusing output larger than `max_out`.
pub fn inflate_raw(data: &[u8], max_out: usize) -> StudioResult<Vec<u8>> {
    inflate_raw_window(data, max_out, None)
}

fn inflate_stored(bits: &mut BitReader<'_>, out: &mut Vec<u8>, max_out: usize) -> StudioResult<()> {
    let len_bytes = bits.read_bytes(4)?;
    let len = u16::from_le_bytes([len_bytes[0], len_bytes[1]]);
    let nlen = u16::from_le_bytes([len_bytes[2], len_bytes[3]]);
    if nlen != !len {
        return Err(invalid("stored block LEN/NLEN mismatch"));
    }
    let payload = bits.read_bytes(len as usize)?;
    ensure_room(out.len(), payload.len(), max_out)?;
    out.extend_from_slice(payload);
    Ok(())
}

fn read_dynamic(bits: &mut BitReader<'_>) -> StudioResult<(Huff, Huff)> {
    let hlit = bits.get(5)? as usize + 257;
    let hdist = bits.get(5)? as usize + 1;
    let hclen = bits.get(4)? as usize + 4;
    if hlit > 288 || hdist > 32 {
        return Err(invalid("dynamic Huffman header out of range"));
    }

    let mut cl_lengths = [0u8; 19];
    for slot in CL_ORDER.iter().take(hclen) {
        let len = bits.get(3)? as u8;
        cl_lengths[*slot] = len;
    }
    let cl_tree = Huff::build(&cl_lengths)?;

    let total = hlit + hdist;
    let mut lengths = vec![0u8; total];
    let mut index = 0usize;
    let mut previous: Option<u8> = None;
    while index < total {
        let symbol = cl_tree.decode(bits)?;
        match symbol {
            0..=15 => {
                let len = symbol as u8;
                lengths[index] = len;
                previous = Some(len);
                index += 1;
            }
            16 => {
                let prev = previous.ok_or_else(|| invalid("repeat code with no previous length"))?;
                let run = 3 + bits.get(2)? as usize;
                fill_run(&mut lengths, &mut index, prev, run)?;
                previous = Some(prev);
            }
            17 => {
                let run = 3 + bits.get(3)? as usize;
                fill_run(&mut lengths, &mut index, 0, run)?;
                previous = Some(0);
            }
            18 => {
                let run = 11 + bits.get(7)? as usize;
                fill_run(&mut lengths, &mut index, 0, run)?;
                previous = Some(0);
            }
            _ => return Err(invalid("invalid code-length symbol")),
        }
    }

    if lengths[256] == 0 {
        return Err(invalid("dynamic literal tree has no end-of-block"));
    }
    let lit = Huff::build(&lengths[..hlit])?;
    let dist = Huff::build(&lengths[hlit..])?;
    Ok((lit, dist))
}

fn fill_run(lengths: &mut [u8], index: &mut usize, value: u8, run: usize) -> StudioResult<()> {
    let end = index
        .checked_add(run)
        .filter(|end| *end <= lengths.len())
        .ok_or_else(|| invalid("code-length repeat exceeds alphabet"))?;
    for slot in &mut lengths[*index..end] {
        *slot = value;
    }
    *index = end;
    Ok(())
}

fn inflate_codes(
    bits: &mut BitReader<'_>,
    lit: &Huff,
    dist: &Huff,
    out: &mut Vec<u8>,
    max_out: usize,
    window: Option<usize>,
) -> StudioResult<()> {
    loop {
        let symbol = lit.decode(bits)?;
        match symbol {
            0..=255 => {
                ensure_room(out.len(), 1, max_out)?;
                out.push(symbol as u8);
            }
            256 => return Ok(()),
            257..=285 => {
                let idx = (symbol - 257) as usize;
                let length = LEN_BASE[idx] as usize + bits.get(LEN_EXTRA[idx])? as usize;
                let dist_symbol = dist.decode(bits)? as usize;
                if dist_symbol >= 30 {
                    return Err(invalid("invalid distance symbol"));
                }
                let distance =
                    DIST_BASE[dist_symbol] as usize + bits.get(DIST_EXTRA[dist_symbol])? as usize;
                if distance == 0 || distance > out.len() {
                    return Err(invalid("distance points before the output"));
                }
                if let Some(window) = window {
                    if distance > window {
                        return Err(invalid("distance exceeds zlib window"));
                    }
                }
                ensure_room(out.len(), length, max_out)?;
                for _ in 0..length {
                    let byte = out[out.len() - distance];
                    out.push(byte);
                }
            }
            _ => return Err(invalid("invalid literal/length symbol")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_block_round_trip_raw() {
        // BFINAL|BTYPE stored, LEN=5, NLEN, "hello"
        let raw = [0x01, 0x05, 0x00, 0xfa, 0xff, b'h', b'e', b'l', b'l', b'o'];
        let out = inflate_raw(&raw, 64).unwrap();
        assert_eq!(out, b"hello");
    }

    #[test]
    fn stored_nlen_mismatch() {
        let raw = [0x01, 0x05, 0x00, 0x00, 0x00, b'h', b'e', b'l', b'l', b'o'];
        let err = inflate_raw(&raw, 64).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::InvalidFormat);
    }

    #[test]
    fn truncated_stored_block() {
        let raw = [0x01, 0x05, 0x00, 0xfa, 0xff, b'h'];
        assert!(inflate_raw(&raw, 64).is_err());
    }

    #[test]
    fn max_out_rejects_stored_expansion() {
        let raw = [0x01, 0x05, 0x00, 0xfa, 0xff, b'h', b'e', b'l', b'l', b'o'];
        let err = inflate_raw(&raw, 4).unwrap_err();
        assert_eq!(err.kind, vise_studio_api::StudioErrorKind::OutOfBounds);
    }

    #[test]
    fn fixed_huffman_hello_phrase() {
        // zlib header stripped from a Z_FIXED stream of b"hello hello hello".
        // Adler-32 trailer is not part of the raw stream.
        let raw = [0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x90, 0x00];
        let out = inflate_raw(&raw, 64).unwrap();
        assert_eq!(out, b"hello hello hello");
    }
}
