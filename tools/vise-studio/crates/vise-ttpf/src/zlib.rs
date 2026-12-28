//! RFC 1950 / RFC 1951 inflater (stored, fixed, and dynamic blocks). No preset dictionary.

use vise_studio_api::{StudioError, StudioResult};

const MAX_OUT: usize = 64 << 20;

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    nbits: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, acc: 0, nbits: 0 }
    }

    fn pull(&mut self) -> StudioResult<()> {
        if self.pos >= self.data.len() {
            return Err(StudioError::invalid_format("zlib stream truncated"));
        }
        self.acc |= (self.data[self.pos] as u32) << self.nbits;
        self.pos += 1;
        self.nbits += 8;
        Ok(())
    }

    fn bits(&mut self, n: u32) -> StudioResult<u32> {
        while self.nbits < n {
            self.pull()?;
        }
        let v = self.acc & ((1u32 << n) - 1);
        self.acc >>= n;
        self.nbits -= n;
        Ok(v)
    }

    fn align(&mut self) {
        let drop = self.nbits % 8;
        if drop != 0 {
            self.acc >>= drop;
            self.nbits -= drop;
        }
    }
}

#[derive(Clone)]
struct Huff {
    /// counts[len] = number of symbols with that bit length (1..=15)
    counts: [u16; 16],
    /// symbols ordered by (length, symbol)
    symbols: Vec<u16>,
}

impl Huff {
    fn from_lengths(lengths: &[u8]) -> StudioResult<Self> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err(StudioError::invalid_format("deflate code length > 15"));
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut symbols = Vec::with_capacity(lengths.len());
        for len in 1..=15 {
            for (sym, &l) in lengths.iter().enumerate() {
                if l == len {
                    symbols.push(sym as u16);
                }
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> StudioResult<u16> {
        let mut code = 0u32;
        let mut first = 0u32;
        let mut index = 0usize;
        for len in 1..=15 {
            let bit = bits.bits(1)?;
            code = (code << 1) | bit;
            let count = self.counts[len] as u32;
            if code < first + count {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
        }
        Err(StudioError::invalid_format("invalid deflate huffman code"))
    }
}

fn fixed_lit() -> Huff {
    let mut lengths = [0u8; 288];
    for i in 0..=143 {
        lengths[i] = 8;
    }
    for i in 144..=255 {
        lengths[i] = 9;
    }
    for i in 256..=279 {
        lengths[i] = 7;
    }
    for i in 280..=287 {
        lengths[i] = 8;
    }
    Huff::from_lengths(&lengths).expect("fixed lit")
}

fn fixed_dist() -> Huff {
    Huff::from_lengths(&[5u8; 32]).expect("fixed dist")
}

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

const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn inflate_codes(bits: &mut Bits<'_>, lit: &Huff, dist: &Huff, out: &mut Vec<u8>, limit: usize) -> StudioResult<()> {
    loop {
        let sym = lit.decode(bits)? as usize;
        match sym {
            0..=255 => {
                if out.len() >= limit {
                    return Err(StudioError::invalid_format("zlib output exceeded its logical size"));
                }
                out.push(sym as u8);
            }
            256 => return Ok(()),
            257..=285 => {
                let li = sym - 257;
                let mut length = LEN_BASE[li] as usize + bits.bits(LEN_EXTRA[li] as u32)? as usize;
                let ds = dist.decode(bits)? as usize;
                if ds >= 30 {
                    return Err(StudioError::invalid_format("deflate distance code"));
                }
                let distance = DIST_BASE[ds] as usize + bits.bits(DIST_EXTRA[ds] as u32)? as usize;
                if distance == 0 || distance > out.len() {
                    return Err(StudioError::invalid_format("deflate distance out of range"));
                }
                if out.len() + length > limit {
                    return Err(StudioError::invalid_format("zlib output exceeded its logical size"));
                }
                while length > 0 {
                    out.push(out[out.len() - distance]);
                    length -= 1;
                }
            }
            _ => return Err(StudioError::invalid_format("deflate literal code")),
        }
    }
}

fn dynamic(bits: &mut Bits<'_>) -> StudioResult<(Huff, Huff)> {
    let nlit = bits.bits(5)? as usize + 257;
    let ndist = bits.bits(5)? as usize + 1;
    let nclen = bits.bits(4)? as usize + 4;
    if nlit > 286 || ndist > 32 {
        return Err(StudioError::invalid_format("deflate dynamic header"));
    }
    let mut cl_lens = [0u8; 19];
    for i in 0..nclen {
        cl_lens[CL_ORDER[i]] = bits.bits(3)? as u8;
    }
    let cl = Huff::from_lengths(&cl_lens)?;
    let mut lengths = vec![0u8; nlit + ndist];
    let mut i = 0;
    while i < lengths.len() {
        let sym = cl.decode(bits)?;
        match sym {
            0..=15 => {
                lengths[i] = sym as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err(StudioError::invalid_format("deflate repeat with no previous"));
                }
                let n = bits.bits(2)? as usize + 3;
                let prev = lengths[i - 1];
                if i + n > lengths.len() {
                    return Err(StudioError::invalid_format("deflate repeat past end"));
                }
                for _ in 0..n {
                    lengths[i] = prev;
                    i += 1;
                }
            }
            17 => {
                let n = bits.bits(3)? as usize + 3;
                if i + n > lengths.len() {
                    return Err(StudioError::invalid_format("deflate zero-run past end"));
                }
                i += n;
            }
            18 => {
                let n = bits.bits(7)? as usize + 11;
                if i + n > lengths.len() {
                    return Err(StudioError::invalid_format("deflate zero-run past end"));
                }
                i += n;
            }
            _ => return Err(StudioError::invalid_format("deflate code-length symbol")),
        }
    }
    let lit = Huff::from_lengths(&lengths[..nlit])?;
    let dist = Huff::from_lengths(&lengths[nlit..])?;
    Ok((lit, dist))
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &c in data {
        a += c as u32;
        if a >= 65521 {
            a -= 65521;
        }
        b += a;
        if b >= 65521 {
            b -= 65521;
        }
    }
    (b << 16) | a
}

/// Inflate a zlib wrapper into exactly `expected` bytes.
pub fn inflate_zlib(src: &[u8], expected: usize) -> StudioResult<Vec<u8>> {
    if expected > MAX_OUT {
        return Err(StudioError::invalid_format("zlib logical size is too large"));
    }
    if expected == 0 {
        return Ok(Vec::new());
    }
    if src.len() < 6 {
        return Err(StudioError::invalid_format("zlib stream truncated"));
    }
    let cmf = src[0];
    let flg = src[1];
    if cmf & 0x0F != 8 || (cmf as u16 * 256 + flg as u16) % 31 != 0 {
        return Err(StudioError::invalid_format("unsupported zlib header"));
    }
    if flg & 0x20 != 0 {
        return Err(StudioError::invalid_format("zlib preset dictionary is not supported"));
    }
    let mut bits = Bits::new(&src[2..]);
    let mut out = Vec::with_capacity(expected);
    let fixed_l = fixed_lit();
    let fixed_d = fixed_dist();
    loop {
        let bfinal = bits.bits(1)?;
        let btype = bits.bits(2)?;
        match btype {
            0 => {
                bits.align();
                let len = bits.bits(16)? as usize;
                let nlen = bits.bits(16)? as usize;
                if len != (!nlen & 0xFFFF) {
                    return Err(StudioError::invalid_format("stored block length check"));
                }
                if out.len() + len > expected {
                    return Err(StudioError::invalid_format("zlib output exceeded its logical size"));
                }
                // Bytes already pulled into `acc` must be consumed before the raw copy.
                let pending = (bits.nbits / 8) as usize;
                let start = bits.pos - pending;
                if start + len > bits.data.len() {
                    return Err(StudioError::invalid_format("stored block truncated"));
                }
                out.extend_from_slice(&bits.data[start..start + len]);
                bits.pos = start + len;
                bits.acc = 0;
                bits.nbits = 0;
            }
            1 => inflate_codes(&mut bits, &fixed_l, &fixed_d, &mut out, expected)?,
            2 => {
                let (lit, dist) = dynamic(&mut bits)?;
                inflate_codes(&mut bits, &lit, &dist, &mut out, expected)?;
            }
            _ => return Err(StudioError::invalid_format("reserved deflate block type")),
        }
        if bfinal == 1 {
            break;
        }
    }
    if out.len() != expected {
        return Err(StudioError::invalid_format(format!(
            "zlib produced {} bytes, logical size is {expected}",
            out.len()
        )));
    }
    // Adler32 follows the stream, byte aligned.
    bits.align();
    let pending = (bits.nbits / 8) as usize;
    let at = bits.pos - pending;
    let rest = &bits.data[at..];
    if rest.len() < 4 {
        return Err(StudioError::invalid_format("zlib missing adler32"));
    }
    let got = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
    if got != adler32(&out) {
        return Err(StudioError::invalid_format("zlib adler32 mismatch"));
    }
    Ok(out)
}

/// Build a zlib stored-block stream (synthetic pools and tests).
#[cfg(test)]
pub fn zlib_store(payload: &[u8]) -> StudioResult<Vec<u8>> {
    if payload.len() > 0xFFFF {
        return Err(StudioError::invalid_argument("stored zlib block is limited to 65535 bytes"));
    }
    let mut out = vec![0x78, 0x01, 0x01];
    let len = payload.len() as u16;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(payload);
    out.extend_from_slice(&adler32(payload).to_be_bytes());
    Ok(out)
}
