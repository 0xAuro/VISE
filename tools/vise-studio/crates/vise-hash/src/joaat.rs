//! Jenkins one-at-a-time, ASCII-lowercased, matching RAGE / GTA `GetHashKey`.

/// Mix already-prepared bytes. Does not change case.
pub fn joaat32_bytes(input: &[u8]) -> u32 {
    let mut hash: u32 = 0;
    for &byte in input {
        hash = hash.wrapping_add(u32::from(byte));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

/// JOAAT of `input` after ASCII lowercase. Non-ASCII bytes are hashed unchanged.
pub fn joaat32(input: &str) -> u32 {
    let mut hash: u32 = 0;
    for byte in input.bytes() {
        let byte = if byte.is_ascii_uppercase() {
            byte + (b'a' - b'A')
        } else {
            byte
        };
        hash = hash.wrapping_add(u32::from(byte));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash = hash.wrapping_add(hash << 15);
    hash
}

/// `0x` plus eight uppercase hex digits.
pub fn format_hash32(hash: u32) -> String {
    format!("0x{hash:08X}")
}
