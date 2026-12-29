//! PSIN instance data to XML and back: the LSCH kind, the older big-endian kind (PMAP and PSCH, read as
//! the game makes it into the LSCH kind: `Doc::older`), and PSO resources, which are that kind as the
//! game holds it in memory (resource.rs).
//!
//! The PSIN section starts with a table of blocks, 16 bytes each { u32 type hash, u32 size, 0xAA x 8 },
//! then the blocks, each aligned to 16. A reference is a u64: block number (from 1) in the low 20
//! bits, byte offset in the block in the next 36; null when its low 56 bits are 0 (0x145161330). The
//! root struct is where the reference at +0x18 of the LRSC section points, of its block's type
//! (0x1409DFCCA). The LSCH schema gives each struct's members { name, offset, u8 type, u8 sub, u16
//! ref, u32 extra }; a container's element is the member named 0x100 at index `ref`. Types (sizes
//! from 57,105 structs, values checked against the data):
//!
//! | type | value |
//! |---|---|
//! | 1 | bool |
//! | 16, 17, 18, 19, 20, 21, 22, 23 | s8, u8, s16, u16, s32, u32, s64, u64 |
//! | 32, 33 | f16, f32 |
//! | 48, 49, 50, 51, 52, 53, 54 | 2, 3, 3, 4, 4 floats (8, 16, 12, 16, 16 bytes), 3x4 and 4x4 floats |
//! | 66 | text: a u64 reference to characters that a zero byte ends (`Doc::pointed`) |
//! | 68 | text, 16 bytes: up to 14 bytes in place, longer in the block of characters (`Doc::string`) |
//! | 74, 75 | 32-bit name hash (joaat) |
//! | 77 | 32-bit hash of a name in a namespace, the low 6 bits of sub (29: a text label in the item catalogs) |
//! | 96, 97, 98 | enum of 1, 2, 4 bytes; extra = the enum's hash (LENM) |
//! | 5 | struct inside this one; extra = its hash |
//! | 7 | reference to a struct (the block's type) |
//! | 80 | fixed array: extra elements |
//! | 82 | array { u64 ref, u16 count, u16 capacity } |
//! | 92 | array { u32 count, u32 capacity, u64 ref } |
//! | 113 | map { u8 1, 7 bytes, u64 ref, u16 count, u16 capacity }: count structs of the type of the block ref points into |
//! | 117 | hash map { u32 groups, u32 count, u64 ref } (`Doc::hash_map`); each pair an `<Item key="...">` with its `<value>`, an empty one `n="0"` |
//!
//! Other types (8, 12, 79, 83, 99, 101, ...) are shown as hex. The XML holds
//! one element per value, in order; converting back walks the same order and writes only the values
//! whose text changed, in place, so an unedited file gives the same bytes. References can not change;
//! items may be added to an array or a map, anywhere in it (`grown`). XML whose root element has no `block` attribute was written before the
//! root and the maps were read (earlier builds): it starts at the first block and shows maps as hex,
//! and is applied that way. A `block` that is not the root's block is refused.

pub mod build;
pub(crate) mod resource;

use crate::psin::Dict;
use anyhow::{bail, ensure, Context, Result};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;
use vicerpf_core::hash::joaat;

#[derive(Clone, Copy)]
struct Member {
    name: u32,
    off: u32,
    ty: u8,
    refi: u16,
    extra: u32,
}

struct Doc<'a> {
    d: &'a [u8],
    structs: HashMap<u32, (u32, Vec<Member>)>,
    enums: HashMap<u32, Vec<(i64, u32)>>,
    blocks: Vec<(u32, usize, usize)>,
    /// (type, where it is, block number) of the root struct
    root: Option<(u32, usize, usize)>,
    /// the older form: numbers are big-endian
    be: bool,
}

fn rd<const N: usize>(d: &[u8], o: usize) -> Result<[u8; N]> {
    Ok(d.get(o..o + N).context("PSIN: read past the end")?.try_into().unwrap())
}

/// A schema member of 16 bytes (`LSCH`, and a resource's schemas).
fn member(b: &[u8], q: usize) -> Result<Member> {
    Ok(Member {
        name: u32::from_le_bytes(rd(b, q)?),
        off: u32::from_le_bytes(rd(b, q + 4)?),
        ty: *b.get(q + 8).context("PSIN: read past the end")?,
        refi: u16::from_le_bytes(rd(b, q + 10)?),
        extra: u32::from_le_bytes(rd(b, q + 12)?),
    })
}

/// The member type the game gives a member of the older form's PSCH (its type and the low 6 bits of
/// its subtype): 0x1402948A0, through the jump tables at 0x146763808 and 0x1467638AC and the byte
/// tables at 0x1465A1E80 (strings) and 0x1465A1E90 (arrays). 0 is no type (types 8, 9 and 10 among them).
fn older_type(t: u8, sub: u8) -> u8 {
    let pick = |table: &[u8]| table.get(sub as usize).copied().unwrap_or(0);
    match t {
        0 => 1,
        1..=6 => t + 15,
        7 => 33,
        11 => pick(b"@BBDEGIJJJKMMNOO"),
        12 => pick(&[5, 7, 7, 7, 7, 12, 10]),
        13 => pick(b"RSPXPVZZZ\0\\T^"),
        14 => pick(&[105, 98, 97, 96]),
        15 => pick(&[101, 100, 99, 103, 104]),
        16 => pick(&[0, 113, 115, 117]),
        17 | 23 => 54,
        18 | 24 => 56,
        19 => 49,
        20 => 51,
        21 | 36 => 52,
        22 => 53,
        25 => 34,
        26 => 2,
        27 => 3,
        28 | 31 => 22,
        29 | 32 => 23,
        30 => 32,
        33 => 35,
        34 => 8,
        35 => 48,
        37 => 57,
        38 => pick(&[118, 119]),
        39 => 13,
        40 => 50,
        200..=206 => [68, 73, 92, 82, 115, 117, 113][t as usize - 200],
        _ => 0,
    }
}

/// The width of the numbers the game swaps in a value of this type when it reads the older form
/// (0x145B4C5B0: 0x14407C9C0 swaps a u16, 0x14407C9D0 a u32, 0x14407C9E0 a u64, 0x14407CA30,
/// 0x14407CA50 and 0x14407CA80 16, 48 and 64 bytes as u32s, 0x14407C9F0 two u32 for type 48 and
/// 0x14407CA10 three for type 50).
fn width(ty: u8) -> Option<usize> {
    Some(match ty {
        1 | 16 | 17 | 96 => 1,
        18 | 19 | 32 | 97 => 2,
        20 | 21 | 33 | 74 | 75 | 98 | 48..=54 => 4,
        22 | 23 => 8,
        _ => return None,
    })
}

/// A value: where it is, its type, its byte length, and its enum (for enums).
struct Leaf {
    at: usize,
    ty: u8,
    len: usize,
    extra: u32,
}

struct Out<'a> {
    xml: Option<(String, &'a Dict<'a>)>,
    leaves: Vec<Leaf>,
    /// values and containers walked, plus the values' bytes: arrays and references that repeat one
    /// another (or elements of no size) could otherwise make an XML of any size from a small file
    cost: usize,
    /// as XML without `block` has the values: maps as hex
    old: bool,
    /// where every value and container is, for the survey's blocks reached
    #[cfg(test)]
    seen: Vec<usize>,
    /// when collected: every container shown with `n`, in the XML's order (None: a fixed array)
    arrays: Option<Vec<Option<Arr>>>,
    /// with `arrays`: every hash map (117) shown as its pairs, in the XML's order
    maps: Vec<Pairs>,
    /// the key of every pair of a hash map, in the XML's order: shown, but not a value that can change
    keys: Vec<Leaf>,
    /// non-empty arrays and maps, and non-null references, walked
    links: usize,
    /// the bytes of the texts of type 66 shown, each counted for every value that has it
    texts: usize,
    /// for each reference of type 66: how many bytes its text takes to read, and `usize::MAX` for one shown as hex.
    /// So each text is read once to find out, however many values point at it
    reads: HashMap<u64, usize>,
}

/// For each element of `d`'s XML that has `n` (an array or a map), in the XML's order: how its keys are read, for a map
/// with items. `n` is how many the XML has: earlier builds showed some as hex. None at all when no build shows that many.
pub fn maps(d: &[u8], virt: u64, n: usize) -> Vec<Option<Rc<MapKey>>> {
    let read = || -> Result<Vec<Option<Rc<MapKey>>>> {
        let doc = Doc::parse(d, virt)?.context("not of the kind whose data converts")?;
        let mut keys: HashMap<u32, Option<Rc<MapKey>>> = HashMap::new();
        Ok(own_arrays(&doc)?.1.iter().map(|a| {
            let a = a.as_ref().filter(|a| a.ty == 113 && a.count > 0)?;
            keys.entry(a.el.extra).or_insert_with(|| doc.map_key(a.el.extra).map(|k| Rc::new(k.0))).clone()
        }).collect())
    };
    (0..=3).find_map(|before| {
        BEFORE.set(before);
        let got = read();
        BEFORE.set(0);
        got.ok().filter(|m| m.len() == n)
    }).unwrap_or_default()
}

/// How the keys of a sorted map (113) are read and ordered: their type, whether the file is of the older form, and an
/// enum's values.
#[derive(Debug)]
pub struct MapKey {
    ty: u8,
    be: bool,
    values: Vec<(i64, u32)>,
}

impl MapKey {
    /// The key `text` stands for, read as `Doc::parse_value` does. None for what is no key, and for the types no map of
    /// the game (1.0.2.1) has as its key: a float, a bool, a text.
    pub fn read(&self, text: &str) -> Option<i128> {
        let t = text.trim();
        match self.ty {
            16..=23 => t.parse().ok(),
            74 | 75 | 77 => match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(h) => ((1..=8).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| i128::from_str_radix(h, 16).ok())?,
                None => Some(joaat(t) as i128),
            },
            // a 64-bit hash, shown as its bytes
            79 if t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit()) => {
                let v = u64::from_str_radix(t, 16).ok()?;
                Some(if self.be { v } else { v.swap_bytes() } as i128)
            }
            96..=98 => t.parse().ok().or_else(|| {
                let h = joaat(t);
                self.values.iter().find(|x| x.1 == h).map(|x| x.0 as i128)
            }),
            _ => None,
        }
    }

    /// Where `k` goes among `keys`: before the first larger one. None when they are in no order. An enum's keys are
    /// shown signed, but some maps have them as unsigned numbers in order (the enums whose values are hashes). When the
    /// keys fit both ways, one far below zero is taken for a hash.
    pub fn place(&self, keys: &[i128], k: i128) -> Option<usize> {
        let by = |up: i128| {
            let of = |x: i128| if x < 0 { x + up } else { x };
            keys.windows(2).all(|w| of(w[0]) <= of(w[1])).then(|| keys.iter().position(|&x| of(x) > of(k)).unwrap_or(keys.len()))
        };
        let signed = by(0);
        if !matches!(self.ty, 96..=98) {
            return signed;
        }
        let unsigned = by(1 << (8 << (self.ty - 96)));
        let hash = keys.iter().chain([&k]).any(|&x| x < -0x1_0000);
        if hash { unsigned.or(signed) } else { signed.or(unsigned) }
    }
}

/// An array (82 or 92) or a map (113) as `apply` grows it: where its count and reference are, its type, count,
/// reference, element size and element.
struct Arr {
    at: usize,
    ty: u8,
    count: usize,
    refr: u64,
    stride: usize,
    el: Member,
}

/// A hash map (117): where it is, its key and its value (and, for `paired`, the members of its struct, which its value's
/// own numbers count in), a key's bytes, a pair's bytes, where in a pair its value is, and where each pair is.
struct Pairs {
    at: usize,
    key: Member,
    value: Member,
    mems: Vec<Member>,
    klen: usize,
    pair: usize,
    voff: usize,
    slots: Vec<usize>,
}

/// The bytes of a hash map's key, for the types the data has as keys (79 is a 64-bit hash).
fn key_len(ty: u8) -> Option<usize> {
    Some(match ty {
        17 | 96 => 1,
        19 => 2,
        20 | 21 | 74 | 75 | 77 | 98 => 4,
        22 | 23 | 79 => 8,
        _ => return None,
    })
}

/// What a hash map places a key by: a hash as it is, a number (its bytes, zeros after) mixed as MurmurHash3's last step
/// does, in 32 bits or 64. Its low 7 bits are the control byte, the rest modulo the groups the group it goes in.
fn key_hash(ty: u8, k: u64) -> u64 {
    match ty {
        17 | 19 | 20 | 21 | 96 | 98 => {
            let mut h = k as u32;
            h = (h ^ h >> 16).wrapping_mul(0x85EB_CA6B);
            h = (h ^ h >> 13).wrapping_mul(0xC2B2_AE35);
            (h ^ h >> 16) as u64
        }
        22 | 23 => {
            let mut h = (k ^ k >> 33).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
            h = (h ^ h >> 33).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
            h ^ h >> 33
        }
        _ => k,
    }
}

thread_local! {
    /// What is shown as earlier builds showed it, while XML they wrote is applied (`apply`): 0 nothing; 1 text (types 66 and 68),
    /// and a list of it, as hex; 2 as builds up to 0.9.9, hash maps of a hash to a reference only, and an empty one as hex too;
    /// 3 as builds up to 0.9.4, type 77 as hex too.
    static BEFORE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn size(ty: u8) -> Option<usize> {
    Some(match ty {
        1 | 16 | 17 | 96 => 1,
        18 | 19 | 32 | 97 => 2,
        20 | 21 | 33 | 74 | 75 | 98 => 4,
        77 if BEFORE.get() < 3 => 4,
        66 if BEFORE.get() < 1 => 8,
        68 if BEFORE.get() < 1 => 16,
        22 | 23 | 48 | 7 => 8,
        50 => 12,
        49 | 51 | 52 | 82 | 92 => 16,
        53 => 48,
        54 => 64,
        _ => return None,
    })
}

/// A character that XML can not hold, or would not give back as it was.
fn unshowable(c: char) -> bool {
    c < ' ' || matches!(c, '\u{FFFE}' | '\u{FFFF}')
}

/// Whether a value of type 68 points at its characters.
fn is_long(b: &[u8]) -> bool {
    b[15] & 0x80 == 0 && b[..7].iter().any(|&x| x != 0)
}

/// The bytes that hex digits, two for each, stand for.
fn unhex(t: &str) -> Option<Vec<u8>> {
    let t = Some(t).filter(|t| t.len() % 2 == 0 && t.bytes().all(|b| b.is_ascii_hexdigit()))?;
    (0..t.len() / 2).map(|i| u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()).collect()
}

/// The 16 bytes that 32 hex digits stand for.
fn hex16(t: &str) -> Option<Vec<u8>> {
    unhex(t).filter(|b| b.len() == 16)
}

fn f16_to_f32(h: u16) -> f32 {
    let (s, e, m) = ((h >> 15) as u32, ((h >> 10) & 0x1F) as u32, (h & 0x3FF) as u32);
    let bits = match (e, m) {
        (0, 0) => s << 31,
        (0, _) => {
            // subnormal: normalise
            let mut e = 127 - 15 + 1;
            let mut m = m;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            s << 31 | (e as u32) << 23 | (m & 0x3FF) << 13
        }
        (31, 0) => s << 31 | 0xFF << 23,
        (31, _) => s << 31 | 0xFF << 23 | m << 13,
        _ => s << 31 | (e + 127 - 15) << 23 | m << 13,
    };
    f32::from_bits(bits)
}

fn f32_to_f16(f: f32) -> u16 {
    let b = f.to_bits();
    let s = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xFF) as i32;
    let m = b & 0x7F_FFFF;
    if e == 0xFF {
        return s | 0x7C00 | if m != 0 { 0x200 } else { 0 };
    }
    let e2 = e - 127 + 15;
    if e2 >= 31 {
        return s | 0x7C00;
    }
    if e2 <= 0 {
        if e2 < -10 {
            return s;
        }
        let m = m | 0x80_0000;
        let shift = (14 - e2) as u32;
        let half = 1 << (shift - 1);
        let r = m >> shift;
        let rem = m & ((1 << shift) - 1);
        let r = if rem > half || (rem == half && r & 1 == 1) { r + 1 } else { r };
        return s | r as u16;
    }
    let r = (e2 as u32) << 10 | m >> 13;
    let rem = m & 0x1FFF;
    let r = if rem > 0x1000 || (rem == 0x1000 && r & 1 == 1) { r + 1 } else { r };
    s | r as u16
}

fn xml_name(dict: &Dict, h: u32) -> String {
    match (dict.0)(h) {
        Some(n) if n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && n.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)) => n,
        _ => format!("_0x{h:08X}"),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl<'a> Doc<'a> {
    /// A PSIN file, or a PSO resource (`virt` bytes of virtual block, then its physical block).
    fn parse(d: &'a [u8], virt: u64) -> Result<Option<Doc<'a>>> {
        if !d.starts_with(b"PSIN") && d.get(0x10..0x14) == Some(b"0DRP") {
            return resource::parse(d, virt as usize).map(Some);
        }
        ensure!(d.starts_with(b"PSIN"), "not a PSIN file");
        let mut secs = HashMap::new();
        let mut p = 0;
        while p + 8 <= d.len() {
            let n = u32::from_be_bytes(rd(d, p + 4)?) as usize;
            if n < 8 || p + n > d.len() {
                break;
            }
            secs.insert(<[u8; 4]>::try_from(&d[p..p + 4]).unwrap(), (p, n));
            p += n;
        }
        let Some(&(o, n)) = secs.get(b"LSCH") else { return Doc::older(d, &secs) };
        let body = &d[o + 8..o + n];
        let (mut hdrs, mut q) = (Vec::new(), 0);
        while q + 32 <= body.len() && body[q + 16..q + 24] == [0xAA; 8] {
            hdrs.push((u32::from_le_bytes(rd(body, q)?), u32::from_le_bytes(rd(body, q + 24)?), u16::from_le_bytes(rd(body, q + 30)?)));
            q += 32;
        }
        let mut structs = HashMap::new();
        for (name, sz, cnt) in hdrs {
            let mems = (0..cnt as usize).map(|k| member(body, q + 16 * k)).collect::<Result<_>>()?;
            q += 16 * cnt as usize;
            structs.insert(name, (sz, mems));
        }
        let mut enums = HashMap::new();
        if let Some(&(o, n)) = secs.get(b"LENM") {
            for e in crate::psin::parse_lenm(&d[o + 8..o + n])? {
                enums.insert(e.name_hash, e.values.iter().map(|&(v, n)| (v, n as u32)).collect());
            }
        }
        let mut blocks = Vec::new();
        let mut p = 8;
        let mut hs = Vec::new();
        while p + 16 <= d.len() && d[p + 8..p + 16] == [0xAA; 8] {
            hs.push((u32::from_le_bytes(rd(d, p)?), u32::from_le_bytes(rd(d, p + 4)?) as usize));
            p += 16;
        }
        let mut at = (8 + 16 * hs.len()).next_multiple_of(16);
        for (t, n) in hs {
            ensure!(at + n <= d.len(), "PSIN block past the end");
            blocks.push((t, at, n));
            at = (at + n).next_multiple_of(16);
        }
        let mut doc = Doc { d, structs, enums, blocks, root: None, be: false };
        // LRSC holds a 0DRP resource header whose +0x10 is the root's reference: 0x1420ACB90 copies it
        // to +0x20 of the resource, which 0x1409DFCCA reads.
        if let Some(&(o, n)) = secs.get(b"LRSC") {
            if n >= 0x20 {
                doc.set_root(u64::from_le_bytes(rd(d, o + 0x18)?))?;
            }
        }
        Ok(Some(doc))
    }

    /// The root from its reference. A root that is a 0xDE396FE2 document is the binary-XML kind, psin.rs's.
    fn set_root(&mut self, r: u64) -> Result<()> {
        let x = self.reference(r)?.filter(|x| x.0 != 0xDE39_6FE2 && self.structs.contains_key(&x.0));
        self.root = x.map(|x| (x.0, x.1, (r & 0xF_FFFF) as usize));
        Ok(())
    }

    /// The older form: `PSIN`, `PMAP`, `PSCH` and no `LSCH`, its numbers big-endian. When the reader
    /// 0x14407E700 finds no `LRSC` (from 0x14407ECDB) it swaps PMAP (0x145F029B0) and PSCH (0x14407C850)
    /// in place, makes the schema of the form above from PSCH (0x145B60AB0: a structure 0x145B60BA0,
    /// a member 0x145B60E90, its type 0x1402948A0), the blocks from PMAP (0x145DE2500), the root's
    /// reference from PMAP +8 (0x14407ED70), and swaps each block's values by that schema
    /// (0x145B925D0). vicerpf reads it the same way, but does not swap: it reads the numbers big-endian.
    fn older(d: &'a [u8], secs: &HashMap<[u8; 4], (usize, usize)>) -> Result<Option<Doc<'a>>> {
        let (Some(&(pm, _)), Some(&(ps, _)), Some(&(sc, _))) = (secs.get(b"PMAP"), secs.get(b"PSIN"), secs.get(b"PSCH")) else { return Ok(None) };
        let be16 = |o: usize| -> Result<u16> { Ok(u16::from_be_bytes(rd(d, o)?)) };
        let be32 = |o: usize| -> Result<u32> { Ok(u32::from_be_bytes(rd(d, o)?)) };
        // PMAP: u32 root block at +8, u16 count at +0x10, then { u32 type, u32 offset from the PSIN
        // section, u32, u32 size } a block from +0x18; a type below 0x100 is a member type (0x145B926C0)
        let mut blocks = Vec::new();
        for i in 0..be16(pm + 0x10)? as usize {
            let e = pm + 0x18 + 16 * i;
            let (t, at, n) = (be32(e)?, ps + be32(e + 4)? as usize, be32(e + 12)? as usize);
            ensure!(at + n <= d.len(), "PSIN block past the end");
            let t = match t {
                11 | 13..=16 => 0,
                12 => 66,
                0..=0xFF => older_type(t as u8, 0) as u32,
                _ => t,
            };
            blocks.push((t, at, n));
        }
        // PSCH: u32 count, then { u32 name, u32 offset } an element. A structure (first byte 0): u16
        // count at +2, u32 size at +4, members of 12 bytes from +0xC { u32 name, u8 type, u8 subtype
        // (its top 2 bits are bits 16 and 17 of the offset), u16 offset, u32 reference: a structure's or
        // enum's hash, else two u16 }. An enum (1): u16 count at +2, values of 16 bytes from +4
        // { u32 name, 4 bytes, s64 value }.
        let (mut structs, mut enums) = (HashMap::new(), HashMap::new());
        for i in 0..be32(sc + 8)? as usize {
            let (name, at) = (be32(sc + 12 + 8 * i)?, sc + be32(sc + 16 + 8 * i)? as usize);
            let n = be16(at + 2)? as usize;
            match rd::<1>(d, at)?[0] {
                0 => {
                    let mut mems = Vec::new();
                    for m in (0..n).map(|k| at + 12 + 12 * k) {
                        let [t, sub] = rd(d, m + 4)?;
                        let ty = older_type(t, sub & 0x3F);
                        let (hi, lo) = (be16(m + 8)?, be16(m + 10)?);
                        // as 0x145B60E90 fills a member's ref and extra, by its type's high nibble
                        let (refi, extra) = match ty >> 4 {
                            5 => (lo & 0xFFF, hi as u32),
                            6 if (99..=104).contains(&ty) => (hi, 0),
                            7 => (0, hi as u32 | (lo as u32) << 16),
                            4 | 8 => (0, hi as u32),
                            _ => (0, be32(m + 8)?),
                        };
                        mems.push(Member { name: be32(m)?, off: be16(m + 6)? as u32 | ((sub >> 6) as u32) << 16, ty, refi, extra });
                    }
                    structs.insert(name, (be32(at + 4)?, mems));
                }
                1 => {
                    let vals = (0..n).map(|k| at + 4 + 16 * k).map(|v| Ok((i64::from_be_bytes(rd(d, v + 8)?), be32(v)?))).collect::<Result<_>>()?;
                    enums.insert(name, vals);
                }
                k => bail!("PSCH: element {i} is of kind {k}"),
            }
        }
        let mut doc = Doc { d, structs, enums, blocks, root: None, be: true };
        // the game takes the 8 bytes at PMAP +8 for the root's reference, the first 4 swapped
        doc.set_root(be32(pm + 8)? as u64 | (u32::from_le_bytes(rd(d, pm + 12)?) as u64) << 32)?;
        Ok(Some(doc))
    }

    /// A count of `n` bytes at `at`, in the file's byte order.
    fn num(&self, at: usize, n: usize) -> Result<u64> {
        let mut v = [0u8; 8];
        v[..n].copy_from_slice(self.d.get(at..at + n).context("PSIN: read past the end")?);
        if self.be {
            v[..n].reverse();
        }
        Ok(u64::from_le_bytes(v))
    }

    /// The reference at `at`. In the older form the game swaps only its first 4 bytes (0x14407C9D0).
    fn ref_at(&self, at: usize) -> Result<u64> {
        Ok(if self.be { self.num(at, 4)? | (u32::from_le_bytes(rd(self.d, at + 4)?) as u64) << 32 } else { self.num(at, 8)? })
    }

    /// Whether a value of this type is shown as a value (else as hex).
    fn decoded(&self, ty: u8) -> bool {
        size(ty).is_some() && (!self.be || width(ty).is_some())
    }

    /// A value's bytes in little-endian order (or back): in the older form, its numbers reversed.
    fn le(&self, ty: u8, b: &[u8]) -> Vec<u8> {
        let mut v = b.to_vec();
        if let (true, Some(w)) = (self.be, width(ty)) {
            v.chunks_mut(w).for_each(|c| c.reverse());
        }
        v
    }

    /// The first block, where XML without `block` starts.
    fn first(&self) -> Option<(u32, usize)> {
        self.blocks.first().filter(|b| self.structs.contains_key(&b.0)).map(|b| (b.0, b.1))
    }

    /// The key of a map whose pairs are structs of type `t`: how it is read, and its member.
    fn map_key(&self, t: u32) -> Option<(MapKey, Member)> {
        let m = *self.structs.get(&t)?.1.iter().find(|m| m.name != 0x100)?;
        let values = if matches!(m.ty, 96..=98) { self.enums.get(&m.extra).cloned().unwrap_or_default() } else { Vec::new() };
        Some((MapKey { ty: m.ty, be: self.be, values }, m))
    }

    /// The values from the root, or (`old`) as XML without `block` has them (`apply` walks them with its XML).
    #[cfg(test)]
    #[allow(dead_code)] // Upstream test traversal helper.
    fn walk(&self, old: bool) -> Result<Out<'static>> {
        let (t, at) = if old { self.first() } else { self.root.map(|r| (r.0, r.1)) }.context("this PSIN file is not of the kind whose data converts")?;
        let mut out = Out { xml: None, leaves: Vec::new(), cost: 0, old, #[cfg(test)] seen: Vec::new(), arrays: None, maps: Vec::new(), keys: Vec::new(), links: 0, texts: 0, reads: HashMap::new() };
        self.walk_struct(t, at, 0, &mut out)?;
        Ok(out)
    }

    /// (block type, where it points, where its block ends), None for null.
    fn reference(&self, r: u64) -> Result<Option<(u32, usize, usize)>> {
        if r << 8 == 0 {
            return Ok(None);
        }
        let (bi, off) = ((r & 0xF_FFFF) as usize, (r >> 20 & 0xF_FFFF_FFFF) as usize);
        let &(t, at, n) = self.blocks.get(bi.wrapping_sub(1)).with_context(|| format!("reference 0x{r:x}: no block {bi}"))?;
        ensure!(off <= n, "reference 0x{r:x} past its block");
        Ok(Some((t, at + off, at + n)))
    }

    /// A hash map (type 117): { u32 groups, u32 count, u64 ref }, the reference to `groups` (a power of two) groups, each
    /// 16 control bytes (the low 7 bits of a slot's key as `key_hash` has it, 0x80 for an empty slot) then 16 pairs, whose
    /// form is in the schema (`pair_form`). `extra` holds the key's and the value's member numbers (low and high 16 bits).
    /// Its pairs are in the groups' order. None for an empty map (shown as `n="0"`), and for one of the older form and one
    /// where a key is not where the game looks for it, which stay hex: a key is in its group, or in a later one when all from its own on are full.
    fn hash_map(&self, m: &Member, mems: &[Member], at: usize) -> Result<Option<Pairs>> {
        let before = BEFORE.get() > 1;
        let el = |i: u32| mems.get(i as usize).filter(|e| e.name == 0x100).copied();
        let (Some(key), Some(value)) = (el(m.extra & 0xFFFF), el(m.extra >> 16)) else { return Ok(None) };
        let Some(klen) = key_len(key.ty) else { return Ok(None) };
        if if before { !matches!(key.ty, 74 | 75) || value.ty != 7 } else { self.be } {
            return Ok(None);
        }
        let (groups, count) = (self.num(at, 4)? as usize, self.num(at + 4, 4)? as usize);
        let Some((t, p, end)) = self.reference(self.ref_at(at + 8)?)? else { return Ok(None) };
        let form = if before { Some((16, 8)) } else { self.pair_form(t, klen, &key, &value) };
        let Some((pair, voff)) = form.filter(|_| count > 0 && (before || groups.is_power_of_two())) else { return Ok(None) };
        let step = 16 + 16 * pair;
        if groups.checked_mul(step).is_none_or(|n| n > end - p) {
            return Ok(None);
        }
        let full = |g: usize| (0..16).all(|i| self.d[p + g * step + i] != 0x80);
        // how many groups right before this one are full, the last ones before the first
        let mut run = (0..groups).rev().take_while(|&g| full(g)).count();
        let mut slots = Vec::new();
        for g in 0..groups {
            let c = p + g * step;
            for i in (0..16).filter(|&i| self.d[c + i] != 0x80) {
                let s = c + 16 + i * pair;
                let h = key_hash(key.ty, self.num(s, klen)?);
                let past = g.wrapping_sub((h >> 7) as usize) & (groups - 1);
                // a control byte that is not its key's, or a key the game would not find: not this form
                if self.d[c + i] as u64 != h & 0x7F || !before && past > run {
                    return Ok(None);
                }
                slots.push(s);
            }
            run = if full(g) { run + 1 } else { 0 };
        }
        Ok((slots.len() == count).then_some(Pairs { at, key, value, mems: Vec::new(), klen, pair, voff, slots }))
    }

    /// The bytes of a pair, and where in it the value is, in a hash map whose groups are the struct `t`: its 16 control
    /// bytes, then a fixed array of 16 pairs, each a struct of the key and the value.
    fn pair_form(&self, t: u32, klen: usize, key: &Member, value: &Member) -> Option<(usize, usize)> {
        let Some((size, mems)) = self.structs.get(&t) else { return (matches!(key.ty, 74 | 75) && value.ty == 7).then_some((16, 8)) };
        let find = |ms: &[Member], n: u32| ms.iter().find(|m| m.name == n).copied();
        let pairs = find(mems, 0x93C4_95AF).filter(|m| m.ty == 80 && m.off == 16 && m.extra == 16)?;
        let el = mems.get(pairs.refi as usize).filter(|e| e.name == 0x100 && e.ty == 5)?;
        let (pair, ms) = self.structs.get(&el.extra)?;
        let (k, v) = (find(ms, 0x6098_A50E)?, find(ms, 0x063F_A3F2)?);
        let (pair, voff) = (*pair as usize, v.off as usize);
        let long = match value.ty {
            117 => 16,
            113 => 24,
            _ => self.stride(value).unwrap_or(1),
        };
        (k.off == 0 && voff >= klen && voff + long <= pair && *size as usize == 16 + 16 * pair).then_some((pair, voff))
    }

    /// A hash map's key as text: a 64-bit hash as 0x and 16 digits, any other as a value of its type.
    fn show_key(&self, k: &Leaf, dict: Option<&Dict>) -> String {
        if k.ty != 79 {
            return self.show(k.at, k.ty, k.len, k.extra, dict);
        }
        format!("0x{:016X}", self.num(k.at, 8).unwrap_or(0))
    }

    /// Text back to the bytes of a key like `k`.
    fn parse_key(&self, text: &str, k: &Leaf) -> Result<Vec<u8>> {
        if k.ty != 79 {
            return self.parse_value(text, k);
        }
        let h = text.trim().strip_prefix("0x").filter(|h| h.len() == 16).and_then(|h| u64::from_str_radix(h, 16).ok());
        Ok(h.with_context(|| format!("{text:?}: 0x and 16 hex digits expected"))?.to_le_bytes().to_vec())
    }

    /// Where new items of block `bi` may start: a multiple of its struct's size, where the game steps
    /// through a block one struct at a time, in a PSIN file and a PSO resource's region alike (stock blocks
    /// are whole structs: the copy of an item 8 bytes off in catalog_sp's 0x102B3CF2 block had its array's
    /// capacity set from the bytes before it, and an archetype 8 bytes off in a .ztyp was never constructed);
    /// else 16.
    fn unit(&self, bi: usize) -> usize {
        let s = self.blocks.get(bi.wrapping_sub(1)).and_then(|b| self.structs.get(&b.0)).map_or(0, |s| s.0 as usize);
        if s > 0 { s } else { 16 }
    }

    fn stride(&self, m: &Member) -> Option<usize> {
        if m.ty == 5 { self.structs.get(&m.extra).map(|s| s.0 as usize) } else { self.sized(m.ty) }
    }

    /// `size`, but for text of the older form, whose layout is not known: it stays hex, and so does a list of it.
    fn sized(&self, ty: u8) -> Option<usize> {
        size(ty).filter(|_| !matches!(ty, 66 | 68) || !self.be)
    }

    /// The text of a value of type 68, its 16 bytes given. In place when the last byte has its top bit set: its low 7 bits
    /// are the length, and zeros fill what is left. Else { u64 reference into the characters' block, u16 length, u16
    /// capacity (the closing zero too), u32 1 }. All zeros are an empty text. None for bytes that no text in XML would give
    /// back, which stay hex; a length or a reference that is outside is an error.
    fn string(&self, b: &[u8]) -> Result<Option<String>> {
        if b.iter().all(|&x| x == 0) {
            return Ok(Some(String::new()));
        }
        let chars = if b[15] & 0x80 != 0 {
            let n = (b[15] & 0x7F) as usize;
            ensure!(n <= 15, "a text of {n} bytes in the place of 15");
            if b[n..15].iter().any(|&x| x != 0) {
                return Ok(None);
            }
            &b[..n]
        } else {
            let n = u16::from_le_bytes([b[8], b[9]]) as usize;
            match self.reference(u64::from_le_bytes(b[..8].try_into().unwrap())).context("a text")? {
                None if n == 0 => return Ok(None),
                None => bail!("a text of {n} bytes with no reference to them"),
                Some((_, p, end)) => {
                    ensure!(n <= end - p, "a text of {n} bytes past the end of its block");
                    &self.d[p..p + n]
                }
            }
        };
        Ok(std::str::from_utf8(chars).ok().filter(|t| !t.chars().any(unshowable)).map(str::to_string))
    }

    /// The text of a value of type 66, its 8 bytes given: a reference to characters that a zero byte ends, in a block of
    /// type 0x10. Also how many bytes were read to find that zero. None for null and for a reference to anything but
    /// the start of a text that XML would give back: these stay hex, as they were before this was read.
    fn pointed(&self, b: &[u8]) -> (Option<String>, usize) {
        let r = u64::from_le_bytes(b[..8].try_into().unwrap());
        let Some((0x10, p, end)) = self.reference(r).ok().flatten() else { return (None, 0) };
        // the first in the block, or right after another's zero
        if r >> 20 & 0xF_FFFF_FFFF != 0 && self.d[p - 1] != 0 {
            return (None, 0);
        }
        let chars = &self.d[p..end];
        let Some(n) = chars.iter().position(|&x| x == 0) else { return (None, chars.len()) };
        (std::str::from_utf8(&chars[..n]).ok().filter(|t| !t.chars().any(unshowable)).map(str::to_string), n + 1)
    }

    /// That a value of type 66 may become `b` (its first 8 bytes): null, or a reference into a block of characters. The
    /// place there may be no start of a text.
    fn may_point(&self, b: &[u8]) -> Result<()> {
        let r = u64::from_le_bytes(b[..8].try_into().unwrap());
        ensure!(matches!(self.reference(r), Ok(None | Some((0x10, ..)))), "{}: 16 hex digits mean a reference here, and this one is not to a block of characters of the file", b[..8].iter().map(|x| format!("{x:02x}")).collect::<String>());
        Ok(())
    }

    fn walk_struct(&self, name: u32, at: usize, depth: usize, out: &mut Out) -> Result<()> {
        ensure!(depth < 64, "PSIN nested too deep");
        let (sz, mems) = self.structs.get(&name).context("struct not in the schema")?;
        ensure!(at + *sz as usize <= self.d.len(), "struct past the end");
        let real: Vec<u32> = mems.iter().filter(|m| m.name != 0x100).map(|m| m.off).collect();
        for m in mems.iter().filter(|m| m.name != 0x100) {
            // a value's room: up to the next member, or the struct's end
            let room = real.iter().copied().filter(|&o| o > m.off).min().unwrap_or(*sz).saturating_sub(m.off);
            let tag = match &out.xml { Some((_, dict)) => xml_name(dict, m.name), None => String::new() };
            self.walk_value(m, mems, at + m.off as usize, room as usize, &tag, depth, out)?;
        }
        Ok(())
    }

    fn open(&self, out: &mut Out, depth: usize, tag: &str, attrs: &str) {
        if let Some((x, _)) = &mut out.xml {
            let _ = writeln!(x, "{}<{tag}{attrs}>", "  ".repeat(depth));
        }
    }
    fn close(&self, out: &mut Out, depth: usize, tag: &str) {
        if let Some((x, _)) = &mut out.xml {
            let _ = writeln!(x, "{}</{tag}>", "  ".repeat(depth));
        }
    }
    fn empty(&self, out: &mut Out, depth: usize, tag: &str, attrs: &str) {
        if let Some((x, _)) = &mut out.xml {
            let _ = writeln!(x, "{}<{tag}{attrs} />", "  ".repeat(depth));
        }
    }

    /// A file's values each have bytes of their own, so 8 walks and value bytes per byte of the file means repeats;
    /// every PSIN file and PSO resource of the package stays under it (the surveys).
    fn fits(&self, out: &Out) -> Result<()> {
        ensure!(out.cost <= 8 * self.d.len() + 1024, "PSIN: more values than the file holds bytes (arrays, references or texts that repeat one another, or elements of no size)");
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn leaf(&self, out: &mut Out, depth: usize, tag: &str, at: usize, ty: u8, len: usize, extra: u32) -> Result<()> {
        // a member's offset is not checked against its struct's size
        ensure!(at + len <= self.d.len(), "PSIN: a value past the end");
        out.cost += len;
        let mut hex = !self.decoded(ty);
        if ty == 68 && !hex {
            let b = &self.d[at..at + len];
            // the characters count before they are read, also those that stay hex: many values may share them
            if is_long(b) {
                out.cost += u16::from_le_bytes([b[8], b[9]]) as usize;
                self.fits(out)?;
            }
            hex = self.string(b)?.is_none();
        }
        if ty == 66 && !hex {
            // many values may share a long text: what goes over the limit stays hex, as no value may make a file that
            // earlier builds read unreadable. The limit is the texts' own, so the values after them still fit
            let b = &self.d[at..at + len];
            let read = *out.reads.entry(self.ref_at(at)? << 8).or_insert_with(|| match self.pointed(b) {
                (Some(_), n) => n,
                (None, _) => usize::MAX,
            });
            hex = out.texts.saturating_add(read) > 8 * self.d.len() + 1024;
            if !hex {
                out.texts += read;
            }
        }
        if let Some((x, dict)) = &mut out.xml {
            // `show` has the text, also where it is over the limit
            let text = if ty == 66 && hex { self.d[at..at + len].iter().map(|b| format!("{b:02x}")).collect() } else { self.show(at, ty, len, extra, Some(dict)) };
            let hex = if hex { " hex=\"1\"" } else { "" };
            let _ = writeln!(x, "{}<{tag}{hex}>{}</{tag}>", "  ".repeat(depth), esc(&text));
        }
        out.leaves.push(Leaf { at, ty, len, extra });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_value(&self, m: &Member, mems: &[Member], at: usize, room: usize, tag: &str, depth: usize, out: &mut Out) -> Result<()> {
        // an array or map can name itself as its own element, and never gets to `walk_struct`
        ensure!(depth < 96, "PSIN nested too deep");
        let d = depth + 1;
        out.cost += 1;
        self.fits(out)?;
        #[cfg(test)]
        out.seen.push(at);
        let name_of = |out: &Out, h: u32| match &out.xml { Some((_, dict)) => xml_name(dict, h), None => String::new() };
        match m.ty {
            5 if self.structs.contains_key(&m.extra) => {
                let t = name_of(out, m.extra);
                self.open(out, d, tag, &format!(" type=\"{t}\""));
                self.walk_struct(m.extra, at, d, out)?;
                self.close(out, d, tag);
            }
            7 => match self.reference(self.ref_at(at)?)? {
                None => self.empty(out, d, tag, " null=\"1\""),
                Some((t, p, _)) if self.structs.contains_key(&t) => {
                    out.links += 1;
                    let tn = name_of(out, t);
                    self.open(out, d, tag, &format!(" type=\"{tn}\""));
                    self.walk_struct(t, p, d, out)?;
                    self.close(out, d, tag);
                }
                Some(_) => self.leaf(out, d, tag, at, 0, 8, 0)?,
            },
            80 | 82 | 92 | 113 if !(out.old && m.ty == 113) => {
                let mut el = mems.get(m.refi as usize).filter(|e| e.name == 0x100).copied();
                let (count, base) = match m.ty {
                    80 => (m.extra as usize, Some(at)),
                    // the counts and references where 0x145B4C5B0 swaps them for 82 (0x145B4C9F0) and 92 (0x14407CA10)
                    82 => (self.num(at + 8, 2)? as usize, self.reference(self.ref_at(at)?)?.map(|x| x.1)),
                    92 => (self.num(at, 4)? as usize, self.reference(self.ref_at(at + 8)?)?.map(|x| x.1)),
                    _ => {
                        // a map: 0x140C0FB90 takes its reference at +8, 0x14407CAF0 swaps it and the
                        // u16 count and capacity after it; its pairs are structs of the type of the block
                        // it points into (the data: all 5,649 non-empty maps of data.rpf's files)
                        let r = self.reference(self.ref_at(at + 8)?)?;
                        el = r.map(|x| Member { name: 0x100, off: 0, ty: 5, refi: 0, extra: x.0 });
                        (self.num(at + 16, 2)? as usize, r.map(|x| x.1))
                    }
                };
                let stride = el.as_ref().and_then(|e| self.stride(e));
                match (el, stride, base) {
                    (Some(el), Some(stride), Some(base)) if count > 0 => {
                        ensure!(base + count * stride <= self.d.len(), "array past the end");
                        // a fixed array is in place: an item that holds one is copied whole
                        if m.ty != 80 {
                            out.links += 1;
                        }
                        if let Some(arrays) = &mut out.arrays {
                            let arr = match m.ty {
                                82 | 92 | 113 => Some(Arr { at, ty: m.ty, count, refr: self.ref_at(if m.ty == 82 { at } else { at + 8 })?, stride, el }),
                                _ => None,
                            };
                            arrays.push(arr);
                        }
                        self.open(out, d, tag, &format!(" n=\"{count}\""));
                        for i in 0..count {
                            self.walk_value(&el, mems, base + i * stride, stride, "Item", d, out)?;
                        }
                        self.close(out, d, tag);
                    }
                    (_, _, _) if count == 0 => {
                        if let Some(a) = &mut out.arrays {
                            a.push(matches!(m.ty, 82 | 92 | 113).then_some(Arr { at, ty: m.ty, count: 0, refr: 0, stride: 0, el: *m }));
                        }
                        self.empty(out, d, tag, " n=\"0\"")
                    }
                    _ => self.leaf(out, d, tag, at, 0, if matches!(m.ty, 80 | 113) { room } else { 16 }, 0)?,
                }
            }
            117 if !out.old => match self.hash_map(m, mems, at)? {
                Some(p) => {
                    out.links += 1;
                    self.open(out, d, tag, "");
                    if out.arrays.is_some() {
                        out.maps.push(Pairs { mems: mems.to_vec(), slots: p.slots.clone(), ..p });
                    }
                    for &s in &p.slots {
                        // the key is shown, not a value: its control byte and group go with it
                        let k = Leaf { at: s, ty: p.key.ty, len: p.klen, extra: p.key.extra };
                        let key = match &out.xml { Some((_, dict)) => esc(&self.show_key(&k, Some(dict))), None => String::new() };
                        out.keys.push(k);
                        self.open(out, d + 1, "Item", &format!(" key=\"{key}\""));
                        self.walk_value(&p.value, mems, s + p.voff, p.pair - p.voff, "value", d + 1, out)?;
                        self.close(out, d + 1, "Item");
                    }
                    self.close(out, d, tag);
                }
                None if BEFORE.get() < 2 && self.d.get(at..at + 16).is_some_and(|b| b.iter().all(|&x| x == 0)) => {
                    // it has no item to copy, like a fixed array
                    if let Some(a) = &mut out.arrays {
                        a.push(None);
                    }
                    self.empty(out, d, tag, " n=\"0\"")
                }
                None => self.leaf(out, d, tag, at, 117, room.min(self.d.len().saturating_sub(at)), 0)?,
            },
            t if self.sized(t).is_some() => self.leaf(out, d, tag, at, t, self.sized(t).unwrap(), m.extra)?,
            // hex; the member type is kept for the survey (show and parse_value treat it as hex)
            t => self.leaf(out, d, tag, at, t, room.min(self.d.len().saturating_sub(at)), 0)?,
        }
        Ok(())
    }

    /// A value as text (with names when `dict` is given).
    fn show(&self, at: usize, ty: u8, len: usize, extra: u32, dict: Option<&Dict>) -> String {
        let raw = &self.d[at..at + len];
        if !self.decoded(ty) {
            return raw.iter().map(|x| format!("{x:02x}")).collect();
        }
        let b = &self.le(ty, raw)[..];
        let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let floats = |n: usize| (0..n).map(|i| format!("{}", f(4 * i))).collect::<Vec<_>>().join(", ");
        let int = |signed: bool| -> i128 {
            let mut v = [0u8; 16];
            v[..len].copy_from_slice(b);
            let u = u128::from_le_bytes(v);
            if signed && len < 16 && b[len - 1] & 0x80 != 0 { (u | !0u128 << (8 * len)) as i128 } else { u as i128 }
        };
        match ty {
            1 => if b[0] != 0 { "true".into() } else { "false".into() },
            16 | 18 | 20 | 22 => int(true).to_string(),
            17 | 19 | 21 | 23 => int(false).to_string(),
            32 => format!("{}", f16_to_f32(u16::from_le_bytes([b[0], b[1]]))),
            33 => format!("{}", f(0)),
            48 => floats(2),
            49 | 50 => floats(3),
            51 | 52 => floats(4),
            53 => floats(12),
            54 => floats(16),
            74 | 75 | 77 => {
                let h = u32::from_le_bytes(b.try_into().unwrap());
                dict.and_then(|dict| (dict.0)(h)).filter(|_| h != 0).unwrap_or_else(|| format!("0x{h:08X}"))
            }
            96..=98 => {
                let v = int(true) as i64;
                let name = self.enums.get(&extra).and_then(|vals| vals.iter().find(|x| x.0 == v)).and_then(|x| dict.and_then(|dict| (dict.0)(x.1)));
                name.unwrap_or_else(|| v.to_string())
            }
            _ => {
                let text = match ty {
                    66 if self.decoded(66) => self.pointed(b).0,
                    68 => self.string(b).ok().flatten(),
                    _ => None,
                };
                text.unwrap_or_else(|| b.iter().map(|x| format!("{x:02x}")).collect())
            }
        }
    }

    /// Text back to a value's bytes.
    fn parse_value(&self, text: &str, l: &Leaf) -> Result<Vec<u8>> {
        let t = text.trim();
        if !self.decoded(l.ty) {
            ensure!(t.len() == 2 * l.len && t.is_ascii(), "{t:?}: {} hex digits expected", 2 * l.len);
            return (0..l.len).map(|i| u8::from_str_radix(&t[2 * i..2 * i + 2], 16)).collect::<std::result::Result<_, _>>().context("not hex");
        }
        let cur = self.le(l.ty, &self.d[l.at..l.at + l.len]);
        // a number past a float's range would become infinity
        let float = |x: &str, max: f32, what: &str| -> Result<f32> {
            let v = x.trim().parse::<f32>().with_context(|| format!("{x:?}: not a number"))?;
            ensure!(v.is_finite() && v.abs() <= max, "{}: out of range for {what} (-{max:e} to {max:e})", x.trim());
            Ok(v)
        };
        let floats = |n: usize, len: usize| -> Result<Vec<u8>> {
            let v: Vec<f32> = t.split(',').map(|x| float(x, f32::MAX, "a 32-bit float")).collect::<Result<_>>().with_context(|| format!("{t:?}: not {n} numbers"))?;
            let before = if matches!(l.ty, 48 | 50) { " (builds before this one showed type 48 as one number and 50 as two: convert the entry again)" } else { "" };
            ensure!(v.len() == n, "{t:?}: {n} numbers expected{before}");
            let mut out: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            out.extend_from_slice(&cur[out.len()..len]); // padding as it was
            Ok(out)
        };
        let int = |signed: bool| -> Result<Vec<u8>> {
            let v: i128 = t.parse().with_context(|| format!("{t:?}: not a whole number"))?;
            let bits = 8 * l.len as u32;
            let (lo, hi) = if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) };
            ensure!((lo..=hi).contains(&v), "{t}: out of range for {} {bits}-bit integer ({lo} to {hi})", if signed { "a signed" } else { "an unsigned" });
            Ok(v.to_le_bytes()[..l.len].to_vec())
        };
        let v = match l.ty {
            1 => match t {
                "true" | "1" => vec![1],
                "false" | "0" => vec![0],
                _ => bail!("{t:?}: true or false"),
            },
            16 | 18 | 20 | 22 => int(true)?,
            17 | 19 | 21 | 23 => int(false)?,
            32 => f32_to_f16(float(t, 65504.0, "a 16-bit float")?).to_le_bytes().to_vec(),
            33 => float(t, f32::MAX, "a 32-bit float")?.to_le_bytes().to_vec(),
            48 => floats(2, 8)?,
            49 => floats(3, 16)?,
            50 => floats(3, 12)?,
            51 | 52 => floats(4, 16)?,
            53 => floats(12, 48)?,
            54 => floats(16, 64)?,
            // a hash with a typo in it is not a name
            74 | 75 | 77 => match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                Some(h) if (1..=8).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit()) => u32::from_str_radix(h, 16)?.to_le_bytes().to_vec(),
                Some(_) => bail!("{t:?}: a hash is 0x and up to 8 hex digits"),
                None => joaat(t).to_le_bytes().to_vec(),
            },
            96..=98 => match t.parse::<i128>() {
                // a number as it is shown: signed
                Ok(_) => int(true)?,
                Err(_) => {
                    let h = joaat(t);
                    let v = self.enums.get(&l.extra).and_then(|vals| vals.iter().find(|x| x.1 == h)).map(|x| x.0).with_context(|| format!("{t:?}: not a value of this enum"))?;
                    v.to_le_bytes()[..l.len].to_vec()
                }
            },
            66 | 68 => bail!("text is put in by `values`"),
            t => unreachable!("type {t} has no size"),
        };
        Ok(self.le(l.ty, &v))
    }

    /// What `text` makes of a value of type 68 whose bytes are `cur`; `hex`: marked as hex. Up to 14 bytes go in place
    /// and longer ones to the block of characters, as in the game's files, where 15 bytes are never in place.
    fn new_text(&self, text: &str, hex: bool, cur: &[u8]) -> Result<NewText> {
        // text laid out over lines by an editor; else spaces are the text's own, as many of the game's have them
        let t = if text.contains('\n') { text.trim() } else { text };
        let set = |b: Vec<u8>| if b == cur { NewText::Same } else { NewText::Bytes(b) };
        if hex {
            let b = hex16(t.trim()).with_context(|| format!("{t:?}: 32 hex digits expected (to write text, take hex=\"1\" away)"))?;
            // unedited: `leaf` has checked it
            if b != cur {
                self.string(&b)?;
            }
            return Ok(set(b));
        }
        if self.string(cur)?.as_deref() == Some(t) {
            return Ok(NewText::Same);
        }
        // the 16 bytes as hex, as a patch made for an earlier build sets them
        if let Some(b) = hex16(t).filter(|b| matches!(self.string(b), Ok(Some(_)))) {
            return Ok(set(b));
        }
        if let Some(c) = t.chars().find(|&c| unshowable(c)) {
            bail!("{t:?}: a text can not hold the character U+{:04X}", c as u32);
        }
        if t.len() <= 14 {
            let mut b = vec![0; 16];
            b[..t.len()].copy_from_slice(t.as_bytes());
            b[15] = 0x80 | t.len() as u8;
            return Ok(set(b));
        }
        ensure!(t.len() < 0xFFFF, "a text of {} bytes: at most 65,534 fit", t.len());
        // the block its characters are in now, else the first block of characters
        let own = if is_long(cur) { Some((cur[0] as usize) | (cur[1] as usize) << 8 | (cur[2] as usize & 0xF) << 16) } else { None };
        let bi = own.or_else(|| self.blocks.iter().position(|b| b.0 == 0x10).map(|i| i + 1));
        let bi = bi.with_context(|| format!("{t:?} is {} bytes: this file has no block of characters, so a text in it holds at most 14 bytes", t.len()))?;
        Ok(NewText::Long(bi, t.to_string()))
    }

    /// `new_text` for the value of type 66 at `at`, whose text always goes to a block of characters.
    fn new_pointed(&self, text: &str, hex: bool, at: usize) -> Result<NewText> {
        let t = if text.contains('\n') { text.trim() } else { text };
        let cur = &self.d[at..at + 8];
        // earlier builds showed the bytes up to the next member: those after the reference stay as they are
        let set = |b: &[u8]| {
            ensure!(self.d.get(at..at + b.len()).is_some_and(|c| c[8..] == b[8..]), "{t:?}: 16 hex digits expected, the bytes after them are not the value's");
            // unedited: it goes through whatever it points at
            if &b[..8] == cur {
                return Ok(NewText::Same);
            }
            self.may_point(b)?;
            Ok(NewText::Bytes(b[..8].to_vec()))
        };
        if hex {
            let b = unhex(t.trim()).filter(|b| b.len() >= 8).with_context(|| format!("{t:?}: 16 hex digits expected (to write text, take hex=\"1\" away)"))?;
            return set(&b);
        }
        if self.pointed(cur).0.as_deref() == Some(t) {
            return Ok(NewText::Same);
        }
        // the reference as hex, as a patch made for an earlier build sets it, also with the bytes after it. The game's names
        // have at most 15 characters, so 16 hex digits are never taken as a name
        let after = |b: &[u8]| self.d.get(at..at + b.len()).is_some_and(|c| c[8..] == b[8..]);
        if let Some(b) = unhex(t).filter(|b| b.len() >= 8 && (after(b) || self.pointed(b).0.is_some())) {
            return set(&b);
        }
        if let Some(c) = t.chars().find(|&c| unshowable(c)) {
            bail!("{t:?}: a text can not hold the character U+{:04X}", c as u32);
        }
        // the block its characters are in now, else the first block of characters
        let own = (u32::from_le_bytes(cur[..4].try_into().unwrap()) & 0xF_FFFF) as usize;
        let own = Some(own).filter(|&i| self.blocks.get(i.wrapping_sub(1)).is_some_and(|b| b.0 == 0x10));
        let bi = own.or_else(|| self.blocks.iter().position(|b| b.0 == 0x10).map(|i| i + 1));
        let bi = bi.with_context(|| format!("{t:?}: this file has no block of characters to put a text in"))?;
        Ok(NewText::Long(bi, t.to_string()))
    }

    /// The text builds before this one gave a value of type 48 (one f64) or 50 (two floats), which in
    /// their XML, unedited, changes nothing.
    fn shown_before(&self, l: &Leaf) -> Option<String> {
        let b = self.d.get(l.at..l.at + 8).filter(|_| !self.be)?;
        let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        match l.ty {
            48 => Some(format!("{}", f64::from_le_bytes(b.try_into().unwrap()))),
            50 => Some(format!("{}, {}", f(0), f(4))),
            _ => None,
        }
    }
}

/// What a value of type 66 or 68 becomes (`Doc::new_pointed`, `Doc::new_text`).
enum NewText {
    Same,
    Bytes(Vec<u8>),
    /// text for the block of this number
    Long(usize, String),
}

/// `to_xml` without names, as earlier builds showed the entry: `level` as in `BEFORE`, 1 to 3.
pub fn to_xml_before(d: &[u8], virt: u64, level: u8) -> Result<Option<String>> {
    BEFORE.set(level);
    let xml = to_xml(d, virt, &Dict(&|_: u32| None));
    BEFORE.set(0);
    xml
}

/// The data of a PSIN entry or a PSO resource as XML; None when it is not of the kind decoded here.
pub fn to_xml(d: &[u8], virt: u64, dict: &Dict) -> Result<Option<String>> {
    let Some(doc) = Doc::parse(d, virt)? else { return Ok(None) };
    let Some((root, at, block)) = doc.root else { return Ok(None) };
    let mut out = Out { xml: Some((String::new(), dict)), leaves: Vec::new(), cost: 0, old: false, #[cfg(test)] seen: Vec::new(), arrays: None, maps: Vec::new(), keys: Vec::new(), links: 0, texts: 0, reads: HashMap::new() };
    let t = xml_name(dict, root);
    if let Some((x, _)) = &mut out.xml {
        let kind = if d.starts_with(b"PSIN") { "PSIN" } else { "PSO resource" };
        let rule = "values may be edited, items added to an array or a map (copy an <Item>, set n; mark it new=\"1\" to put it in where it is, not at the end) or taken out (<Item delete=\"1\">); references may not change";
        let _ = writeln!(x, "<?xml version=\"1.0\"?>\n<!-- {kind} data (vicerpf): {rule} -->");
        let _ = writeln!(x, "<{t} type=\"{t}\" block=\"{block}\">");
    }
    doc.walk_struct(root, at, 0, &mut out)?;
    let (mut x, _) = out.xml.unwrap();
    let _ = writeln!(x, "</{t}>");
    Ok(Some(x))
}

/// `d` with the values of `xml` (as `to_xml` wrote it, edited) put in, in place; also the items it adds
/// to arrays and maps (`grown`), which make a PSO resource's virtual block or a PSIN file longer.
pub fn apply(d: &[u8], virt: u64, xml: &str) -> Result<Vec<u8>> {
    // what is written has to read back: a text's hex may point many values at one long text, and earlier builds'
    // forms (below) put it in unchecked
    let back = |e: Vec<u8>| {
        if e != d {
            let virt = if virt > 0 { (virt + e.len() as u64).saturating_sub(d.len() as u64) } else { 0 };
            to_xml(&e, virt, &Dict(&|_| None)).context("the changed file would not read back")?;
        }
        Ok(e)
    };
    let now = apply_as(d, virt, xml).and_then(back);
    // XML of earlier builds, which showed more as hex (`BEFORE`)
    if now.is_err() && xml.contains("hex=\"1\"") {
        for b in [1, 2, 3] {
            BEFORE.set(b);
            let before = apply_as(d, virt, xml);
            BEFORE.set(0);
            if let Ok(e) = before.and_then(back) {
                return Ok(e);
            }
        }
    }
    now
}

fn apply_as(d: &[u8], virt: u64, xml: &str) -> Result<Vec<u8>> {
    let (out, v) = edited(d, virt, xml)?;
    if out.starts_with(b"PSIN") || v == virt {
        return Ok(out);
    }
    Ok(padded(&out, virt as usize, v as usize)?.0)
}

/// `d` with the edit `xml` in it, and its new virtual size: the items marked delete out, then the pairs marked new in one
/// at a time, then the new items, then the values. Nothing is padded yet (`padded`).
fn edited(d: &[u8], virt: u64, xml: &str) -> Result<(Vec<u8>, u64)> {
    if let Some((d, xml)) = removed(d, virt, xml)? {
        return edited(&d, virt, &xml);
    }
    if let Some((d, v, xml)) = paired(d, virt, xml)? {
        return edited(&d, v, &xml);
    }
    let x = roxmltree::Document::parse(xml).context("reading the XML")?;
    let g = grown(d, virt, &x)?;
    let (d, virt) = g.as_ref().map_or((d, virt), |(g, v)| (g.as_slice(), *v));
    let out = values(d, virt, &x)?;
    // a long text is put in after the rest (`lengthen`)
    let v = virt + (out.len() - d.len()) as u64;
    Ok((out, v))
}

/// The entry's own XML without names, and its arrays in that XML's order.
fn own_arrays(doc: &Doc) -> Result<(String, Vec<Option<Arr>>)> {
    own_all(doc).map(|(x, a, _)| (x, a))
}

/// `own_arrays`, and the entry's hash maps in that XML's order.
fn own_all(doc: &Doc) -> Result<(String, Vec<Option<Arr>>, Vec<Pairs>)> {
    let none = |_: u32| None;
    let dict = Dict(&none);
    let (t, at, _) = doc.root.context("this PSIN file is not of the kind whose data converts")?;
    let tn = xml_name(&dict, t);
    let mut out = Out { xml: Some((format!("<{tn} type=\"{tn}\">\n"), &dict)), leaves: Vec::new(), cost: 0, old: false, #[cfg(test)] seen: Vec::new(), arrays: Some(Vec::new()), maps: Vec::new(), keys: Vec::new(), links: 0, texts: 0, reads: HashMap::new() };
    doc.walk_struct(t, at, 0, &mut out)?;
    let (mut own, _) = out.xml.unwrap();
    own.push_str(&format!("</{tn}>\n"));
    Ok((own, out.arrays.unwrap(), out.maps))
}

/// `d` with the items `x` adds, each a copy of the array's last item of its shape (one with its map keys
/// first, or records of several items; values go in after), and its new virtual size; None for none. A
/// reference is a region and an offset in it, so the array moves, with its new items, to the end of a
/// copy of its region. In a PSO resource that copy is put at the end of the virtual block; the region's
/// record and the array's count and reference change, nothing else moves, and the physical block keeps
/// its length. In a PSIN file the block itself grows (`append_psin`). Added items are the last ones,
/// or those marked `<Item new="1">`, which go in where they are (a sorted table's place). Unmarked
/// ones go at the end, and the values then go in by place, so a flat item may still be added anywhere.
fn grown(d: &[u8], virt: u64, x: &roxmltree::Document) -> Result<Option<(Vec<u8>, u64)>> {
    if x.root_element().attribute("block").is_none() {
        return Ok(None);
    }
    let doc = Doc::parse(d, virt)?.context("this PSIN file is not of the kind whose data converts")?;
    let (own, arrays) = own_arrays(&doc)?;
    let own = roxmltree::Document::parse(&own).context("the entry's own XML")?;
    let index: HashMap<roxmltree::NodeId, usize> = own.descendants().filter(|n| n.has_attribute("n")).enumerate().map(|(i, n)| (n.id(), i)).collect();
    ensure!(index.len() == arrays.len(), "{} arrays in the XML, {} walked", index.len(), arrays.len());
    // a fixed array's count is checked with the rest of the shape (`same_shape`)
    let index: HashMap<_, _> = index.into_iter().filter(|&(_, i)| arrays[i].is_some()).collect();
    // the arrays whose elements an added item can take from several items: of references (`mixed`)
    let refs: HashMap<_, _> = index.iter().map(|(&n, &i)| (n, i)).filter(|&(_, i)| arrays[i].as_ref().is_some_and(|a| matches!((a.ty, a.el.ty), (82 | 92, 7)))).collect();
    // (the array's place in that order, the items added, the line of the XML, the place after the last array in its items)
    type Adds = Vec<(usize, Vec<Added>, u32, usize)>;
    fn adds(x: &roxmltree::Document, g: roxmltree::Node, o: roxmltree::Node, index: &HashMap<roxmltree::NodeId, usize>, refs: &HashMap<roxmltree::NodeId, usize>, out: &mut Adds) -> Result<()> {
        let (mut gk, ok): (Vec<_>, Vec<_>) = (g.children().filter(|n| n.is_element()).collect(), o.children().filter(|n| n.is_element()).collect());
        if let Some(&i) = index.get(&o.id()) {
            // text_pos_at reads the text from its start: only for an array that is reported, not for each one
            let line = |n: roxmltree::Node| x.text_pos_at(n.range().start).row;
            ensure!(gk.len() >= ok.len(), "<{}> (line {}) holds {} items, the entry's {}: items cannot be removed (move an entity away instead)", g.tag_name().name(), line(g), gk.len(), ok.len());
            let n = gk.len() - ok.len();
            if n > 0 {
                let marked: Vec<usize> = (0..gk.len()).filter(|&k| matches!(gk[k].attribute("new"), Some("1" | "true"))).collect();
                ensure!(marked.is_empty() || marked.len() == n, "<{}> (line {}) holds {n} items more than the entry, but {} are marked new=\"1\": mark each added item, or none when they are the last", g.tag_name().name(), line(g), marked.len());
                let new = if marked.is_empty() { (ok.len()..gk.len()).collect() } else { marked };
                let mut list = Vec::new();
                for &k in &new {
                    // one with the same keys in its hash maps first: a copied pair keeps its key
                    let copy = |keys: bool| {
                        let whole = (0..ok.len()).rev().find(|&j| like(gk[k], ok[j]) && (!keys || same_keys(gk[k], ok[j])));
                        whole.map(|j| (j, Vec::new())).or_else(|| mixed(gk[k], &ok, refs, keys))
                    };
                    let (src, mixed) = copy(true).or_else(|| copy(false)).with_context(|| format!("line {}: no item of the array has the shape of this one (its types and array sizes): copy one whole", line(gk[k])))?;
                    list.push(Added { place: k, src, mixed });
                }
                out.push((i, list, line(g), i + o.descendants().filter(|n| n.has_attribute("n")).count()));
                let mut k = 0;
                gk.retain(|_| (!new.contains(&k), k += 1).0);
            }
        }
        gk.into_iter().zip(ok).try_for_each(|(g, o)| adds(x, g, o, index, refs, out))
    }
    let mut added = Vec::new();
    adds(x, x.root_element(), own.root_element(), &index, &refs, &mut added)?;
    if added.is_empty() {
        return Ok(None);
    }
    // `Mixed` has places in the entry as it is, which an item added inside one of the array's items would move
    for (i, list, line, end) in &added {
        let inside = added.iter().find(|o| (i + 1..*end).contains(&o.0));
        if let Some(o) = inside.filter(|_| list.iter().any(|a| !a.mixed.is_empty())) {
            bail!("line {line}: an item added here has records of several items, and line {} adds one inside an item of the same array: add them one after the other, in two steps", o.2);
        }
    }
    // the last first: items added to an array come after the arrays before it in the XML's order
    added.sort_by(|a, b| b.0.cmp(&a.0));
    let (mut cur, mut v) = (d.to_vec(), virt as usize);
    for (i, list, line, _) in added {
        let doc = Doc::parse(&cur, v as u64)?.context("this PSIN file is not of the kind whose data converts")?;
        let arrays = own_arrays(&doc)?.1;
        let a = arrays.get(i).and_then(Option::as_ref).with_context(|| format!("line {line}: a fixed array cannot get items"))?;
        ensure!(a.count > 0, "line {line}: an empty array cannot get items yet (it has no item to copy)");
        (cur, v) = grow(&doc, &cur, v, a, &arrays, i, &list).with_context(|| format!("line {line}"))?;
    }
    if cur.starts_with(b"PSIN") {
        checksum(&mut cur);
    }
    Ok(Some((cur, v as u64)))
}

/// `d` with the first pair `xml` marks `<Item new="1" key="...">` in a hash map (117), and `xml` with that item where the
/// pair's slot puts it and no longer marked; None when it marks none. The pair's value is a copy of what the last pair of
/// its shape points at, and takes the item's values after, as any item does. The slot is the first free one of the key's
/// group (`key_hash`), or of the next group with room: so on every pair of the maps of 1.0.2.1 looked at (`the_games_hash_maps_keep_their_keys_in_place`), none of which is more than 7/8 full.
/// A map without room for it is made larger first (`rehashed`), and the item is then still marked.
fn paired(d: &[u8], virt: u64, xml: &str) -> Result<Option<(Vec<u8>, u64, String)>> {
    let x = roxmltree::Document::parse(xml).context("reading the XML")?;
    let marked = |n: &roxmltree::Node| n.has_attribute("key") && matches!(n.attribute("new"), Some("1" | "true"));
    let Some(item) = x.descendants().find(marked) else { return Ok(None) };
    let line = x.text_pos_at(item.range().start).row;
    let doc = Doc::parse(d, virt)?.context("this PSIN file is not of the kind whose data converts")?;
    let (own, _, maps) = own_all(&doc)?;
    let own = roxmltree::Document::parse(&own).context("the entry's own XML")?;
    // the same map in the entry's own XML: the place of each of its parents among the items not added
    let kids = |n: roxmltree::Node<'_, '_>| n.children().filter(|c| c.is_element() && !matches!(c.attribute("new"), Some("1" | "true"))).map(|c| c.id()).collect::<Vec<_>>();
    let map = item.parent_element().context("a pair outside a map")?;
    let mut path = Vec::new();
    let mut n = map;
    while let Some(p) = n.parent_element() {
        path.push(kids(p).iter().position(|&c| c == n.id()).with_context(|| format!("line {line}: a map in an item that is itself added cannot get pairs"))?);
        n = p;
    }
    let mut o = own.root_element();
    for k in path.into_iter().rev() {
        o = o.children().filter(|c| c.is_element()).nth(k).with_context(|| format!("line {line}: the entry has no such map"))?;
    }
    let is_map = |n: &roxmltree::Node| n.children().find(|c| c.is_element()).is_some_and(|c| c.has_attribute("key"));
    let i = own.descendants().filter(is_map).position(|n| n.id() == o.id()).with_context(|| format!("line {line}: not a hash map of the entry (an empty one cannot get pairs yet)"))?;
    let m = maps.get(i).context("a hash map that was not walked")?;
    // what its value is copied from: the last pair of its shape
    let from = o.children().filter(|c| c.is_element()).collect::<Vec<_>>().into_iter().rposition(|p| like(item, p)).with_context(|| format!("line {line}: no pair of the map has the shape of this one (its types and array sizes): copy one whole"))?;
    let text = item.attribute("key").unwrap();
    ensure!(!doc.be, "line {line}: a map of the older form cannot get pairs");
    // another map on the same table would lose its pairs, or have more than it counts
    let table = |m: &Pairs| Ok::<_, anyhow::Error>(doc.ref_at(m.at + 8)? << 8);
    let mine = table(m)?;
    for o in maps.iter().filter(|o| o.at != m.at) {
        ensure!(table(o)? != mine, "line {line}: another map of the entry has the same table, so this one cannot get pairs");
    }
    let src = m.slots[from];
    let (klen, pair, voff) = (m.klen, m.pair, m.voff);
    let key = doc.parse_key(text, &Leaf { at: src, ty: m.key.ty, len: klen, extra: m.key.extra }).with_context(|| format!("line {line}: the key"))?;
    ensure!(!m.slots.iter().any(|&s| d[s..s + klen] == key[..]), "line {line}: the map has the key {text} already");
    // after the key's checks: the larger map has its items in another order, so later lines are not the file's
    if (m.slots.len() + 1) * 8 > doc.num(m.at, 4)? as usize * 16 * 7 {
        return rehashed(&doc, d, virt as usize, m, xml, &kids(map).into_iter().map(|n| x.get_node(n).unwrap().range()).collect::<Vec<_>>()).with_context(|| format!("line {line}: making the map larger")).map(Some);
    }

    let mut new = d[src..src + pair].to_vec();
    new[..klen].copy_from_slice(&key);
    new[klen..voff].fill(0);
    let mut copies = Copies { doc: &doc, regions: std::collections::BTreeMap::new(), mixed: HashMap::new() };
    copies.value(&m.value, &m.mems, src + voff, &mut new[voff..], 0)?;
    let (mut cur, v) = copies.put_in(d, virt as usize)?;
    let after = Doc::parse(&cur, v as u64)?.context("this PSIN file is not of the kind whose data converts")?;
    let m = own_all(&after)?.2.into_iter().nth(i).context("the map, after its pair's value went in")?;
    let groups = after.num(m.at, 4)? as usize;
    ensure!(groups.is_power_of_two(), "line {line}: a map of {groups} groups cannot get pairs");
    let (_, table, _) = after.reference(after.ref_at(m.at + 8)?)?.context("a map without its groups")?;
    let count = after.num(m.at + 4, 4)? as u32;
    let mut k = [0u8; 8];
    k[..klen].copy_from_slice(&key);
    let h = key_hash(m.key.ty, u64::from_le_bytes(k));
    let (g, free) = (0..groups)
        .map(|i| table + (((h >> 7) as usize).wrapping_add(i) & (groups - 1)) * (16 + 16 * pair))
        .find_map(|g| (0..16).find(|&k| cur[g + k] == 0x80).map(|k| (g, k)))
        .context("a map without a free slot")?;
    let slot = g + 16 + free * pair;
    cur[g + free] = (h & 0x7F) as u8;
    cur[slot..slot + pair].copy_from_slice(&new);
    cur[m.at + 4..m.at + 8].copy_from_slice(&(count + 1).to_le_bytes());
    if cur.starts_with(b"PSIN") {
        checksum(&mut cur);
    }
    // the item goes before the pair of the next slot, or after the last one
    let place = m.slots.iter().filter(|&&s| s < slot).count();
    let there = kids(map);
    let at = match there.get(place) {
        Some(&n) => x.get_node(n).unwrap().range().start,
        None => x.get_node(*there.last().context("a map without pairs")?).unwrap().range().end,
    };
    let r = item.range();
    let new = item.attribute_node("new").unwrap().range();
    let text = format!("{}{}", &xml[r.start..new.start], &xml[new.end..r.end]);
    let mut out = xml.to_string();
    if at >= r.end {
        out.insert_str(at, &text);
        out.replace_range(r, "");
    } else {
        out.replace_range(r, "");
        out.insert_str(at, &text);
    }
    Ok(Some((cur, v as u64, out)))
}

/// `d` with the hash map `m` in a table of twice the groups at the end of its block, each pair where its key puts it
/// there, and `xml` with the map's items (`items`: where each old one is in it) in that order. A pair's bytes stay as they
/// are: a reference is a block and a place in it. The old table is left as an empty one.
fn rehashed(doc: &Doc, d: &[u8], virt: usize, m: &Pairs, xml: &str, items: &[std::ops::Range<usize>]) -> Result<(Vec<u8>, u64, String)> {
    let groups = doc.num(m.at, 4)? as usize;
    ensure!(groups.is_power_of_two(), "a map of {groups} groups cannot get pairs");
    ensure!(items.len() == m.slots.len(), "{} items in the XML, {} pairs in the map", items.len(), m.slots.len());
    let refr = doc.ref_at(m.at + 8)?;
    let (_, old, _) = doc.reference(refr)?.context("a map without its groups")?;
    let step = 16 + 16 * m.pair;
    let empty = |groups: usize| {
        let mut t = vec![0u8; groups * step];
        t.chunks_mut(step).for_each(|g| g[..16].fill(0x80));
        t
    };
    let mut table = empty(groups * 2);
    let mut at = Vec::new();
    for (i, &s) in m.slots.iter().enumerate() {
        let mut k = [0u8; 8];
        k[..m.klen].copy_from_slice(&d[s..s + m.klen]);
        let h = key_hash(m.key.ty, u64::from_le_bytes(k));
        let (g, free) = (0..groups * 2)
            .map(|i| ((h >> 7) as usize).wrapping_add(i) & (groups * 2 - 1))
            .find_map(|g| (0..16).find(|&k| table[g * step + k] == 0x80).map(|k| (g * step, k)))
            .context("a map without a free slot")?;
        table[g + free] = (h & 0x7F) as u8;
        let slot = g + 16 + free * m.pair;
        table[slot..slot + m.pair].copy_from_slice(&d[s..s + m.pair]);
        at.push((slot, i));
    }
    at.sort_unstable();
    let mut cur = d.to_vec();
    cur.get_mut(old..old + groups * step).context("a map's groups are past the end")?.copy_from_slice(&empty(groups));
    let bi = (refr & 0xF_FFFF) as usize;
    // the game reads a group's control bytes 16 at a time
    let unit = (1..=16).map(|k| k * doc.unit(bi)).find(|u| u % 16 == 0).unwrap();
    let (mut out, nv, start, (from, by)) = append(doc, &cur, virt, bi, &table, unit)?;
    let h = if m.at >= from { m.at + by } else { m.at };
    out[h..h + 4].copy_from_slice(&(groups as u32 * 2).to_le_bytes());
    out[h + 8..h + 16].copy_from_slice(&((refr & 0xFF00_0000_0000_0000) | (start as u64) << 20 | bi as u64).to_le_bytes());
    if out.starts_with(b"PSIN") {
        checksum(&mut out);
    }
    let (mut text, mut end) = (String::with_capacity(xml.len()), 0);
    for (r, &(_, i)) in items.iter().zip(&at) {
        text.push_str(&xml[end..r.start]);
        text.push_str(&xml[items[i].clone()]);
        end = r.end;
    }
    text.push_str(&xml[end..]);
    Ok((out, nv as u64, text))
}

/// `d` without the items `xml` marks `<Item delete="1">`, and `xml` without them; None when it marks
/// none. The array's later items move down in its own region and its count goes down, so nothing else
/// moves and the virtual size stays. A value that points at items by their number (a parent index) is
/// not renumbered.
fn removed(d: &[u8], virt: u64, xml: &str) -> Result<Option<(Vec<u8>, String)>> {
    let x = roxmltree::Document::parse(xml).context("reading the XML")?;
    let marked = |n: &roxmltree::Node| matches!(n.attribute("delete"), Some("1" | "true"));
    if !x.descendants().any(|n| marked(&n)) {
        return Ok(None);
    }
    let doc = Doc::parse(d, virt)?.context("this PSIN file is not of the kind whose data converts")?;
    let (own_xml, arrays) = own_arrays(&doc)?;
    let own = roxmltree::Document::parse(&own_xml).context("the entry's own XML")?;
    let index: HashMap<roxmltree::NodeId, usize> = own.descendants().filter(|n| n.has_attribute("n")).enumerate().map(|(i, n)| (n.id(), i)).collect();
    ensure!(index.len() == arrays.len(), "{} arrays in the XML, {} walked", index.len(), arrays.len());
    // (the array's place in that order, the numbers of its items taken out, where it is in the XML) for each array the
    // walk comes to, and the XML's edits: each item's text cut, each array's n set to what it keeps; the same edits of
    // the entry's own XML
    type Cuts = Vec<(std::ops::Range<usize>, String)>;
    let (mut gone, mut cut, mut own_cut) = (Vec::new(), Cuts::new(), Cuts::new());
    fn walk(x: &roxmltree::Document, g: roxmltree::Node, o: roxmltree::Node, index: &HashMap<roxmltree::NodeId, usize>, gone: &mut Vec<(usize, Vec<usize>, usize)>, cut: &mut Cuts, own_cut: &mut Cuts) -> Result<()> {
        let (mut gk, ok): (Vec<_>, Vec<_>) = (g.children().filter(|n| n.is_element()).collect(), o.children().filter(|n| n.is_element()).collect());
        let n_items = gk.len();
        // the items and pairs new="1" adds are not in the old array or hash map: the rest pair up with its own
        let old = |n: &roxmltree::Node| !matches!(n.attribute("new"), Some("1" | "true"));
        if gk.len() != ok.len() && gk.iter().filter(|n| old(n)).count() == ok.len() {
            gk.retain(old);
        }
        let line = |n: roxmltree::Node| x.text_pos_at(n.range().start).row;
        let mut here = Vec::new();
        for (k, c) in gk.iter().enumerate() {
            if matches!(c.attribute("delete"), Some("1" | "true")) {
                ensure!(index.contains_key(&o.id()), "line {}: only an item of an array can be deleted", line(*c));
                ensure!(k < ok.len(), "line {}: an item added in this XML cannot also be deleted", line(*c));
                here.push(k);
                cut.push((c.range(), String::new()));
                own_cut.push((ok[k].range(), String::new()));
            }
        }
        if let Some(&i) = index.get(&o.id()) {
            gone.push((i, here.clone(), g.range().start));
        }
        if !here.is_empty() {
            let n = g.attribute_node("n").context("an array without n")?.range_value();
            cut.push((n, (n_items - here.len()).to_string()));
            own_cut.push((o.attribute_node("n").context("an array without n")?.range_value(), (ok.len() - here.len()).to_string()));
        }
        gk.into_iter().zip(ok).enumerate().filter(|(k, _)| !here.contains(k)).try_for_each(|(_, (g, o))| walk(x, g, o, index, gone, cut, own_cut))
    }
    walk(&x, x.root_element(), own.root_element(), &index, &mut gone, &mut cut, &mut own_cut)?;
    let line = |at: usize| x.text_pos_at(at).row;
    // a mark the walk did not come to would still be there the next time round
    for n in x.descendants().filter(marked) {
        let r = n.range();
        ensure!(n != x.root_element(), "line {}: the root cannot be deleted, only an item of an array", line(r.start));
        ensure!(cut.iter().any(|(c, _)| c.start <= r.start && r.end <= c.end), "line {}: an item added in this XML has nothing to delete: leave the item out", line(r.start));
    }
    // where an array's items start and end in `d`
    let span = |a: &Arr| -> Result<std::ops::Range<usize>> {
        let (bi, off) = ((a.refr & 0xF_FFFF) as usize, (a.refr >> 20 & 0xF_FFFF_FFFF) as usize);
        let base = doc.blocks.get(bi.wrapping_sub(1)).context("an array's region is not in the resource")?.1 + off;
        Ok(base..base + a.count * a.stride)
    };
    // arrays may share their items: what one loses moves in the other too, so both have to lose the same
    let spans = gone.iter().filter_map(|(i, ks, p)| arrays[*i].as_ref().filter(|a| a.count > 0).map(|a| Ok((span(a)?, a.stride, ks, *p)))).collect::<Result<Vec<_>>>()?;
    for (r, stride, ks, p) in spans.iter().filter(|s| !s.2.is_empty()) {
        for (r2, stride2, ks2, _) in spans.iter().filter(|s| s.0.start < r.end && r.start < s.0.end) {
            ensure!((r, stride) == (r2, stride2), "line {}: this array shares some of its items with another one of the file, not all: none can be deleted", line(*p));
            ensure!(ks == ks2, "line {}: this array shares its items with another one of the file: delete the same items in both", line(*p));
        }
    }
    let mut out = d.to_vec();
    let (mut headers, mut moved) = (HashSet::new(), HashSet::new());
    // the inner arrays first: an outer one moves their headers
    for (i, ks, p) in gone.iter().rev().filter(|g| !g.1.is_empty()) {
        let a = arrays[*i].as_ref().with_context(|| format!("line {}: a fixed array cannot lose items", line(*p)))?;
        if !headers.insert(a.at) {
            continue;
        }
        let base = span(a)?.start;
        // items two arrays share move once
        if moved.insert(base) {
            let keep: Vec<u8> = (0..a.count).filter(|k| !ks.contains(k)).flat_map(|k| out[base + k * a.stride..base + (k + 1) * a.stride].to_vec()).collect();
            out[base..base + keep.len()].copy_from_slice(&keep);
            // the freed tail is zeroed; the capacity after the count stays as it was
            out[base + keep.len()..base + a.count * a.stride].fill(0);
        }
        let n = a.count - ks.len();
        match a.ty {
            82 => out[a.at + 8..a.at + 10].copy_from_slice(&(n as u16).to_le_bytes()),
            113 => out[a.at + 16..a.at + 18].copy_from_slice(&(n as u16).to_le_bytes()),
            _ => out[a.at..a.at + 4].copy_from_slice(&(n as u32).to_le_bytes()),
        }
    }
    if out.starts_with(b"PSIN") {
        checksum(&mut out);
    }
    let without = |xml: &str, mut cut: Cuts| {
        cut.sort_by_key(|r| std::cmp::Reverse(r.0.start));
        let mut xml = xml.to_string();
        for (r, t) in cut {
            xml.replace_range(r, &t);
        }
        xml
    };
    // a reference to an item that moved shows another one now: the file has to read as its own XML without the items
    let want = without(&own_xml, own_cut);
    let got = own_arrays(&Doc::parse(&out, virt)?.context("the file does not read after the delete")?)?.0;
    let (want, got) = (roxmltree::Document::parse(&want)?, roxmltree::Document::parse(&got)?);
    if let Some(n) = differs(want.root_element(), got.root_element()) {
        bail!("something else in the file points at an item that is deleted here, or at one after it, and would show other values (<{}>): these items cannot be deleted", n.tag_name().name());
    }
    Ok(Some((out, without(xml, cut))))
}

/// The first element of `a` that is not the same in `b`: its name, attributes, text or number of elements.
fn differs<'a>(a: roxmltree::Node<'a, 'a>, b: roxmltree::Node) -> Option<roxmltree::Node<'a, 'a>> {
    let elements = |n: roxmltree::Node| n.children().filter(|c| c.is_element()).count();
    let attributes = |n: roxmltree::Node| n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect::<Vec<_>>();
    let text = |n: roxmltree::Node| n.text().unwrap_or("").trim().to_string();
    if a.tag_name() != b.tag_name() || attributes(a) != attributes(b) || text(a) != text(b) || elements(a) != elements(b) {
        return Some(a);
    }
    a.children().filter(|c| c.is_element()).zip(b.children().filter(|c| c.is_element())).find_map(|(a, b)| differs(a, b))
}

/// An item `grown` adds to an array: its place among the items after, and the item it copies. `mixed` has the arrays of that
/// item, by their place in `own_arrays`, whose elements are copied from other ones: from which array, and which of its.
struct Added {
    place: usize,
    src: usize,
    mixed: Mixed,
}

type Mixed = Vec<(usize, Vec<(usize, usize)>)>;

/// The item of `own` that `given` can be a copy of when each of its lists of references (`refs`: their places in `own_arrays`)
/// may take its elements from any of `own`'s items, as no item has just this set of types. None when an element is like none
/// of theirs, or the rest differs. With `keys` the pairs of its hash maps must have the same keys too.
fn mixed(given: roxmltree::Node, own: &[roxmltree::Node], refs: &HashMap<roxmltree::NodeId, usize>, keys: bool) -> Option<(usize, Mixed)> {
    let elements = |n: roxmltree::Node| n.children().filter(|c| c.is_element()).count();
    // each list that is not like `o`'s own: where it is in the item, and its place in `own_arrays`
    fn lists<'a, 'i>(g: roxmltree::Node<'a, 'i>, o: roxmltree::Node, refs: &HashMap<roxmltree::NodeId, usize>, keys: bool, path: &mut Vec<usize>, out: &mut Vec<(roxmltree::Node<'a, 'i>, Vec<usize>, usize)>) -> bool {
        if like(g, o) && (!keys || same_keys(g, o)) {
            return true;
        }
        let kids = |n: roxmltree::Node| n.children().filter(|c| c.is_element()).count();
        if !alike(g, o) || g.attribute("null") != o.attribute("null") || keys && !same_key(g, o) {
            return false;
        }
        if let Some(&i) = refs.get(&o.id()) {
            out.push((g, path.clone(), i));
            return kids(g) > 0 && kids(o) > 0 && g.children().filter(|c| c.is_element()).all(|c| c.has_attribute("type"));
        }
        g.attribute("n") == o.attribute("n")
            && kids(g) == kids(o)
            && g.children().filter(|c| c.is_element()).zip(o.children().filter(|c| c.is_element())).enumerate().all(|(k, (g, o))| {
                path.push(k);
                let ok = lists(g, o, refs, keys, path, out);
                path.pop();
                ok
            })
    }
    let (src, found) = (0..own.len()).rev().find_map(|j| {
        let mut out = Vec::new();
        lists(given, own[j], refs, keys, &mut Vec::new(), &mut out).then_some((j, out))
    })?;
    let mut all = Mixed::new();
    for (g, path, i) in found {
        // the same list of every item
        let peers: Vec<(roxmltree::Node, usize)> = own
            .iter()
            .filter_map(|&o| {
                let (mut a, mut b) = (own[src], o);
                for &k in &path {
                    (elements(a) == elements(b) && alike(a, b)).then_some(())?;
                    a = a.children().filter(|c| c.is_element()).nth(k)?;
                    b = b.children().filter(|c| c.is_element()).nth(k)?;
                }
                Some((b, *refs.get(&b.id()).filter(|_| alike(a, b))?))
            })
            .collect();
        let from = |c: roxmltree::Node| peers.iter().rev().find_map(|&(p, at)| p.children().filter(|k| k.is_element()).position(|k| like(c, k) && (!keys || same_keys(c, k))).map(|k| (at, k)));
        all.push((i, g.children().filter(|c| c.is_element()).map(from).collect::<Option<_>>()?));
    }
    Some((src, all))
}

/// `d` (`virt` bytes of virtual block) with copies of items of `a` (array `i` of `own_arrays`) put in
/// where `adds` says. What a copy points at is copied too (`Copies`), so a new item shares nothing with
/// the one it copies and its values can change apart.
fn grow(doc: &Doc, d: &[u8], virt: usize, a: &Arr, arrays: &[Option<Arr>], i: usize, adds: &[Added]) -> Result<(Vec<u8>, usize)> {
    let refd = |r: u64| ((r & 0xF_FFFF) as usize, (r >> 20 & 0xF_FFFF_FFFF) as usize);
    let (bi, off) = refd(a.refr);
    let &(_, at, _) = doc.blocks.get(bi.wrapping_sub(1)).context("an array's region is not in the resource")?;
    let base = at + off;
    ensure!(base + a.count * a.stride <= d.len(), "array past the end");
    let mut copies = Copies { doc, regions: std::collections::BTreeMap::new(), mixed: HashMap::new() };
    let mut new = Vec::new();
    for &Added { src: k, ref mixed, .. } in adds {
        copies.mixed.clear();
        for (to, from) in mixed {
            let list = |i: usize| arrays.get(i).and_then(Option::as_ref).filter(|a| matches!((a.ty, a.el.ty), (82 | 92, 7))).context("only a list of references can have elements of other items");
            let mut places = Vec::new();
            for &(i, k) in from {
                let l = list(i)?;
                let (_, p, _) = doc.reference(l.refr)?.context("an array's region is not in the resource")?;
                ensure!(k < l.count && p + l.count * l.stride <= d.len(), "array past the end");
                places.push(p + k * l.stride);
            }
            copies.mixed.insert(list(*to)?.at, places);
        }
        let mut item = d[base + k * a.stride..base + (k + 1) * a.stride].to_vec();
        copies.value(&a.el, &[], base + k * a.stride, &mut item, 0)?;
        new.push(item);
    }
    let (cur, v) = copies.put_in(d, virt)?;
    let doc2 = Doc::parse(&cur, v as u64)?.context("this PSIN file is not of the kind whose data converts")?;
    let a2 = own_arrays(&doc2)?.1.into_iter().nth(i).flatten().context("the array, after its items' copies went in")?;
    ensure!(a2.count == a.count && a2.stride == a.stride, "the array changed while its items' copies went in");
    let (bi, off) = refd(a2.refr);
    let &(_, at, _) = doc2.blocks.get(bi.wrapping_sub(1)).context("an array's region is not in the resource")?;
    let old = &cur[at + off..at + off + a2.count * a2.stride];
    let (mut items, mut o, mut n) = (Vec::with_capacity(old.len() + new.len() * a.stride), 0, 0);
    for p in 0..a2.count + new.len() {
        if adds.get(n).is_some_and(|x| x.place == p) {
            items.extend_from_slice(&new[n]);
            n += 1;
        } else {
            items.extend_from_slice(&old[o * a.stride..(o + 1) * a.stride]);
            o += 1;
        }
    }
    place(&doc2, &cur, v, &a2, &items)
}

/// What is wrong with a schema (of a damaged file) that puts a member where its struct has no bytes.
const PAST: &str = "a member past the end of its struct";

/// Copies of what new items point at: structs, arrays and maps, and what they point at in turn. Each
/// region's copies go at its end in one `append`, which puts them at its length rounded up to `Doc::unit`.
struct Copies<'a> {
    doc: &'a Doc<'a>,
    regions: std::collections::BTreeMap<usize, Vec<u8>>,
    /// for an array of the item, by where its count and reference are: where each element of its copy is, in place of its own
    mixed: HashMap<usize, Vec<usize>>,
}

impl Copies<'_> {
    /// `d` (`virt` bytes of virtual block) with every region's copies at its end, and its new virtual size.
    fn put_in(self, d: &[u8], virt: usize) -> Result<(Vec<u8>, usize)> {
        let (mut cur, mut v) = (d.to_vec(), virt);
        for (bi, b) in self.regions {
            let doc = Doc::parse(&cur, v as u64)?.context("this PSIN file is not of the kind whose data converts")?;
            let want = doc.blocks.get(bi.wrapping_sub(1)).context("a region not in the resource")?.2.next_multiple_of(doc.unit(bi));
            let (c, nv, start, _) = append(&doc, &cur, v, bi, &b, doc.unit(bi))?;
            ensure!(start == want, "the copies went in at 0x{start:x} of region {bi}, not 0x{want:x}");
            (cur, v) = (c, nv);
        }
        Ok((cur, v))
    }

    /// `out`, which starts as the bytes of the value `m` at `at` (too few of them in a damaged file), pointed at copies of what it points at.
    fn value(&mut self, m: &Member, mems: &[Member], at: usize, out: &mut [u8], depth: usize) -> Result<()> {
        ensure!(depth < 64, "PSIN nested too deep");
        let doc = self.doc;
        match m.ty {
            5 if doc.structs.contains_key(&m.extra) => self.fields(m.extra, at, out, depth)?,
            7 => {
                let r = doc.ref_at(at)?;
                // a reference to bytes of no struct in the schema stays shared: they are hex, which only `values` edits, in place
                if let Some((t, p, _)) = doc.reference(r)? {
                    if let Some(size) = doc.structs.get(&t).map(|s| s.0 as usize) {
                        ensure!(p + size <= doc.d.len(), "struct past the end");
                        let mut b = doc.d[p..p + size].to_vec();
                        self.fields(t, p, &mut b, depth)?;
                        let at = self.put(r, b)?.to_le_bytes();
                        out.get_mut(..8).context(PAST)?.copy_from_slice(&at);
                    }
                }
            }
            80 => {
                let e = mems.get(m.refi as usize).filter(|e| e.name == 0x100).copied();
                if let Some((e, stride)) = e.and_then(|e| doc.stride(&e).map(|s| (e, s))) {
                    for k in 0..m.extra as usize {
                        self.value(&e, mems, at + k * stride, out.get_mut(k * stride..(k + 1) * stride).context(PAST)?, depth + 1)?;
                    }
                }
            }
            82 | 92 | 113 => {
                // where walk_value reads the count and the reference
                let (count, ro) = match m.ty {
                    82 => (doc.num(at + 8, 2)? as usize, 0),
                    92 => (doc.num(at, 4)? as usize, 8),
                    _ => (doc.num(at + 16, 2)? as usize, 8),
                };
                let r = doc.ref_at(at + ro)?;
                let Some((bt, p, _)) = doc.reference(r)? else { return Ok(()) };
                if count == 0 {
                    return Ok(());
                }
                let e = if m.ty == 113 { Some(Member { name: 0x100, off: 0, ty: 5, refi: 0, extra: bt }) } else { mems.get(m.refi as usize).filter(|e| e.name == 0x100).copied() };
                // shortcut: an array of items of no known size is hex in the XML (convert shows the reference), so the copy shares it; copy it once its items decode
                let Some((e, stride)) = e.and_then(|e| doc.stride(&e).map(|s| (e, s))) else { return Ok(()) };
                ensure!(p + count * stride <= doc.d.len(), "array past the end");
                let other = self.mixed.get(&at).cloned();
                if let Some(n) = other.as_ref().map(Vec::len) {
                    // the count, and the room after it (`place`)
                    if m.ty == 82 {
                        let n = u16::try_from(n).context("an array of this kind holds at most 65,535 items")?.to_le_bytes();
                        out.get_mut(8..12).context(PAST)?.copy_from_slice(&[n, n].concat());
                    } else {
                        let n = (n as u32).to_le_bytes();
                        out.get_mut(..8).context(PAST)?.copy_from_slice(&[n, n].concat());
                    }
                }
                let places = other.unwrap_or_else(|| (0..count).map(|k| p + k * stride).collect());
                let mut b = Vec::with_capacity(places.len() * stride);
                for p in places {
                    let mut item = doc.d.get(p..p + stride).context("array past the end")?.to_vec();
                    self.value(&e, mems, p, &mut item, depth + 1)?;
                    b.extend_from_slice(&item);
                }
                let at = self.put(r, b)?.to_le_bytes();
                out.get_mut(ro..ro + 8).context(PAST)?.copy_from_slice(&at);
            }
            117 => {
                let r = doc.ref_at(at + 8)?;
                if r << 8 == 0 {
                    return Ok(());
                }
                // the whole table as it is, so every key keeps its slot; only what the values point at moves
                let h = doc.hash_map(m, mems, at)?.context("an item that holds a hash map (type 117) that does not decode cannot be copied")?;
                let (_, p, _) = doc.reference(r)?.context("a map without its groups")?;
                // `hash_map` checked that the groups are in the block
                let mut b = doc.d[p..p + doc.num(at, 4)? as usize * (16 + 16 * h.pair)].to_vec();
                for s in h.slots {
                    let v = s + h.voff;
                    self.value(&h.value, mems, v, &mut b[v - p..s + h.pair - p], depth + 1)?;
                }
                let at = self.put(r, b)?.to_le_bytes();
                out.get_mut(8..16).context(PAST)?.copy_from_slice(&at);
            }
            _ => {}
        }
        Ok(())
    }

    fn fields(&mut self, t: u32, at: usize, out: &mut [u8], depth: usize) -> Result<()> {
        let doc = self.doc;
        let (_, mems) = doc.structs.get(&t).context("struct not in the schema")?;
        for m in mems.iter().filter(|m| m.name != 0x100) {
            let o = m.off as usize;
            self.value(m, mems, at + o, out.get_mut(o..).context(PAST)?, depth + 1)?;
        }
        Ok(())
    }

    /// The reference `r` as it is to `b`, a copy put at the end of its region.
    fn put(&mut self, r: u64, b: Vec<u8>) -> Result<u64> {
        let bi = (r & 0xF_FFFF) as usize;
        let len = self.doc.blocks.get(bi.wrapping_sub(1)).context("a region not in the resource")?.2;
        let u = self.doc.unit(bi);
        let buf = self.regions.entry(bi).or_default();
        buf.resize(buf.len().next_multiple_of(u), 0);
        let off = len.next_multiple_of(u) + buf.len();
        buf.extend_from_slice(&b);
        Ok((r & 0xFF00_0000_0000_0000) | (off as u64) << 20 | bi as u64)
    }
}

/// `d` with `items` as the elements of the array `a`, in a copy of its region (`append`).
fn place(doc: &Doc, d: &[u8], virt: usize, a: &Arr, items: &[u8]) -> Result<(Vec<u8>, usize)> {
    let count = items.len() / a.stride;
    ensure!(a.ty == 92 || count <= 0xFFFF, "an array of this kind holds at most 65,535 items");
    let bi = (a.refr & 0xF_FFFF) as usize;
    let (mut out, nv, moved_to, (from, by)) = append(doc, d, virt, bi, items, doc.unit(bi))?;
    let h = if a.at >= from { a.at + by } else { a.at };
    let r = (a.refr & 0xFF00_0000_0000_0000) | (moved_to as u64) << 20 | bi as u64;
    // the walk reads the count, not the capacity after it: a damaged file may end before it
    ensure!(h + match a.ty { 82 => 12, 113 => 20, _ => 16 } <= out.len(), "an array's header is past the end");
    if a.ty == 82 {
        out[h..h + 8].copy_from_slice(&r.to_le_bytes());
        out[h + 8..h + 10].copy_from_slice(&(count as u16).to_le_bytes());
        out[h + 10..h + 12].copy_from_slice(&(count as u16).to_le_bytes());
    } else if a.ty == 113 {
        // { u8 1, 7 bytes, u64 reference, u16 count, u16 capacity } (0x14407CAF0)
        out[h + 8..h + 16].copy_from_slice(&r.to_le_bytes());
        out[h + 16..h + 18].copy_from_slice(&(count as u16).to_le_bytes());
        out[h + 18..h + 20].copy_from_slice(&(count as u16).to_le_bytes());
    } else {
        out[h..h + 4].copy_from_slice(&(count as u32).to_le_bytes());
        out[h + 4..h + 8].copy_from_slice(&(count as u32).to_le_bytes());
        out[h + 8..h + 16].copy_from_slice(&r.to_le_bytes());
    }
    Ok((out, nv))
}

/// `d` with region `bi` copied to the end of the virtual block and `extra` after it (at a multiple of
/// `unit` from the region's start): the bytes, the new virtual size, where `extra` starts in the region,
/// and from where the old bytes moved and by how much. The block is padded for the game's memory once, after the
/// whole edit (`padded`). A PSIN file: `append_psin`.
fn append(doc: &Doc, d: &[u8], virt: usize, bi: usize, extra: &[u8], unit: usize) -> Result<(Vec<u8>, usize, usize, (usize, usize))> {
    if d.starts_with(b"PSIN") {
        return append_psin(doc, d, bi, extra, unit);
    }
    let &(_, at, len) = doc.blocks.get(bi.wrapping_sub(1)).context("a region not in the resource")?;
    let mut region = d[at..at + len].to_vec();
    // whole structures: the game steps through a region one structure at a time (0x144E95360), so a copy
    // put 16 bytes on, as before 0.9.7, was never constructed (V49: an added archetype's vtable stayed null)
    region.resize(len.next_multiple_of(unit), 0);
    let start = region.len();
    region.extend_from_slice(extra);
    ensure!(region.len() <= u32::MAX as usize, "a region would pass 4 GiB");
    let nv = (virt + region.len()).next_multiple_of(16);
    ensure!(nv <= 0x1000_0000, "the virtual block would pass 256 MiB, the most its pointers reach");
    let mut out = Vec::with_capacity(d.len() + nv - virt);
    out.extend_from_slice(&d[..virt]);
    out.extend_from_slice(&region);
    out.resize(nv, 0);
    out.extend_from_slice(&d[virt..]);
    let tab = match u64::from_le_bytes(rd(d, 0x38)?) {
        p @ 0x5000_0000..0x6000_0000 => (p - 0x5000_0000) as usize,
        p => (p - 0x6000_0000) as usize + virt,
    };
    let rec = tab + 16 * (bi - 1);
    let rec = if rec >= virt { rec - virt + nv } else { rec };
    out[rec + 4..rec + 8].copy_from_slice(&(region.len() as u32).to_le_bytes());
    out[rec + 8..rec + 16].copy_from_slice(&(0x5000_0000 + virt as u64).to_le_bytes());
    // the used size: a nonzero one would free what lies past it, the moved region among it (docs/FORMAT.md)
    out[0x4E..0x50].fill(0);
    Ok((out, nv, start, (virt, nv - virt)))
}

/// The PSO resource `d` after an edit that took its virtual block from `orig` to `virt` bytes, padded so that each
/// region put in is whole in one memory block, with no more of those than before (docs/FORMAT.md, Memory map): the
/// bytes and the new virtual size. The regions put in are the ones the table says start after the old end; all that
/// `append` adds, nested structs, arrays, maps and long texts too, is in one. The zeros go after the last of them, so none
/// moves and every pointer into the block stays right; one into the physical block counts from that block's own start.
fn padded(d: &[u8], orig: usize, virt: usize) -> Result<(Vec<u8>, usize)> {
    let doc = Doc::parse(d, virt as u64)?.context("not a PSO resource")?;
    let pieces: Vec<_> = doc.blocks.iter().filter(|b| (orig..virt).contains(&b.1)).map(|b| (b.1, b.1 + b.2)).collect();
    let nv = vicerpf_core::write::grown(orig, virt, &pieces);
    ensure!(nv <= 0x1000_0000, "the virtual block would pass 256 MiB, the most its pointers reach");
    let mut out = d[..virt].to_vec();
    out.resize(nv, 0);
    out.extend_from_slice(&d[virt..]);
    Ok((out, nv))
}

/// `append` for a PSIN file: block `bi` grows in place by `extra` (at a multiple of `unit` from its start; its
/// size counts no padding after it), and every byte after it (later blocks, then the other sections) moves on by the same amount. A
/// reference is a block number and an offset in its block, so none changes; the block's size in the
/// table and the PSIN section's length do. The checksum is the caller's (`grown`).
fn append_psin(doc: &Doc, d: &[u8], bi: usize, extra: &[u8], unit: usize) -> Result<(Vec<u8>, usize, usize, (usize, usize))> {
    ensure!(!doc.be, "a PSIN file of the older form (PMAP, PSCH) cannot get items");
    let &(_, at, len) = doc.blocks.get(bi.wrapping_sub(1)).context("a block not in the file")?;
    let sec = u32::from_be_bytes(rd(d, 4)?) as usize;
    ensure!(at + len <= sec && sec <= d.len(), "PSIN: the block is past its section");
    let mut block = d[at..at + len].to_vec();
    block.resize(len.next_multiple_of(unit), 0);
    let start = block.len();
    block.extend_from_slice(extra);
    let size = block.len();
    block.resize(block.len().next_multiple_of(16), 0);
    ensure!(block.len() <= u32::MAX as usize, "a block would pass 4 GiB");
    // the next block starts at the next multiple of 16 (Doc::parse); the last ends the section
    let from = (at + len).next_multiple_of(16).min(sec);
    let by = at + block.len() - from;
    let mut out = Vec::with_capacity(d.len() + by);
    out.extend_from_slice(&d[..at]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&d[from..]);
    out[8 + 16 * (bi - 1) + 4..8 + 16 * (bi - 1) + 8].copy_from_slice(&(size as u32).to_le_bytes());
    out[4..8].copy_from_slice(&((sec + by) as u32).to_be_bytes());
    Ok((out, 0, start, (from, by)))
}

/// How an error names a value: its element and line, and the key of the pair it is in, as a pair added to a hash map moves
/// lines (`paired`).
fn where_in(x: &roxmltree::Document, n: roxmltree::Node) -> String {
    let key = n.ancestors().find_map(|a| a.attribute("key")).map(|k| format!(", key {k}")).unwrap_or_default();
    format!("<{}> (line {}{key})", n.tag_name().name(), x.text_pos_at(n.range().start).row)
}

/// `d` with the values of `x` put in, in place, but for new text too long for that (`lengthen`).
fn values(d: &[u8], virt: u64, x: &roxmltree::Document) -> Result<Vec<u8>> {
    let doc = Doc::parse(d, virt)?.context("this PSIN file is not of the kind whose data converts")?;
    let block = x.root_element().attribute("block");
    let psin = d.starts_with(b"PSIN");
    // only the LSCH form had XML of its values before `block` (the older form's was its schema, a `<psin>` element)
    ensure!(block.is_some() || psin && !doc.be, "the XML's root element has no `block` attribute (earlier builds wrote this kind of entry as its schema only, or not at all): convert the entry again");
    if let (Some(b), Some(r)) = (block, doc.root) {
        ensure!(b == r.2.to_string(), "the XML's root element says block {b}, the entry's root is block {}: convert the entry again", r.2);
    }
    // the entry's own XML without names, which the given one must match but for the values
    let none = |_: u32| None;
    let dict = Dict(&none);
    let (t, at) = if block.is_none() { doc.first() } else { doc.root.map(|r| (r.0, r.1)) }.context("this PSIN file is not of the kind whose data converts")?;
    let tn = xml_name(&dict, t);
    let mut out = Out { xml: Some((format!("<{tn} type=\"{tn}\">\n"), &dict)), leaves: Vec::new(), cost: 0, old: block.is_none(), #[cfg(test)] seen: Vec::new(), arrays: None, maps: Vec::new(), keys: Vec::new(), links: 0, texts: 0, reads: HashMap::new() };
    doc.walk_struct(t, at, 0, &mut out)?;
    let (mut own, _) = out.xml.unwrap();
    own.push_str(&format!("</{tn}>\n"));
    let leaves = out.leaves;
    let old = if block.is_none() { " (XML whose root element has no `block` attribute is read as earlier builds wrote it: from the first block, maps as hex)" } else { "" };
    same_shape(x, x.root_element(), roxmltree::Document::parse(&own).context("the entry's own XML")?.root_element()).map_err(|e| anyhow::anyhow!("{e}{old}"))?;
    // a changed key would need another slot: say so, not take it as the old one
    let keys: Vec<roxmltree::Node> = x.descendants().filter(|n| n.has_attribute("key")).collect();
    ensure!(keys.len() == out.keys.len(), "the XML has {} keys of hash maps, the entry {}: convert the entry again", keys.len(), out.keys.len());
    for (n, k) in keys.iter().zip(&out.keys) {
        let text = n.attribute("key").unwrap();
        ensure!(doc.show_key(k, None) == text || doc.parse_key(text, k).is_ok_and(|b| b == d[k.at..k.at + k.len]), "line {}: the entry has the key {} here, not {text}: a pair's key cannot change (add a pair with new=\"1\" instead)", x.text_pos_at(n.range().start).row, doc.show_key(k, None));
    }
    let texts: Vec<(String, roxmltree::Node)> = x
        .descendants()
        .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()) && !["n", "type", "null"].iter().any(|a| n.has_attribute(*a)))
        // all of it: a comment in it cuts it in parts
        .map(|n| (n.children().filter(|c| c.is_text()).filter_map(|c| c.text()).collect(), n))
        .collect();
    ensure!(texts.len() == leaves.len(), "the XML has {} values, the entry {}: only values can change, not array sizes or references{old}", texts.len(), leaves.len());
    let mut res = d.to_vec();
    let mut long = Vec::new();
    for ((text, node), l) in texts.iter().zip(&leaves) {
        if matches!(l.ty, 66 | 68) && doc.decoded(l.ty) {
            let to = &mut res[l.at..l.at + l.len];
            let at = || where_in(x, *node);
            let spaced = !text.contains('\n') && text.trim() != text && node.children().any(|c| c.is_comment());
            ensure!(!spaced, "{}: {text:?} has a comment, and a space at its start or end that may not be the text's: take the comment out", at());
            let hex = node.attribute("hex") == Some("1");
            let new = if l.ty == 66 { doc.new_pointed(text, hex, l.at) } else { doc.new_text(text, hex, &d[l.at..l.at + 16]) };
            match new.with_context(at)? {
                NewText::Same => {}
                NewText::Bytes(b) => to.copy_from_slice(&b),
                NewText::Long(bi, t) => long.push((l.at, bi, l.ty, t)),
            }
            continue;
        }
        // unchanged: the same text as written (names aside, or as builds before wrote it), or the same bytes
        if doc.show(l.at, l.ty, l.len, l.extra, None) == text.trim() || doc.shown_before(l).is_some_and(|s| s == text.trim()) {
            continue;
        }
        let at = || where_in(x, *node);
        let bytes = doc.parse_value(text, l).with_context(at)?;
        if bytes != d[l.at..l.at + l.len] {
            // a reference to text in the form of an earlier build (`BEFORE`), which `new_pointed` has not seen
            if l.ty == 66 && !doc.be && l.len >= 8 && bytes[..8] != d[l.at..l.at + 8] {
                doc.may_point(&bytes).with_context(at)?;
            }
            res[l.at..l.at + l.len].copy_from_slice(&bytes);
        }
    }
    let mut res = lengthen(res, virt as usize, long)?;
    // a resource has no CHKS
    if res != d && psin {
        checksum(&mut res);
    }
    Ok(res)
}

/// `d` with each text of `long` (where its value is, its block, its type, the text) in its block: at the block's end,
/// one right after the other as in the game's own files, each with a closing zero, and the value pointed at it. Characters
/// that are there already never change, as other values may point at them. Two values with the same text get one each: the
/// reader counts a text for every value that has it (`fits`), so the file grows by as much.
fn lengthen(mut d: Vec<u8>, virt: usize, mut long: Vec<(usize, usize, u8, String)>) -> Result<Vec<u8>> {
    let blocks: std::collections::BTreeSet<usize> = long.iter().map(|x| x.1).collect();
    let mut virt = virt;
    for bi in blocks {
        let doc = Doc::parse(&d, virt as u64)?.context("this PSIN file is not of the kind whose data converts")?;
        let &(_, p, n) = doc.blocks.get(bi.wrapping_sub(1)).context("a text's block is not in the file")?;
        // a text of type 66 has to come after a zero (`pointed`), which a block's last text may lack
        let mut chars = vec![0; (n > 0 && d[p + n - 1] != 0 && long.iter().any(|x| x.1 == bi && x.2 == 66)) as usize];
        let first = chars.len();
        for (.., t) in long.iter().filter(|x| x.1 == bi) {
            chars.extend_from_slice(t.as_bytes());
            chars.push(0);
        }
        let (mut out, nv, mut start, (from, by)) = append(&doc, &d, virt, bi, &chars, 1)?;
        start += first;
        for (at, b, ty, t) in &mut long {
            if *at >= from {
                *at += by;
            }
            if *b == bi {
                let (r, n) = ((start as u64) << 20 | bi as u64, t.len() as u16);
                start += t.len() + 1;
                if *ty == 66 {
                    // the top byte is not the reference's
                    out[*at..*at + 7].copy_from_slice(&r.to_le_bytes()[..7]);
                    continue;
                }
                out[*at..*at + 8].copy_from_slice(&r.to_le_bytes());
                out[*at + 8..*at + 10].copy_from_slice(&n.to_le_bytes());
                out[*at + 10..*at + 12].copy_from_slice(&(n + 1).to_le_bytes());
                out[*at + 12..*at + 16].copy_from_slice(&1u32.to_le_bytes());
            }
        }
        (d, virt) = (out, nv);
    }
    Ok(d)
}

/// That `given` (an element of `x`, as a modder edited it) has the names, array sizes, types and
/// elements of `own` (the entry's XML without names): a value is taken by its place, so a tag that is
/// not the member's, or a changed count or type, would be taken silently.
fn same_shape(x: &roxmltree::Document, given: roxmltree::Node, own: roxmltree::Node) -> Result<()> {
    // a tag or type as the entry's XML has it: `_0x` and the hash, or a name whose joaat is that hash
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b) || b.strip_prefix("_0x").and_then(|h| u32::from_str_radix(h, 16).ok()).is_some_and(|h| joaat(a) == h);
    let (g, o) = (given.tag_name().name(), own.tag_name().name());
    let at = || format!("<{g}> (line {})", x.text_pos_at(given.range().start).row);
    const ONLY: &str = "only values can change, not names, array sizes or types, but for items added to an array or a map (mark a new pair of a hash map new=\"1\"); convert the entry again to see it as it is";
    ensure!(same(g, o), "{}: the entry has <{o}> here; {ONLY}", at());
    match (given.attribute("type"), own.attribute("type")) {
        (Some(a), Some(b)) if same(a, b) => {}
        (None, None) => {}
        (a, b) => bail!("{}: type {}, the entry's is {}; {ONLY}", at(), a.unwrap_or("none"), b.unwrap_or("none")),
    }
    for a in ["n", "null"] {
        let (ga, oa) = (given.attribute(a), own.attribute(a));
        // items added to an array (`grown`) with `n` left as it was
        let items = given.children().filter(|n| n.is_element()).count().to_string();
        ensure!(a != "n" || ga == oa || ga.is_none() || oa != Some(items.as_str()), "{}: n=\"{}\", but it holds {items} items: n is the number of items", at(), ga.unwrap_or(""));
        ensure!(ga == oa, "{}: {a}=\"{}\", the entry's is {}; {ONLY}", at(), ga.unwrap_or(""), oa.map_or("none".into(), |v| format!("\"{v}\"")));
    }
    let (gk, ok): (Vec<_>, Vec<_>) = (given.children().filter(|n| n.is_element()).collect(), own.children().filter(|n| n.is_element()).collect());
    ensure!(gk.len() == ok.len(), "{} holds {} elements, the entry {}; {ONLY}", at(), gk.len(), ok.len());
    gk.into_iter().zip(ok).try_for_each(|(g, o)| same_shape(x, g, o))
}

/// Whether `given` has the shape `same_shape` checks of `own`, without its report (it is tried on many items).
fn like(given: roxmltree::Node, own: roxmltree::Node) -> bool {
    let (gk, ok): (Vec<_>, Vec<_>) = (given.children().filter(|n| n.is_element()).collect(), own.children().filter(|n| n.is_element()).collect());
    alike(given, own)
        && ["n", "null"].iter().all(|a| given.attribute(*a) == own.attribute(*a))
        && gk.len() == ok.len()
        && gk.into_iter().zip(ok).all(|(g, o)| like(g, o))
}

/// Whether two elements that are `like` each other have the same keys in their hash maps, in the same order.
fn same_keys(given: roxmltree::Node, own: roxmltree::Node) -> bool {
    given.descendants().filter(|n| n.has_attribute("key")).zip(own.descendants().filter(|n| n.has_attribute("key"))).all(|(g, o)| same_key(g, o))
}

/// Whether both are a pair of one key, which the XML may give by its name, or neither is a pair.
fn same_key(given: roxmltree::Node, own: roxmltree::Node) -> bool {
    match (given.attribute("key"), own.attribute("key")) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b) || b.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).is_some_and(|h| joaat(a) == h),
        (a, b) => a == b,
    }
}

/// Whether an element of the XML and one of the entry's own have the same name and type.
fn alike(given: roxmltree::Node, own: roxmltree::Node) -> bool {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b) || b.strip_prefix("_0x").and_then(|h| u32::from_str_radix(h, 16).ok()).is_some_and(|h| joaat(a) == h);
    same(given.tag_name().name(), own.tag_name().name()) && match (given.attribute("type"), own.attribute("type")) { (Some(a), Some(b)) => same(a, b), (a, b) => a == b }
}

/// Rewrites the CHKS section: { u32 BE file length, u32 BE checksum, 0x7A707070 }, the checksum being
/// joaat over signed bytes, seeded 0x3FAC7125, of the whole file with those two fields zeroed (the
/// reader 0x14407E700 checks it when asked to, hashing with 0x144DD1900).
pub(crate) fn checksum(d: &mut [u8]) {
    let Some(i) = d.windows(4).rposition(|w| w == b"CHKS") else { return };
    if i + 16 > d.len() {
        return;
    }
    d[i + 8..i + 16].fill(0);
    let mut h: u32 = 0x3FAC_7125;
    for &c in d.iter() {
        h = h.wrapping_add(c as i8 as i32 as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    let len = d.len() as u32;
    d[i + 8..i + 12].copy_from_slice(&len.to_be_bytes());
    d[i + 12..i + 16].copy_from_slice(&h.to_be_bytes());
}

