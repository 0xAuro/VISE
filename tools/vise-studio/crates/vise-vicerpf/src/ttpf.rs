//! Texture stores (`.ttpf`, the RDS5 files under `data/ttdb` beside the archives): their tables read as
//! the game reads them, and a store written again with textures replaced (`<store>.ttpf/<texture>.png`
//! in a mod folder). docs/FORMAT.md, "Texture stores", has the layout and the game code it rests on.
//!
//! The game finds a texture's bytes through the chunk table alone (0x144FFD520), and what it checks is
//! kept: chunk words in ascending virtual order (a binary search, 0x144FFD5B0); a compressed chunk read
//! whole and from its start (0x144FFD65A, 0x144FFD66C), so a replaced texture keeps its chunks' virtual
//! bounds and the index (ETPF) is not touched unless a texture is added; a chunk's stored size the gap to
//! the next word's offset less its pad (0x144FFD6DC to 0x144FFD6FB); file offsets computed in 32 bits
//! (0x144FFD6FD), so a store stays under 4 GiB; at most 65,535 textures (0x143BDD92B) and a virtual space
//! under 8 GiB (a descriptor's 21-bit page). A replaced chunk is written as zlib (codec 8, as 918,223 of the package's 1,026,833
//! chunks are) or stored (codec 0, `mod live`), never BCPack, which vicerpf cannot encode. Every other
//! chunk keeps its bytes and its place within a 4 KiB page.

use crate::texture;
use anyhow::{anyhow, bail, ensure, Context, Result};
use rayon::prelude::*;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use vicerpf_core::platform::{Platform, PLATFORMS};

const ZLIB: u64 = 8;

/// A chunk word's virtual start: bits 30 to 51 are its 4 KiB page (0x144FFD619).
fn vstart(w: u64) -> u64 {
    (w >> 18) & 0x3_FFFF_F000
}
/// Its file offset: the low 32 bits times 256, in 32 bits (0x144FFD6FD).
fn off(w: u64) -> u64 {
    (w & 0xFF_FFFF) << 8
}
/// Its codec, bits 26 to 29: 0 stored, 8 zlib, 1 to 7 BCPack of a block format (0x144FFD727).
fn codec(w: u64) -> u64 {
    (w >> 26) & 0xF
}
/// The zero bytes at the end of its stored bytes (0x144FFD6DE).
fn pad(w: u64) -> u64 {
    w >> 52
}

fn read_at(f: &mut std::fs::File, at: u64, len: usize) -> Result<Vec<u8>> {
    f.seek(SeekFrom::Start(at))?;
    let mut b = vec![0u8; len];
    f.read_exact(&mut b)?;
    Ok(b)
}

/// One chunk of a texture (`Store::chunks`).
pub struct Chunk {
    /// Its word in the chunk table.
    pub index: usize,
    /// Its file offset.
    pub offset: u64,
    /// Its stored bytes, less the pad.
    pub stored: u64,
    /// 0 stored, 8 zlib, 1 to 7 BCPack.
    pub codec: u64,
    /// Where its inflated bytes start in the texture's.
    pub start: u64,
    /// The bytes it inflates to.
    pub size: u64,
    /// The levels whose bytes it holds, 0 the largest.
    pub levels: Vec<u32>,
}

impl Chunk {
    /// The codec by name.
    pub fn how(&self) -> &'static str {
        match self.codec {
            0 => "stored",
            ZLIB => "zlib",
            _ => "bcpack",
        }
    }

    /// As JSON: offset, stored, codec, size, start, levels and the chunk table's word.
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({ "offset": self.offset, "stored": self.stored, "codec": self.how(), "size": self.size, "start": self.start, "levels": self.levels, "word": self.index })
    }
}

/// A store's tables.
pub struct Store {
    pub path: PathBuf,
    /// The table at +0x10: word 0 points to the index, then one word a chunk, the last the end.
    words: Vec<u64>,
    pub textures: Vec<bcpack::ttpf::Texture>,
    /// The platform of the store, as its stores see it (its tile modes).
    platform: &'static Platform,
    /// The index as read: `ETPF`, the count, the descriptors and the hashes (`write` adds to it).
    index: Vec<u8>,
    /// A PS5 store: the index, then the virtual space as it is (no chunk table, nothing compressed), so a word's
    /// virtual start is its file offset. Its words are made up, one where each texture's levels start and end.
    plain: bool,
}

/// The textures of an index (`ETPF`, the count, a 16-byte descriptor each, then a 64-bit hash each), as
/// bcpack-rs reads them.
fn textures_of(data: &[u8]) -> Vec<bcpack::ttpf::Texture> {
    let count = u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize;
    let u = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
    (0..count)
        .map(|i| {
            let o = 16 + 16 * i;
            let (d0, d1, d2) = (u(o), u(o + 4), u(o + 8));
            let h = 16 + 16 * count + 8 * i;
            bcpack::ttpf::Texture {
                index: i,
                hash: u(h) as u64 | (u(h + 4) as u64) << 32,
                width: (d0 & 0x3FFF) + 1,
                height: ((d0 >> 14) & 0x3FFF) + 1,
                mips: ((d0 >> 28) + (d1 & 7)).max(1),
                non_tail: d1 & 7,
                dimension: (d1 >> 21) & 3,
                dxgi: (d1 & 0x3FF) >> 3,
                array_size: ((d1 >> 10) & 0x7FF) + 1,
                tile_mode: (d1 >> 24) & 0xF,
                vstart: ((d2 & 0x1F_FFFF) as u64) << 12,
            }
        })
        .collect()
}

impl Store {
    /// The header, the chunk table and the index (ETPF), checked as the game reads them.
    pub fn open(path: &Path) -> Result<Store> {
        Store::open_in(&PLATFORMS, path)
    }

    /// `open` for a store of one of `platforms`, the one whose magic it starts with.
    fn open_in(platforms: &[&'static Platform], path: &Path) -> Result<Store> {
        let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let size = f.metadata()?.len();
        let magics = || platforms.iter().map(|p| format!("{} for {}", String::from_utf8_lossy(p.store_magic), p.name)).collect::<Vec<_>>().join(", ");
        let h = read_at(&mut f, 0, 0x18).with_context(|| format!("not a texture store ({})", magics()))?;
        let platform = platforms.iter().find(|p| h[..4] == p.store_magic[..]).map(|p| p.stores).with_context(|| format!("not a texture store ({})", magics()))?;
        if &h[..4] == b"ETPF" {
            return Store::open_plain(f, path, platform, size);
        }
        let n = u32::from_le_bytes(h[4..8].try_into()?) as usize;
        ensure!((3..1 << 24).contains(&n), "a chunk table of {n} words");
        let t = read_at(&mut f, 0x10, 8 * n).context("the chunk table runs past the end")?;
        let words: Vec<u64> = t.chunks_exact(8).map(|w| u64::from_le_bytes(w.try_into().unwrap())).collect();
        ensure!(size < 1 << 32, "{size} bytes: the game reads a store's offsets in 32 bits");
        let end = words[n - 1];
        ensure!(off(end) == size, "the end word says {} bytes, the file is {size}", off(end));
        for k in 1..n - 1 {
            let (w, next) = (words[k], words[k + 1]);
            ensure!(vstart(next) > vstart(w), "chunk {k}: virtual starts not ascending");
            ensure!(off(next) > off(w) && pad(w) < off(next) - off(w), "chunk {k}: no stored bytes");
            ensure!(codec(w) <= ZLIB, "chunk {k}: codec {} is not one the game's stores use", codec(w));
        }
        ensure!(off(words[1]) >= 0x10 + 8 * n as u64, "the first chunk overlaps the table");
        // the index: `ETPF`, bit 1 of byte +5 (0x143BDD4EE), the count at +8, then 16-byte descriptors and the hashes
        let at = (words[0] & 0xFFFF_FFFF) << 8;
        let e = read_at(&mut f, at, 16).context("no ETPF index")?;
        ensure!(&e[..4] == b"ETPF" && e[5] & 2 != 0, "no ETPF index at 0x{at:X}");
        let count = u32::from_le_bytes(e[8..12].try_into()?) as usize;
        ensure!(count < 1 << 20 && at + 16 + 24 * count as u64 <= off(words[1]), "an index of {count} textures");
        let data = read_at(&mut f, at, 16 + 24 * count)?;
        let d = |i: usize, k: usize| u32::from_le_bytes(data[16 + 16 * i + 4 * k..][..4].try_into().unwrap());
        let mut textures = textures_of(&data);
        for (i, t) in textures.iter_mut().enumerate() {
            // the levels the store holds, as the game counts them (the platform's `store_levels`)
            t.mips = (platform.store_levels)(d(i, 0), d(i, 1));
        }
        Ok(Store { path: path.to_path_buf(), words, textures, platform, index: data, plain: false })
    }

    /// A PS5 store (`plain`): the index at the start, each texture at the 4 KiB page its descriptor names, laid out
    /// as in an Xbox store's virtual space (`ps5_stores_read_like_the_xbox_ones`).
    fn open_plain(mut f: std::fs::File, path: &Path, platform: &'static Platform, size: u64) -> Result<Store> {
        let e = read_at(&mut f, 0, 16)?;
        let count = u32::from_le_bytes(e[8..12].try_into()?) as usize;
        ensure!(count < 1 << 20 && 16 + 24 * count as u64 <= size, "an index of {count} textures");
        let data = read_at(&mut f, 0, 16 + 24 * count)?;
        let d = |i: usize, k: usize| u32::from_le_bytes(data[16 + 16 * i + 4 * k..][..4].try_into().unwrap());
        let mut textures = textures_of(&data);
        for (i, t) in textures.iter_mut().enumerate() {
            t.mips = (platform.store_levels)(d(i, 0), d(i, 1));
        }
        ensure!(size % 4096 == 0 && size < 1 << 34, "{size} bytes: not whole pages under 16 GiB");
        let word = |v: u64| v << 18; // a stored chunk at virtual (and file) offset v
        let mut st = Store { path: path.to_path_buf(), words: Vec::new(), textures, platform, index: data, plain: true };
        let mut cuts: Vec<u64> = st.textures.iter().map(|t| t.vstart).chain([size]).collect();
        // where each texture's levels end, an array's after all its slices (a cube map's faces are found otherwise),
        // when that is before the next texture: one that runs past it is laid out some other way, and is not read
        let mut starts: Vec<u64> = st.textures.iter().map(|t| t.vstart).chain([size]).collect();
        starts.sort_unstable();
        let next = |v: u64| starts[starts.partition_point(|&s| s <= v)..].first().copied().unwrap_or(size);
        cuts.extend(st.textures.iter().filter(|t| !t.is_cube()).filter_map(|t| {
            let end = t.vstart + st.form(&bcpack::ttpf::Texture { array_size: 1, ..t.clone() }).ok()?.1 * t.array_size as u64;
            (end <= next(t.vstart)).then_some(end)
        }));
        cuts.retain(|&v| v >= 16 + 24 * count as u64 && v <= size);
        cuts.sort_unstable();
        cuts.dedup();
        st.words = [0].into_iter().chain(cuts.into_iter().map(word)).collect();
        ensure!(st.words.len() >= 3, "a store with no textures");
        Ok(st)
    }

    /// Whether `len` bytes from `t`'s start stay in its own space: in a PS5 store (`plain`) a made-up chunk can end
    /// where another texture starts.
    fn fits(&self, t: &bcpack::ttpf::Texture, len: u64) -> bool {
        !self.plain || self.textures.iter().all(|o| o.vstart <= t.vstart || o.vstart >= t.vstart + len)
    }

    /// Whether a PS5 store holds only zeros from `len` bytes after `t`'s start up to the next texture, as it does
    /// after the levels of the textures vicerpf reads. Bytes there mean slices laid out otherwise (an R16 array of
    /// ttdb_graphics fills twice the room its tiles give, as on Xbox). True for an Xbox store.
    fn zeros_after(&self, t: &bcpack::ttpf::Texture, len: u64) -> bool {
        if !self.plain {
            return true;
        }
        let next = self.textures.iter().map(|o| o.vstart).filter(|&v| v > t.vstart).min().unwrap_or(vstart(*self.words.last().unwrap()));
        let Some(gap) = next.checked_sub(t.vstart + len) else { return false };
        std::fs::File::open(&self.path).and_then(|mut f| {
            f.seek(SeekFrom::Start(t.vstart + len))?;
            let mut b = vec![0u8; gap as usize];
            f.read_exact(&mut b)?;
            Ok(b.iter().all(|&x| x == 0))
        }).unwrap_or(false)
    }

    /// Where a PS5 store's cube maps `t` start, after the snapshots streamed before them: with no chunks to name,
    /// the whole cube from level n down to level 1 (n the tile mode less 9), as the Xbox build's chunks hold them,
    /// each with 2 more pages a face from 128 px up (as ViceViewerVI's notes have it, MIT). All 375 cube maps of
    /// lighting.ttpf read the same as the Xbox build's this way.
    fn snapshots(&self, t: &bcpack::ttpf::Texture) -> Result<u64> {
        (1..=(t.tile_mode.saturating_sub(9)).min(t.mips - 1))
            .map(|l| {
                let (w, h) = ((t.width >> l).max(1), (t.height >> l).max(1));
                let chain = self.form(&bcpack::ttpf::Texture { array_size: 1, tile_mode: 1, width: w, height: h, mips: t.mips - l, ..t.clone() })?.1;
                Ok((chain + if w.max(h) >= 128 { 0x2000 } else { 0 }) * t.array_size as u64)
            })
            .sum()
    }

    /// Whether this is a PS5 store (`plain`).
    pub fn is_plain(&self) -> bool {
        self.plain
    }

    /// The texture a file stem names: 16 hex digits, or a name (its name64, the store's key).
    pub fn find(&self, stem: &str) -> Option<&bcpack::ttpf::Texture> {
        let hash = key(stem);
        self.textures.iter().find(|t| t.hash == hash)
    }

    /// The texture a new one of `w` x `h` takes its form from (format, tile mode, levels, chunk cuts):
    /// one vicerpf reads, of that size, BC7 sRGB (DXGI 99) before BC7 (98), BC3 sRGB (78), BC3 (77) and
    /// any other format; among those of one format, the form most textures of that size have. With `dxgi`, the format
    /// of a DDS, only one of that format does: its own, or else its sRGB or UNORM form.
    fn donor(&self, w: u32, h: u32, dxgi: Option<u32>) -> Option<&bcpack::ttpf::Texture> {
        let same: Vec<_> = self.textures.iter().filter(|t| t.width == w && t.height == h && dxgi.is_none_or(|f| texture::unorm(f) == texture::unorm(t.dxgi)) && readable(self.platform, t)).collect();
        let count = |t: &&bcpack::ttpf::Texture| same.iter().filter(|x| (x.dxgi, x.tile_mode, x.mips) == (t.dxgi, t.tile_mode, t.mips)).count();
        let rank = |t: &&bcpack::ttpf::Texture| [99, 98, 78, 77].iter().position(|&f| f == t.dxgi).unwrap_or(4);
        same.iter().copied().min_by_key(|t| (dxgi.is_some_and(|f| f != t.dxgi), rank(&t), std::cmp::Reverse(count(&t)), t.index))
    }

    /// The smallest other size that holds `w` x `h` and at which `donor` gives BC7 or BC3.
    fn soft_size(&self, w: u32, h: u32) -> Option<(u32, u32)> {
        let fits = |t: &&bcpack::ttpf::Texture| t.width >= w && t.height >= h && (t.width, t.height) != (w, h) && [99, 98, 78, 77].contains(&t.dxgi) && readable(self.platform, t);
        self.textures.iter().filter(fits).map(|t| (t.width, t.height)).min_by_key(|&(a, b)| (a as u64 * b as u64, a))
    }

    /// `t` for texture.rs (without its bytes), and the chunk words its levels fill.
    fn layout(&self, t: &bcpack::ttpf::Texture) -> Result<(texture::Texture, Range<usize>)> {
        let (tex, total) = self.form(t)?;
        let k0 = self.word_at(t.vstart).context("the texture does not start a chunk")?;
        let k1 = self.word_at(t.vstart + total).filter(|_| self.fits(t, total)).context("the texture's levels do not end a chunk")?;
        Ok((tex, k0..k1))
    }

    /// `t` for texture.rs (without its bytes), and its levels' size.
    fn form(&self, t: &bcpack::ttpf::Texture) -> Result<(texture::Texture, u64)> {
        ensure!(readable(self.platform, t), "DXGI format {}, tile mode {}, {} slices: vicerpf reads a store's textures of one slice, in a format and a tile mode its platform and src/texture.rs lay out", t.dxgi, t.tile_mode, t.array_size);
        let tex = texture::Texture {
            name: format!("{:016x}", t.hash),
            name_hash: Some(t.hash),
            width: t.width,
            height: t.height,
            depth: 1,
            kind: 1,
            levels: t.mips,
            format: (self.platform.format)(t.dxgi as u8),
            tile_mode: t.tile_mode as u8,
            platform: self.platform,
            data: Vec::new(),
            at: 0,
        };
        let tiling = (self.platform.tiling)(tex.tile_mode).with_context(|| format!("tile mode {} is not supported", t.tile_mode))?;
        let elem = tex.format.bytes.with_context(|| format!("DXGI format {} is not supported", t.dxgi))?;
        let pat = (tiling.pattern)(elem, tex.format.block).with_context(|| format!("no tile pattern for DXGI format {}", t.dxgi))?;
        let (_, total) = (tiling.mips)(pat, elem as u64, if tex.format.block { 4 } else { 1 }, t.width, t.height, t.mips).context("unsupported mip layout")?;
        Ok((tex, total))
    }

    /// Where each texture is in the file: its hash and the stored bytes from its first chunk to the next
    /// texture's (a texture that does not start a chunk is left out).
    pub fn spans(&self) -> Vec<(u64, Range<u64>)> {
        let mut starts: Vec<u64> = self.textures.iter().map(|t| t.vstart).collect();
        starts.sort_unstable();
        self.textures
            .iter()
            .filter_map(|t| {
                let k0 = self.word_at(t.vstart)?;
                let end = starts[starts.partition_point(|&v| v <= t.vstart)..].first().copied().unwrap_or(u64::MAX);
                let k1 = (1 + self.words[1..].partition_point(|&w| vstart(w) < end)).min(self.words.len() - 1);
                Some((t.hash, off(self.words[k0])..off(self.words[k1])))
            })
            .collect()
    }

    /// The word whose chunk starts at virtual offset `v` (the end word for the end).
    fn word_at(&self, v: u64) -> Option<usize> {
        self.words[1..].binary_search_by_key(&v, |&w| vstart(w)).ok().map(|i| i + 1)
    }

    /// The decoded bytes of chunks `k` (stored, zlib, or BCPack of the texture's block format `mode`).
    fn read(&self, f: &mut std::fs::File, k: Range<usize>, mode: Option<bcpack::format::Mode>) -> Result<Vec<u8>> {
        let (window, quads) = (bcpack::bc1::Window::default_table(), bcpack::bc1::QuadTable::default_table());
        let mut out = Vec::new();
        for k in k {
            let (w, next) = (self.words[k], self.words[k + 1]);
            let vlen = (vstart(next) - vstart(w)) as usize;
            let raw = if self.plain { read_at(f, vstart(w), vlen)? } else { read_at(f, off(w), (off(next) - off(w)) as usize)? };
            let bytes = match codec(w) {
                0 => raw.get(..vlen).context("a stored chunk shorter than its virtual size")?.to_vec(),
                ZLIB => {
                    let mut v = Vec::with_capacity(vlen);
                    flate2::read::ZlibDecoder::new(&raw[..raw.len() - pad(w) as usize]).take(vlen as u64).read_to_end(&mut v)?;
                    v
                }
                c => {
                    let m = mode.filter(|m| m.codec() as u64 == c << 2).with_context(|| format!("chunk {k} is BCPack (codec {c}), which bcpack-rs does not decode for this texture's format"))?;
                    bcpack::decode_chunk(m, &raw, vlen / m.block_bytes(), &window, &quads).map_err(|e| anyhow::anyhow!("chunk {k}: {e}"))?.blocks
                }
            };
            ensure!(bytes.len() == vlen, "chunk {k}: {} bytes decoded, {vlen} expected", bytes.len());
            out.extend_from_slice(&bytes);
        }
        Ok(out)
    }

    /// The chunks of `t` as the game reads them, in order: where each is in the file, how it is stored, the bytes it
    /// inflates to and the levels whose bytes it holds (`texture chunks`).
    pub fn chunks(&self, t: &bcpack::ttpf::Texture) -> Result<Vec<Chunk>> {
        let (tex, k) = self.layout(t)?;
        // texture.rs lays the levels out against bytes of the chunks' length
        let tex = texture::Texture { data: vec![0; (vstart(self.words[k.end]) - vstart(self.words[k.start])) as usize], ..tex };
        let places = texture::level_places(&tex)?;
        let base = vstart(self.words[k.start]);
        Ok(k.map(|i| {
            let (w, next) = (self.words[i], self.words[i + 1]);
            let (from, to) = (vstart(w) - base, vstart(next) - base);
            Chunk {
                index: i,
                offset: if self.plain { vstart(w) } else { off(w) },
                stored: if self.plain { to - from } else { off(next) - off(w) - pad(w) },
                codec: if self.plain { 0 } else { codec(w) },
                start: from,
                size: to - from,
                levels: places.iter().enumerate().filter(|(_, (o, l))| *o < to && o + l > from).map(|(n, _)| n as u32).collect(),
            }
        })
        .collect())
    }

    /// The texture whose chunks hold file offset `at`, and that chunk's place among them.
    pub fn at_offset(&self, at: u64) -> Option<(&bcpack::ttpf::Texture, usize)> {
        self.textures.iter().find_map(|t| {
            let cs = self.chunks(t).ok()?;
            cs.iter().position(|c| (c.offset..c.offset + c.stored.max(1)).contains(&at)).map(|i| (t, i))
        })
    }

    /// `t` with `img` at level 0 and every other level made from it (`texture::replace`), cut into its chunks'
    /// inflated bytes: what each of the game's reads of them gives once inflated (`texture encode --store`).
    pub fn encode_chunks(&self, t: &bcpack::ttpf::Texture, img: &texture::Image) -> Result<Vec<(Chunk, Vec<u8>)>> {
        let (tex, _) = self.texture(t)?;
        let mut data = tex.data.clone();
        texture::replace(&mut data, &tex, img)?;
        Ok(self.chunks(t)?.into_iter().map(|c| {
            let b = data[c.start as usize..(c.start + c.size) as usize].to_vec();
            (c, b)
        }).collect())
    }

    /// `t` as a dictionary texture holding all its levels' bytes.
    pub fn texture(&self, t: &bcpack::ttpf::Texture) -> Result<(texture::Texture, Range<usize>)> {
        let (mut tex, k) = self.layout(t)?;
        let mode = bcpack::pixels::mode_from_dxgi(t.dxgi).map(|m| m.0);
        tex.data = self.read(&mut std::fs::File::open(&self.path)?, k.clone(), mode)?;
        Ok((tex, k))
    }

    /// Level 0 of `t` as PNG the way `convert` writes it: texture.rs over the texture's own chunks (bcpack-rs
    /// decodes BCPack chunks). bcpack-rs's own whole-store reading counts a texture's levels otherwise and gets
    /// level 0 of some small textures wrong (a 4 x 4 one of ttdb_maps_5_7 comes out black).
    pub fn png(&self, t: &bcpack::ttpf::Texture) -> Result<Vec<u8>> {
        let (tex, _) = self.texture(t)?;
        texture::png(&tex, &texture::level0(&tex)?)
    }

    /// An array or cube maps of a pixel format, which bcpack-rs does not lay out, as texture.rs's slices. In an
    /// array each level holds every slice in turn (a tail tile a slice), as bcpack-rs reads arrays of block
    /// formats: of the eight that tell the orders apart, every one's level 1 is its level 0 halved read this
    /// way (`pixel_arrays_read_level_major`). Cube maps are read as bcpack-rs reads them: faces in turn, each
    /// a whole chain in the 4 KiB tiles of tile mode 1, from the chunk the tile mode (9 to 12) names.
    pub fn array_slices(&self, t: &bcpack::ttpf::Texture) -> Result<(texture::Texture, Vec<Vec<Vec<u8>>>)> {
        if t.is_cube() {
            ensure!(t.array_size % 6 == 0 && t.width == t.height, "cube maps of {} faces, {} x {}", t.array_size, t.width, t.height);
            let (tex, total) = self.form(&bcpack::ttpf::Texture { array_size: 1, tile_mode: 1, ..t.clone() })?;
            let k0 = self.word_at(t.vstart).context("the cube maps do not start a chunk")?;
            let base = if self.plain {
                self.snapshots(t)?
            } else {
                vstart(*self.words.get(k0 + (t.tile_mode - 9) as usize).context("no chunk for the tile mode's snapshot")?) - t.vstart
            };
            let end = base + total * t.array_size as u64;
            let k1 = (k0..self.words.len()).find(|&k| vstart(self.words[k]) >= t.vstart + end).context("the faces run past the store")?;
            let data = self.read(&mut std::fs::File::open(&self.path)?, k0..k1, None)?;
            ensure!(data.len() as u64 >= end, "{} bytes for faces that end at {end}", data.len());
            let faces = (0..t.array_size as u64).map(|f| texture::levels(&texture::Texture { data: data[(base + f * total) as usize..(base + (f + 1) * total) as usize].to_vec(), name: String::new(), ..tex })).collect::<Result<Vec<_>>>()?;
            return Ok((texture::Texture { depth: t.array_size, kind: 2, ..tex }, faces));
        }
        let (tex, places, total, data) = self.array_bytes(t)?;
        let slices = (0..t.array_size as u64).map(|s| texture::levels(&texture::Texture { data: level_major(&data, &places, total, t.array_size as u64, s), name: String::new(), ..tex })).collect::<Result<Vec<_>>>()?;
        Ok((texture::Texture { depth: t.array_size, ..tex }, slices))
    }

    /// For `array_slices`: one slice's layout, its levels' places and size, and the array's decoded bytes.
    fn array_bytes(&self, t: &bcpack::ttpf::Texture) -> Result<(texture::Texture, Vec<vicerpf_core::platform::Place>, u64, Vec<u8>)> {
        ensure!(t.array_size > 1 && !t.is_cube(), "not an array of 2D textures");
        let (tex, _) = self.form(&bcpack::ttpf::Texture { array_size: 1, ..t.clone() })?;
        let tiling = (self.platform.tiling)(tex.tile_mode).context("tile mode")?;
        let elem = tex.format.bytes.context("format")?;
        let pat = (tiling.pattern)(elem, tex.format.block).context("pattern")?;
        let (places, total) = (tiling.mips)(pat, elem as u64, if tex.format.block { 4 } else { 1 }, t.width, t.height, t.mips).context("unsupported mip layout")?;
        let k0 = self.word_at(t.vstart).context("the array does not start a chunk")?;
        // an array whose slices take more room than the tile pattern gives (an R16 one of 1.0.2.1: twice) is laid out
        // some way vicerpf does not know: not read, as volumes are, rather than a failure
        let Some(k1) = self.word_at(t.vstart + total * t.array_size as u64).filter(|_| self.fits(t, total * t.array_size as u64) && self.zeros_after(t, total * t.array_size as u64)) else {
            return Err(anyhow::Error::new(crate::texture::NotRead("store arrays laid out otherwise")).context(format!("{} slices of DXGI {}: they take more room than their tiles give, a layout vicerpf does not know", t.array_size, t.dxgi)));
        };
        let data = self.read(&mut std::fs::File::open(&self.path)?, k0..k1, bcpack::pixels::mode_from_dxgi(t.dxgi).map(|m| m.0))?;
        Ok((tex, places, total, data))
    }

    /// The store as bcpack-rs reads it, for `slices_dds`.
    pub fn upstream(&self) -> Result<(bcpack::ttpf::Store, Vec<bcpack::ttpf::Texture>)> {
        let st = bcpack::ttpf::Store::open(&self.path)?;
        let t = st.textures()?;
        Ok((st, t))
    }
}

impl Store {
    /// An array or cube maps of a PS5 store as DDS, the file `slices_dds` writes for the same texture of an Xbox
    /// store: block formats through bcpack-rs's DDS writer, pixel formats through texture.rs's.
    pub fn plain_slices_dds(&self, t: &bcpack::ttpf::Texture) -> Result<Vec<u8>> {
        let (tex, slices) = self.array_slices(t)?;
        if !tex.format.block {
            return Ok(texture::dds_slices(&tex, &slices));
        }
        let chains: Vec<Vec<&[u8]>> = slices.iter().map(|l| l.iter().map(Vec::as_slice).collect()).collect();
        let refs: Vec<&[&[u8]]> = chains.iter().map(Vec::as_slice).collect();
        Ok(bcpack::ttpf::dds_subresources(&refs, t.width, t.height, t.dxgi, t.is_cube())?)
    }
}

/// Slice `s` of `n` of an array whose levels each hold every slice in turn, as one texture's bytes.
fn level_major(data: &[u8], places: &[vicerpf_core::platform::Place], total: u64, n: u64, s: u64) -> Vec<u8> {
    let mut own = vec![0u8; total as usize];
    for p in places {
        let at = (p.off * n + p.len * s) as usize;
        own[p.off as usize..(p.off + p.len) as usize].copy_from_slice(&data[at..at + p.len as usize]);
    }
    own
}

/// An array or a cube map of a store as DDS: every slice (cube faces +X, -X, +Y, -Y, +Z, -Z) with its levels,
/// bcpack-rs's decoding and layout. texture.rs lays out one slice only.
pub fn slices_dds(up: &(bcpack::ttpf::Store, Vec<bcpack::ttpf::Texture>), hash: u64) -> Result<Vec<u8>> {
    let tex = up.1.iter().find(|x| x.hash == hash).context("bcpack-rs does not list the texture")?;
    ensure!((1..=2048).contains(&tex.array_size), "{} slices", tex.array_size);
    let (window, quads) = (bcpack::bc1::Window::default_table(), bcpack::bc1::QuadTable::default_table());
    let surfaces = bcpack::TextureDecoder::new(&up.0, &window, &quads).subresources(tex)?;
    let m = surfaces.first().and_then(|l| l.first()).context("no slices")?;
    let chains: Vec<Vec<&[u8]>> = surfaces.iter().map(|l| l.iter().map(|m| m.blocks.as_slice()).collect()).collect();
    let refs: Vec<&[&[u8]]> = chains.iter().map(Vec::as_slice).collect();
    Ok(bcpack::ttpf::dds_subresources(&refs, m.width, m.height, tex.dxgi, tex.is_cube())?)
}

/// Whether vicerpf reads `t` of a store of `platform`: one slice, a tile mode the platform lays out (0 to 3
/// on Xbox Series), a format whose elements texture.rs lays out in that tile mode. The stores' other
/// textures (arrays, cube maps, and pixel formats of 2, 4 and 8 bytes in 64 KiB tiles, whose patterns are
/// not known) are not read.
fn readable(platform: &Platform, t: &bcpack::ttpf::Texture) -> bool {
    let f = (platform.format)(t.dxgi as u8);
    t.array_size == 1 && f.bytes.zip((platform.tiling)(t.tile_mode as u8)).is_some_and(|(b, tl)| (tl.pattern)(b, f.block).is_some())
}

/// The hash a file stem names: 16 hex digits (also as the last part after a label, as `convert` writes a
/// labelled texture: `jet.sticker_3.38bd28950eaed980`), or a name (its name64, the store's key).
pub(crate) fn key(stem: &str) -> u64 {
    let last = stem.rsplit('.').next().unwrap_or(stem);
    match u64::from_str_radix(last, 16) {
        Ok(h) if last.len() == 16 => h,
        _ => vicerpf_core::hash::name64(stem),
    }
}

/// A texture's new chunks.
pub struct Edit {
    pub hash: u64,
    /// its chunk words; empty for a texture the store did not have (`new`)
    k: Range<usize>,
    /// an added texture: its donor's descriptor and the virtual length of each chunk
    new: Option<([u8; 16], Vec<u64>)>,
    codec: u64,
    chunks: Vec<Vec<u8>>,
    /// level 0's elements as they now are (texture.rs), for reading the store back
    level0: Vec<u8>,
    /// the member it comes from (the last file of the texture)
    file: String,
    /// a texture the store has, given at another size: written as an added one, its old entry replaced
    replaces: bool,
    /// its picture has half see-through pixels and its format, BC1, none: the smallest larger size with a form that keeps them
    hard: Option<Option<(u32, u32)>>,
}

impl Edit {
    /// The member that adds a texture the store did not have; None for a replacement.
    pub fn added(&self) -> Option<&str> {
        self.new.as_ref().filter(|_| !self.replaces).map(|_| self.file.as_str())
    }
}

/// The width and height that the file of a texture gives, a `.dds` or a PNG by its `name`, and the DXGI format of a DDS.
fn file_form((name, path): &(String, PathBuf)) -> Result<(u32, u32, Option<u32>)> {
    let b = std::fs::read(path)?;
    if name.to_ascii_lowercase().ends_with(".dds") {
        let d = texture::dds_form(&b, "")?;
        return Ok((d.width, d.height, Some(d.dxgi)));
    }
    let p = texture::read_png(&b)?;
    Ok((p.width, p.height, None))
}

/// ` in DXGI format 83`, for a DDS.
fn in_format(dxgi: Option<u32>) -> String {
    dxgi.map_or_else(String::new, |f| format!(" in DXGI format {f}"))
}

/// The textures `files` (`<texture>.png` or `.dds`, in mod order: a later file of one texture wins)
/// replace, as new chunks: zlib, or stored when `stored`. A texture whose image is already its level 0
/// (a DDS: whose bytes are already its levels') gets none, unless `stored` (`mod live` then writes its
/// edits in place). Two files for one texture in one folder are an error. Errors name the file's member.
pub fn edits(st: &Store, files: &[(String, PathBuf)], stored: bool) -> (Vec<Edit>, Vec<String>) {
    let (edits, errors) = edits_or_errors(st, files, stored);
    (edits, errors.iter().map(|(f, e)| format!("{f}: {e:#}")).collect())
}

/// `edits`, with each error as (the file's name, its cause).
fn edits_or_errors(st: &Store, files: &[(String, PathBuf)], stored: bool) -> (Vec<Edit>, Vec<(String, anyhow::Error)>) {
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    let mut by: Vec<(u64, Vec<&(String, PathBuf)>)> = Vec::new();
    for f in files {
        let Some(stem) = f.0.rsplit_once('.').filter(|x| ["png", "dds"].contains(&x.1.to_ascii_lowercase().as_str())).map(|x| x.0) else {
            errors.push((f.0.clone(), anyhow!("a texture of a store is replaced by a .png or a .dds")));
            continue;
        };
        let hash = key(stem);
        match by.iter_mut().find(|b| b.0 == hash) {
            Some(b) => b.1.push(f),
            None => by.push((hash, vec![f])),
        }
    }
    // in the order of the files, the errors too
    let mut jobs = Vec::new();
    for (hash, fs) in by {
        // a texture the store does not have is added, in the form of one of its size (`donor`)
        let (t, new, replaces) = match st.textures.iter().find(|t| t.hash == hash) {
            // a file of another size than the texture's takes the form of one of its new size, as an added one does
            Some(t) => match file_form(fs.last().unwrap()) {
                Ok((w, h, dxgi)) if (w, h) != (t.width, t.height) => match st.donor(w, h, dxgi) {
                    Some(d) => (d, true, true),
                    None => {
                        jobs.push(Err((fs.last().unwrap().0.clone(), anyhow!("texture {hash:016x} is {} x {}; at {w} x {h} it takes the form of a texture of that size{}, and {} has none vicerpf reads", t.width, t.height, in_format(dxgi), st.path.display()))));
                        continue;
                    }
                },
                _ => (t, false, false),
            },
            None => {
                let f = fs.last().unwrap();
                // a store named `_<i>_<n>` holds the textures whose hash & n is i (docs/FORMAT.md, the index reader)
                let stem = st.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let mut split = stem.rsplitn(3, '_');
                if let (Some(n), Some(i), Some(base)) = (split.next(), split.next(), split.next()) {
                    if let (Ok(n), Ok(i)) = (n.parse::<u64>(), i.parse::<u64>()) {
                        if n.checked_add(1).is_some_and(u64::is_power_of_two) && i <= n && hash & n != i {
                            jobs.push(Err((f.0.clone(), anyhow!("texture {hash:016x} belongs in {base}_{}_{n}.ttpf: {stem}.ttpf holds only the textures whose hash & {n} is {i}", hash & n))));
                            continue;
                        }
                    }
                }
                let (w, h, dxgi) = match file_form(f).with_context(|| format!("reading {}", f.1.display())) {
                    Ok(p) => p,
                    Err(e) => {
                        jobs.push(Err((f.0.clone(), e)));
                        continue;
                    }
                };
                match st.donor(w, h, dxgi) {
                    Some(d) => (d, true, false),
                    None => {
                        jobs.push(Err((f.0.clone(), anyhow!("{} has no texture {hash:016x}, and none of {w} x {h}{} vicerpf reads to take a new one's form from", st.path.display(), in_format(dxgi)))));
                        continue;
                    }
                }
            }
        };
        if let Some((a, b)) = fs.iter().enumerate().find_map(|(i, a)| fs[i + 1..].iter().find(|b| b.1.parent() == a.1.parent()).map(|b| (a, b))) {
            jobs.push(Err((b.0.clone(), anyhow!("two files for texture {hash:016x} in one folder ({}, {}); only one can be applied", a.1.display(), b.1.display()))));
            continue;
        }
        jobs.push(Ok((hash, fs, t, new, replaces)));
    }
    // packing one takes seconds, so they are made side by side, at most 8 at once: a 4096 x 4096 one can take 350 MB
    let one = |hash: u64, fs: &[&(String, PathBuf)], t: &bcpack::ttpf::Texture, new: bool, replaces: bool| -> Result<Option<Edit>> {
        let (mut tex, k) = st.texture(t)?;
        let (mut changed, mut soft) = (false, false);
        for (m, p) in fs {
            let file = std::fs::read(p)?;
            let mut bytes = tex.data.clone();
            changed |= if m.to_ascii_lowercase().ends_with(".dds") {
                soft = false;
                texture::replace_dds(&mut bytes, &tex, &texture::read_dds(&tex, &file).with_context(|| format!("reading {}", p.display()))?)?
            } else {
                let img = texture::read_png(&file).with_context(|| format!("reading {}", p.display()))?;
                soft = img.half_clear();
                texture::replace(&mut bytes, &tex, &img)?
            };
            tex.data = bytes;
        }
        if !changed && !stored && !new {
            return Ok(None);
        }
        let level0 = texture::level0(&tex)?;
        let mut chunks = Vec::new();
        let mut at = 0;
        for k in k.clone() {
            let piece = &tex.data[at..at + (vstart(st.words[k + 1]) - vstart(st.words[k])) as usize];
            at += piece.len();
            chunks.push(if stored {
                piece.to_vec()
            } else {
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
                z.write_all(piece)?;
                z.finish()?
            });
        }
        let new = new.then(|| {
            let i = 16 + 16 * t.index;
            (st.index[i..i + 16].try_into().unwrap(), k.clone().map(|k| vstart(st.words[k + 1]) - vstart(st.words[k])).collect())
        });
        let k = if new.is_some() { 0..0 } else { k };
        Ok(Some(Edit { hash, k, new, codec: if stored { 0 } else { ZLIB }, chunks, level0, file: fs.last().unwrap().0.clone(), replaces, hard: (soft && (70..=72).contains(&t.dxgi)).then(|| st.soft_size(t.width, t.height)) }))
    };
    let all = || -> Vec<_> {
        jobs.into_par_iter()
            .map(|job| {
                let (hash, fs, t, new, replaces) = job?;
                one(hash, &fs, t, new, replaces).map_err(|e| (fs.last().unwrap().0.clone(), e))
            })
            .collect()
    };
    let made = match rayon::ThreadPoolBuilder::new().num_threads(rayon::current_num_threads().min(8)).build() {
        Ok(pool) => pool.install(all),
        Err(_) => all(),
    };
    for m in made {
        match m {
            Ok(e) => out.extend(e),
            Err(e) => errors.push(e),
        }
    }
    out.sort_by_key(|e| e.k.start);
    (out, errors)
}

/// A warning for each of `edits` that adds a texture: a misspelt name adds one too, and nothing reads it.
pub fn added(edits: &[Edit]) -> Vec<String> {
    edits.iter().filter(|e| !e.replaces).filter_map(|e| Some(format!("{}: no such texture, so it is added as {:016x}; the game reads it only where something names it", e.added()?, e.hash))).collect()
}

/// A warning for each of `edits` whose picture is half see-through in a format that is not (BC1).
pub fn hardened(edits: &[Edit]) -> Vec<String> {
    let size = |s: Option<(u32, u32)>| s.map_or(String::new(), |(w, h)| format!("; saved at {w} x {h} it keeps them"));
    edits.iter().filter_map(|e| Some(format!("{}: it has half see-through pixels, but at its size it is stored as BC1, where each pixel is solid or clear{}", e.file, size(e.hard?)))).collect()
}

/// `st` with `edits` (from `edits`) into `out`: the header, table and index as they were but for the
/// chunk words (unless a texture is added: see `added_head`), every chunk in table order, each one not
/// replaced copied as it is. Refused: a store of 4 GiB or more, more than 65,535 textures, a virtual
/// space of 8 GiB or more.
pub fn write(st: &Store, edits: &[Edit], out: &mut dyn Write) -> Result<()> {
    write_or_check(st, edits, Some(out))
}

/// What `write` would refuse (`mod check`), with no chunk read or written.
pub fn check(st: &Store, edits: &[Edit]) -> Result<()> {
    write_or_check(st, edits, None)
}

fn write_or_check(st: &Store, edits: &[Edit], out: Option<&mut dyn Write>) -> Result<()> {
    ensure!(!st.plain, "vicerpf does not write PS5 texture stores yet");
    let n = st.words.len();
    let mut words = st.words.clone();
    let mut f = std::fs::File::open(&st.path)?;
    let mut head = read_at(&mut f, 0, off(st.words[1]) as usize)?;
    let adds: Vec<&Edit> = edits.iter().filter(|e| e.new.is_some()).collect();
    if !adds.is_empty() {
        head = added_head(st, &head, &adds)?;
    }
    let mut pos = head.len() as u64;
    let mut plan: Vec<std::result::Result<Range<u64>, (usize, usize)>> = Vec::new(); // a copy, or (edit, chunk)
    let mut k = 1;
    while k < n - 1 {
        if let Some((i, e)) = edits.iter().enumerate().find(|(_, e)| e.k.start == k) {
            for (j, c) in e.chunks.iter().enumerate() {
                let w = st.words[k + j];
                let end = pos + c.len() as u64;
                // the chunks after keep their place within a 4 KiB page
                let pad = off(st.words[k + j + 1]).wrapping_sub(end) & 0xFFF;
                words[k + j] = (w & 0x000F_FFFF_C000_0000) | pad << 52 | e.codec << 26 | pos >> 8;
                plan.push(Err((i, j)));
                pos = end + pad;
            }
            k = e.k.end;
        } else {
            let w = st.words[k];
            words[k] = (w & !0xFF_FFFF) | pos >> 8;
            let len = off(st.words[k + 1]) - off(w);
            match plan.last_mut() {
                Some(Ok(r)) if r.end == off(w) => r.end += len,
                _ => plan.push(Ok(off(w)..off(w) + len)),
            }
            pos += len;
            k += 1;
        }
    }
    // added textures: their chunks after the last, at the end of the virtual space too, in `adds` order (the order `added_head` gives their pages)
    let mut v = vstart(st.words[n - 1]);
    let mut tail = Vec::new();
    for e in &adds {
        for (c, vlen) in e.chunks.iter().zip(&e.new.as_ref().unwrap().1) {
            let pad = (c.len() as u64).next_multiple_of(256) - c.len() as u64;
            tail.push((v >> 12) << 30 | pad << 52 | e.codec << 26 | pos >> 8);
            pos += c.len() as u64 + pad;
            v += vlen;
        }
    }
    ensure!(pos < 1 << 32, "the store would be {pos} bytes: the game reads a store's offsets in 32 bits");
    ensure!(v >> 12 < 1 << 21, "the store's virtual space would pass 8 GiB");
    words.truncate(n - 1);
    words.extend(&tail);
    words.push((st.words[n - 1] & !0x000F_FFFF_C0FF_FFFF) | (v >> 12) << 30 | pos >> 8);
    if !adds.is_empty() {
        words[0] = (st.words[0] & !0xFFFF_FFFF) | index_at(words.len()) >> 8;
        head[4..8].copy_from_slice(&(words.len() as u32).to_le_bytes());
        let h = u64::from_le_bytes(head[8..16].try_into().unwrap());
        head[8..16].copy_from_slice(&((h & !0xFF_FFFF_FFFF) | v).to_le_bytes());
    }
    for (i, w) in words.iter().enumerate() {
        head[0x10 + 8 * i..0x18 + 8 * i].copy_from_slice(&w.to_le_bytes());
    }
    let Some(out) = out else { return Ok(()) };
    out.write_all(&head)?;
    for p in plan {
        match p {
            Ok(r) => {
                f.seek(SeekFrom::Start(r.start))?;
                let n = std::io::copy(&mut (&mut f).take(r.end - r.start), out)?;
                ensure!(n == r.end - r.start, "{} ended early", st.path.display());
            }
            Err((i, j)) => {
                let (e, c) = (&edits[i], &edits[i].chunks[j]);
                out.write_all(c)?;
                out.write_all(&vec![0; (off(words[e.k.start + j + 1]) - off(words[e.k.start + j])) as usize - c.len()])?;
            }
        }
    }
    for c in adds.iter().flat_map(|e| &e.chunks) {
        out.write_all(c)?;
        out.write_all(&vec![0; (c.len() as u64).next_multiple_of(256) as usize - c.len()])?;
    }
    Ok(())
}

/// Where the index goes after a table of `n` words: the game reads the 16 bytes after the table too
/// (0x140F435F0), and the index starts on 256 bytes (word 0's offset is in 256-byte units).
fn index_at(n: usize) -> u64 {
    (0x10 + 8 * n as u64 + 16).next_multiple_of(256)
}

/// The bytes before the first chunk of `st` with `adds` in: the table with room for their chunk words
/// (filled by `write`), the index with their descriptors and hashes put in hash order (the game finds a
/// texture by its hash among them in order, 0x143BDD932), its count, and the bytes after the hashes as
/// they were: what the index's +0x0C sizes (the reader skips it, 0x143BDD5F4) and what follows up to the
/// first chunk (not read by the game's readers named in docs/FORMAT.md). The head grows by whole 4 KiB, so
/// every chunk keeps its place within a page. An added texture's descriptor is its donor's with its own
/// virtual page in d2's bits 0 to 20; the pages follow the store's end in `adds` order.
fn added_head(st: &Store, head: &[u8], adds: &[&Edit]) -> Result<Vec<u8>> {
    let n = st.words.len() + adds.iter().map(|e| e.chunks.len()).sum::<usize>();
    let at = ((st.words[0] & 0xFFFF_FFFF) << 8) as usize;
    let count = st.textures.len();
    let after = at + 16 + 24 * count;
    let mut descs: Vec<([u8; 16], u64)> = (0..count)
        .map(|i| (st.index[16 + 16 * i..32 + 16 * i].try_into().unwrap(), u64::from_le_bytes(st.index[16 + 16 * count + 8 * i..][..8].try_into().unwrap())))
        .collect();
    let mut v = vstart(st.words[st.words.len() - 1]);
    for e in adds {
        let (d, vlens) = e.new.as_ref().unwrap();
        match descs.iter().position(|x| x.1 == e.hash) {
            // a texture given at another size: its old entry goes, its old chunks stay unread
            Some(i) if e.replaces => drop(descs.remove(i)),
            Some(_) => bail!("texture {:016x} is in the store already", e.hash),
            None => {}
        }
        let mut d = *d;
        let d2 = u32::from_le_bytes(d[8..12].try_into().unwrap());
        d[8..12].copy_from_slice(&((d2 & !0x1F_FFFF) | (v >> 12) as u32).to_le_bytes());
        descs.push((d, e.hash));
        v += vlens.iter().sum::<u64>();
    }
    descs.sort_by_key(|x| x.1);
    ensure!(descs.len() <= 0xFFFF, "a store holds at most 65,535 textures (0x143BDD92B)");
    let mut out = head[..0x10].to_vec();
    out.resize(index_at(n) as usize, 0);
    out.extend_from_slice(&head[at..at + 16]);
    out[index_at(n) as usize + 8..][..4].copy_from_slice(&(descs.len() as u32).to_le_bytes());
    descs.iter().for_each(|x| out.extend_from_slice(&x.0));
    descs.iter().for_each(|x| out.extend_from_slice(&x.1.to_le_bytes()));
    out.extend_from_slice(&head[after..]);
    let first = head.len();
    out.resize(first + (out.len().saturating_sub(first)).next_multiple_of(0x1000), 0);
    Ok(out)
}

/// A store just written, read back: its tables as the game reads them, and each replaced texture's
/// level 0 the elements written, and, where it has a PNG form, the pixels `convert` reads (through
/// bcpack-rs for the block formats).
pub fn read_back(path: &Path, edits: &[Edit]) -> Result<()> {
    let st = Store::open(path)?;
    for e in edits {
        let t = st.textures.iter().find(|t| t.hash == e.hash).context("a replaced texture is missing")?;
        let (tex, _) = st.texture(t)?;
        let lv0 = texture::level0(&tex)?;
        ensure!(lv0 == e.level0, "texture {:016x} does not read back as written", e.hash);
        if let Ok(px) = texture::pixels(&tex, &lv0) {
            ensure!(texture::read_png(&st.png(t)?)? == px, "texture {:016x} does not read back as written", e.hash);
        }
    }
    Ok(())
}

/// `mod live`: what `files` change in the store `rebuilt` (packed by `mod live` in stored chunks, so a
/// texture's size never changes), as `write_in_place` takes it: (where in the file, the bytes).
pub fn in_place(rebuilt: &Path, files: &[(String, PathBuf)]) -> Result<Vec<(u64, Vec<u8>)>> {
    let st = Store::open(rebuilt)?;
    let (edits, mut errors) = edits_or_errors(&st, files, true);
    // `mod live` tries again when the system refused a file, so that error is the one kept as the cause
    errors.sort_by_key(|(_, e)| {
        e.chain()
            .filter_map(|c| c.downcast_ref::<std::io::Error>())
            .any(|e| e.raw_os_error().is_some() && e.kind() != std::io::ErrorKind::NotFound)
    });
    if let Some((f, e)) = errors.pop() {
        let others: String = errors.iter().map(|(f, e)| format!("{f}: {e:#}; ")).collect();
        return Err(e.context(format!("{others}{f}")));
    }
    if let Some(e) = edits.iter().find(|e| e.replaces) {
        let size = st.textures.iter().find(|t| t.hash == e.hash).map_or(String::new(), |t| format!("{} x {}", t.width, t.height));
        bail!("{}: texture {:016x} is {size} in the archive the game has open, and mod live writes only a picture of that size: save it at that size, or stop the game and run mod live again", e.file, e.hash);
    }
    ensure!(edits.iter().all(|e| e.new.is_none()), "a texture the store does not have is added by mod pack, not live: run mod live again");
    let mut writes = Vec::new();
    for e in edits {
        ensure!(e.k.clone().all(|k| codec(st.words[k]) == 0), "texture {:016x} is not stored for live edits in {}: run mod live again", e.hash, rebuilt.display());
        writes.extend(e.k.map(|k| off(st.words[k])).zip(e.chunks));
    }
    Ok(writes)
}

/// Writes what `in_place` gave into the store `rebuilt`.
pub fn write_in_place(rebuilt: &Path, writes: &[(u64, Vec<u8>)]) -> Result<()> {
    let mut f = std::fs::OpenOptions::new().write(true).open(rebuilt).with_context(|| format!("opening {}", rebuilt.display()))?;
    for (at, c) in writes {
        f.seek(SeekFrom::Start(*at))?;
        f.write_all(c)?;
    }
    f.sync_data()?;
    Ok(())
}

/// `verify` of a store: its tables, and every texture vicerpf reads starting and ending on a chunk. With
/// `data` also that each one's chunks decode.
pub fn verify(path: &Path, data: bool) -> Result<Vec<String>> {
    let st = Store::open(path)?;
    let mut problems = Vec::new();
    for t in st.textures.iter().filter(|t| readable(st.platform, t)) {
        let read = if data { st.texture(t).map(drop) } else { st.layout(t).map(drop) };
        if let Err(e) = read {
            problems.push(format!("texture {:016x} ({}x{}, {} levels, DXGI {}, tile mode {}): {e:#}", t.hash, t.width, t.height, t.mips, t.dxgi, t.tile_mode));
        }
    }
    Ok(problems)
}

/// The store a mod path goes into, and the texture file in it: (`data/ttdb/ui/x.ttpf`, `tex.png`).
pub fn split(rel: &str) -> Option<(&str, &str)> {
    let (store, member) = rel.rsplit_once('/')?;
    store.to_ascii_lowercase().ends_with(".ttpf").then_some((store, member))
}

