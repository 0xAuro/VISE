//! 64-bit name hashes: FNV-1a (ASCII lower) and MurmurHash3 x64 128 low half.

const FNV64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64-bit over the ASCII-lowercased bytes of `input`.
pub fn hash64_ascii_lower(input: &str) -> u64 {
    let mut hash = FNV64_OFFSET;
    for byte in input.bytes() {
        let byte = if byte.is_ascii_uppercase() {
            byte + (b'a' - b'A')
        } else {
            byte
        };
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV64_PRIME);
    }
    hash
}

/// Low 64 bits of MurmurHash3_x64_128(`input` UTF-8 bytes, seed 0).
///
/// TTPF texture-pool keys use this half. Bytes are not case-folded.
pub fn murmur3_x64_128_low64(input: &str) -> u64 {
    murmur3_x64_128_low64_bytes(input.as_bytes())
}

fn rotl64(x: u64, r: u32) -> u64 {
    x.rotate_left(r)
}

fn fmix64(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    k ^= k >> 33;
    k
}

fn murmur3_x64_128_low64_bytes(data: &[u8]) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;

    let len = data.len();
    let mut h1: u64 = 0;
    let mut h2: u64 = 0;
    let mut chunks = data.chunks_exact(16);
    for block in chunks.by_ref() {
        let mut k1 = u64::from_le_bytes(block[0..8].try_into().unwrap());
        let mut k2 = u64::from_le_bytes(block[8..16].try_into().unwrap());

        k1 = k1.wrapping_mul(C1);
        k1 = rotl64(k1, 31);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
        h1 = rotl64(h1, 27);
        h1 = h1.wrapping_add(h2);
        h1 = h1.wrapping_mul(5).wrapping_add(0x52dc_e729);

        k2 = k2.wrapping_mul(C2);
        k2 = rotl64(k2, 33);
        k2 = k2.wrapping_mul(C1);
        h2 ^= k2;
        h2 = rotl64(h2, 31);
        h2 = h2.wrapping_add(h1);
        h2 = h2.wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }

    let tail = chunks.remainder();
    let mut k1: u64 = 0;
    let mut k2: u64 = 0;
    if tail.len() >= 9 {
        // Fall-through from the C switch: bytes 8..15 mix into k2, then k1.
        let mut i = tail.len();
        while i > 8 {
            i -= 1;
            k2 ^= u64::from(tail[i]) << ((i - 8) * 8);
        }
        k2 = k2.wrapping_mul(C2);
        k2 = rotl64(k2, 33);
        k2 = k2.wrapping_mul(C1);
        h2 ^= k2;
    }
    if !tail.is_empty() {
        let n = tail.len().min(8);
        for i in (0..n).rev() {
            k1 ^= u64::from(tail[i]) << (i * 8);
        }
        k1 = k1.wrapping_mul(C1);
        k1 = rotl64(k1, 31);
        k1 = k1.wrapping_mul(C2);
        h1 ^= k1;
    }

    let len64 = len as u64;
    h1 ^= len64;
    h2 ^= len64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix64(h1);
    h2 = fmix64(h2);
    h1 = h1.wrapping_add(h2);
    h1
}
