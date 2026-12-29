//! Textures: texture dictionaries (`.ztd` resources) and RDS5 texture stores (`.ttpf`) to PNG or DDS.
//!
//! The detiling below and the Gfx10 mip chain (in `vicerpf_core::platform`) are from bcpack-rs by
//! Ahmet Dedeler (https://github.com/Ahmet-Dedeler/bcpack-rs, src/ttpf.rs, MIT OR Apache-2.0), which keeps them
//! private for formats other than BC1; here they also take 1x1 elements (uncompressed pixels).
//! BCn blocks are decoded to pixels, and BCPack stores read, by bcpack-rs itself.
//!
//! A dictionary (resource type `ztd`) is a pgDictionary in the virtual block (pointers 0x50000000 +
//! offset) of grcTexture headers whose pixels sit in the physical block (0x60000000 + offset), the
//! layout ViceViewerVI documents for the PS5 build. On Xbox every texture seen uses tile mode 5:
//! Gfx10 4 KiB tiles. The 2- and 4-byte element patterns were found from the data: of every way to
//! assign the tile's address bits to x and y, they are the ones that give smooth images (heightmaps,
//! shore-wave data), with their sizes matching the stored ones. The tile modes, their patterns and mip
//! chain, and the format codes are the platform's (`vicerpf_core::platform`).

use anyhow::{bail, ensure, Context, Result};
use bcpack::pixels;
use vicerpf_core::platform::{Format, Place, Platform};

/// Same marker vicerpf's convert path uses for layouts it does not read.
#[derive(Debug)]
#[allow(dead_code)] // Kept for upstream conversion helpers.
pub(crate) struct NotRead(pub &'static str);

impl std::fmt::Display for NotRead {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("not converted")
    }
}

impl std::error::Error for NotRead {}

/// One texture of a dictionary.
pub struct Texture {
    /// Exact name-record key when the resource stores a hash instead of text.
    pub name_hash: Option<u64>,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    /// +0x3E: 1 a texture or an array of them, 2 cube maps (faces +X, -X, +Y, -Y, +Z, -Z), 3 a volume.
    pub kind: u8,
    pub levels: u32,
    /// What the format code (+0x3F) stands for on `platform`.
    pub format: Format,
    pub tile_mode: u8,
    pub platform: &'static Platform,
    /// The texture's stored bytes (all levels), from the physical block.
    pub data: Vec<u8>,
    /// Where `data` starts in the entry.
    pub at: usize,
}

fn u16_(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("texture dictionary: read past the end")?.try_into()?))
}
fn u32_(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("texture dictionary: read past the end")?.try_into()?))
}
fn u64_(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("texture dictionary: read past the end")?.try_into()?))
}

/// Whether `d` is a texture dictionary without textures, as some of the game's are: its header points to its block map,
/// and its counts and lists are all zero.
pub fn empty_dictionary(d: &[u8], virt: usize) -> bool {
    let map = u64_(d, 8).is_ok_and(|p| (0x5000_0040..0x5000_0000 + virt as u64).contains(&p));
    map && d.get(0x20..0x40).is_some_and(|l| l.iter().all(|&b| b == 0))
}

/// The textures of a decoded `.ztd` entry of `platform` whose virtual block is `virt` bytes.
pub fn dictionary(platform: &'static Platform, d: &[u8], virt: usize) -> Result<Vec<Texture>> {
    dictionary_at(platform, d, virt, 0)
}

/// Read an embedded dictionary without rebasing resource pointers or physical data.
pub fn dictionary_at(platform: &'static Platform, d: &[u8], virt: usize, base: usize) -> Result<Vec<Texture>> {
    ensure!(virt <= d.len(), "virtual block past the end");
    let v = |p: u64| -> Result<usize> {
        ensure!((0x5000_0000..0x5000_0000 + virt as u64).contains(&p), "pointer 0x{p:x} is not in the virtual block");
        Ok((p - 0x5000_0000) as usize)
    };
    let n = u16_(d, base + 0x38)? as usize;
    if n == 0 {
        return Ok(Vec::new());
    }
    ensure!(u16_(d, base + 0x28)? as usize == n, "hash and texture counts differ");
    let texs = v(u64_(d, base + 0x30)?)?;
    let mut out = Vec::with_capacity(n);
    // headers may name the same pixels and names: how much all of them together may copy, so a small file stays small
    let mut left = d.len().saturating_mul(8);
    for i in 0..n {
        let t = v(u64_(d, texs + 8 * i)?)?;
        let (width, height) = (u16_(d, t + 0x38)? as u32, u16_(d, t + 0x3A)? as u32);
        let code = *d.get(t + 0x3F).context("short texture header")?;
        let elems = u32_(d, t + 8)? as usize;
        let size = elems.checked_mul(u16_(d, t + 0xC)? as usize & 0xFFF).context("texture size overflow")?;
        let data = u64_(d, t + 0x18)?;
        ensure!(data >= 0x6000_0000, "texture {i}: pixels not in the physical block");
        let at = virt.checked_add((data - 0x6000_0000) as usize).with_context(|| format!("texture {i}: pixels past the end"))?;
        let np = u64_(d, t + 0x30)?;
        let name = if np == 0 {
            String::new()
        } else {
            let s = d.get(v(np)? + 8..).with_context(|| format!("texture {i}: its name is past the end"))?;
            let s = s.split(|&b| b == 0).next().unwrap_or_default();
            left = left.checked_sub(s.len()).context("the textures' names take up more than the file could hold")?;
            String::from_utf8_lossy(s).into_owned()
        };
        let pixels = at.checked_add(size).and_then(|end| d.get(at..end)).with_context(|| format!("texture {i}: pixels past the end"))?;
        left = left.checked_sub(size).context("the textures' pixels take up more than the file could hold")?;
        out.push(Texture {
            name_hash: (np != 0).then(|| v(np).ok().and_then(|p| u64_(d, p + 8).ok())).flatten(),
            name: if name.is_empty() { format!("0x{:08x}", u32_(d, v(u64_(d, base + 0x20)?)? + 4 * i)?) } else { name },
            width,
            height,
            depth: (u16_(d, t + 0x3C)? as u32).max(1),
            kind: *d.get(t + 0x3E).context("short texture header")?,
            levels: (*d.get(t + 0x42).context("short texture header")?).max(1) as u32,
            format: (platform.format)(code),
            tile_mode: *d.get(t + 0x40).context("short texture header")?,
            platform,
            data: pixels.to_vec(),
            at,
        });
    }
    Ok(out)
}

/// Stored level bytes -> its elements, row-major and cropped (bcpack-rs `detile`).
fn detile(data: &[u8], p: &Place, pat: &str, elem: usize) -> Vec<u8> {
    let (pw, ph) = (p.pw as usize, p.ph as usize);
    let order = bcpack::ttpf::untile_order(data.len() / elem, pw, ph, pat);
    let mut lin = vec![0u8; pw * ph * elem];
    for (i, d) in order.iter().enumerate() {
        if let Some(d) = d {
            lin[d * elem..d * elem + elem].copy_from_slice(&data[i * elem..i * elem + elem]);
        }
    }
    let (w, h, ox, oy) = (p.w as usize, p.h as usize, p.ox as usize, p.oy as usize);
    let mut out = Vec::with_capacity(w * h * elem);
    for y in oy..oy + h {
        out.extend_from_slice(&lin[(y * pw + ox) * elem..(y * pw + ox + w) * elem]);
    }
    out
}

/// The places of `t`'s levels, its tile pattern and its bytes an element. The level layout must account
/// for exactly the stored bytes, which checks the tile pattern and mip rules against the data.
fn chain(t: &Texture) -> Result<(Vec<Place>, &'static str, usize)> {
    let tiling = (t.platform.tiling)(t.tile_mode).with_context(|| format!("tile mode {} is not supported", t.tile_mode))?;
    if t.depth != 1 {
        return Err(anyhow::Error::new(NotRead("array and volume textures")).context(format!("arrays and volumes ({} slices) are not read", t.depth)));
    }
    let elem = t.format.bytes.with_context(|| format!("DXGI format {} is not supported", t.format.dxgi))?;
    let block = t.format.block;
    let pat = (tiling.pattern)(elem, block).with_context(|| format!("no tile pattern for DXGI format {}", t.format.dxgi))?;
    let (levels, total) = (tiling.mips)(pat, elem as u64, if block { 4 } else { 1 }, t.width, t.height, t.levels)
        .context("unsupported mip layout")?;
    ensure!(total == t.data.len() as u64, "mip layout ({total} bytes) does not match the stored {} bytes", t.data.len());
    Ok((levels, pat, elem))
}

/// Where each level of `t` lies in its stored bytes, level 0 first: (offset, length). Levels in one mip-tail tile share it.
pub fn level_places(t: &Texture) -> Result<Vec<(u64, u64)>> {
    Ok(chain(t)?.0.iter().map(|p| (p.off, p.len)).collect())
}

/// Every level of `t`, level 0 first, detiled: each level's elements row-major.
pub fn levels(t: &Texture) -> Result<Vec<Vec<u8>>> {
    let (levels, pat, elem) = chain(t)?;
    Ok(levels.iter().map(|p| detile(&t.data[p.off as usize..(p.off + p.len) as usize], p, pat, elem)).collect())
}

/// Every slice of `t` (one, unless it is an array or cube maps), each with its levels as `levels` gives them.
/// An array's slices follow one another, each with its whole chain: of weapon_blood_map's five, read that way
/// slice 1 is the smoother by far (`slice_order_of_dictionary_arrays`). Volumes are not read: their slices
/// take less room than as many textures, so their tiles are laid out in three dimensions.
pub fn slices(t: &Texture) -> Result<Vec<Vec<Vec<u8>>>> {
    if t.depth == 1 {
        return Ok(vec![levels(t)?]);
    }
    if t.kind == 3 {
        // shortcut: volumes of one level and 8-byte pixels only (112 of the game's 120); the others' tiles did not
        // show one pattern (`volume_tile_pattern`): find theirs when a mod needs one
        if t.levels == 1 && t.format.bytes == Some(8) && !t.format.block {
            return volume(t);
        }
        return Err(anyhow::Error::new(NotRead("volume textures")).context(format!("volumes ({} slices, {} levels, DXGI {}) are not read, but for ones of one level and 8-byte pixels", t.depth, t.levels, t.format.dxgi)));
    }
    let n = t.depth as usize;
    ensure!(t.data.len() % n == 0, "{} bytes for {n} slices", t.data.len());
    t.data
        .chunks(t.data.len() / n)
        .map(|d| levels(&Texture { name: String::new(), depth: 1, data: d.to_vec(), ..*t }))
        .collect()
}

/// The 4 KiB tile of a volume of 8-byte pixels: 8 x 8 x 8 of them, the address bits x, z, y in turn from the lowest
/// (3D Morton order). Of the game's 112 such volumes (DXGI 10, the 17-cubed colour tables among them), every one
/// is smoothest read this way (`volume_tile_pattern`); the tiles go in x, then y, then z.
const VOLUME_8: &str = "xzyxzyxzy";

/// A volume of one level and 8-byte pixels as its depth slices, each a level of `width` x `height` row-major.
fn volume(t: &Texture) -> Result<Vec<Vec<Vec<u8>>>> {
    let (w, h, d) = (t.width as usize, t.height as usize, t.depth as usize);
    let (nx, ny, nz) = (w.div_ceil(8), h.div_ceil(8), d.div_ceil(8));
    ensure!(t.data.len() == nx * ny * nz * 4096, "{} bytes for a volume of {w} x {h} x {d} in 4 KiB tiles of 8 x 8 x 8", t.data.len());
    let at = |x: usize, y: usize, z: usize| {
        let tile = ((z / 8) * ny + y / 8) * nx + x / 8;
        let (mut c, mut o) = ([x % 8, z % 8, y % 8], 0);
        for (i, k) in VOLUME_8.bytes().map(|b| match b { b'x' => 0, b'z' => 1, _ => 2 }).enumerate() {
            o |= (c[k] & 1) << i;
            c[k] >>= 1;
        }
        tile * 4096 + o * 8
    };
    Ok((0..d).map(|z| vec![(0..h).flat_map(|y| (0..w).flat_map(move |x| t.data[at(x, y, z)..at(x, y, z) + 8].to_vec())).collect()]).collect())
}

/// Level 0 of `t`, detiled: its elements row-major.
pub fn level0(t: &Texture) -> Result<Vec<u8>> {
    let (levels, pat, elem) = chain(t)?;
    let p = &levels[0];
    Ok(detile(&t.data[p.off as usize..(p.off + p.len) as usize], p, pat, elem))
}

/// What an `Image`'s samples are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Px {
    /// 8-bit RGBA
    Rgba8,
    /// 16-bit grey, little-endian: the R16 formats
    Grey16,
    /// 16-bit RGBA, little-endian: R10G10B10A2 and R16G16_FLOAT, which 8 bits would not hold
    Rgba16,
}

impl Px {
    /// Channels a pixel, bytes a sample.
    fn shape(self) -> (usize, usize) {
        match self {
            Px::Rgba8 => (4, 1),
            Px::Grey16 => (1, 2),
            Px::Rgba16 => (4, 2),
        }
    }
}

//// Pixels of a level.
#[derive(Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub kind: Px,
    pub px: Vec<u8>,
}

impl Image {
    /// Whether more than 1 in 20 of its pixels are half see-through (alpha 16 to 239): glass or smoke, not the soft
    /// edge of a cutout. BC1 cannot hold them.
    pub fn half_clear(&self) -> bool {
        let (step, at) = match self.kind {
            Px::Rgba8 => (4, 3),
            Px::Rgba16 => (8, 7),
            Px::Grey16 => return false,
        };
        self.px.chunks_exact(step).filter(|p| (16..240).contains(&p[at])).count() * 20 > self.px.len() / step
    }
}

/// The `w` x `h` elements `lv` of DXGI format `dxgi` as pixels. A format of fewer channels fills the
/// others: R8 and A8 as grey (A8's alpha in the grey), R8G8 and R16G16 with blue 0, all opaque. R16G16_FLOAT
/// keeps its bits as R16_FLOAT does in the grey; R10G10B10A2's samples are widened by repeating their
/// top bits, so that their top 10 (and 2) bits are the stored ones.
pub(crate) fn decode(dxgi: u32, w: u32, h: u32, lv: &[u8]) -> Result<Image> {
    let (kind, px) = match dxgi {
        53..=57 => (Px::Grey16, lv.to_vec()),
        27..=32 => (Px::Rgba8, lv.to_vec()),
        87..=93 => (Px::Rgba8, lv.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], if matches!(dxgi, 88 | 92 | 93) { 255 } else { p[3] }]).collect()),
        61 | 65 => (Px::Rgba8, lv.iter().flat_map(|&v| [v, v, v, 255]).collect()),
        49 => (Px::Rgba8, lv.chunks_exact(2).flat_map(|p| [p[0], p[1], 0, 255]).collect()),
        24 => {
            let px = lv.chunks_exact(4).flat_map(|p| {
                let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                let c = |s: u32| (v >> s & 0x3FF) as u16;
                [c(0) << 6 | c(0) >> 4, c(10) << 6 | c(10) >> 4, c(20) << 6 | c(20) >> 4, (v >> 30) as u16 * 0x5555]
            });
            (Px::Rgba16, px.flat_map(u16::to_le_bytes).collect())
        }
        34 => (Px::Rgba16, lv.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2], p[3], 0, 0, 255, 255]).collect()),
        11 => (Px::Rgba16, lv.to_vec()),
        d => {
            let (mode, signed) = pixels::mode_from_dxgi(d).with_context(|| format!("DXGI format {d} has no PNG form (written as DDS)"))?;
            let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
            (Px::Rgba8, pixels::blocks_to_rgba(mode, signed, lv, bw, bh, w as usize, h as usize)?)
        }
    };
    Ok(Image { width: w, height: h, kind, px })
}

/// Level 0 as pixels, when its format has a PNG form (not BC2, BC6H or the 16- and 32-bit floats of
/// more than one channel or one, DXGI 10 and 41).
pub fn pixels(t: &Texture, lv0: &[u8]) -> Result<Image> {
    decode(t.format.dxgi, t.width, t.height, lv0)
}

/// Decode only the best stored mip at or below the viewport cap, avoiding
/// full-resolution detiling and BC decompression for large model textures.
pub fn preview_pixels(t: &Texture, max_dim: u32) -> Result<(Image, u32)> {
    let (places, pat, elem) = chain(t)?;
    let mip = (0..places.len()).find(|&i| (t.width >> i.min(31)).max(t.height >> i.min(31)).max(1) <= max_dim.max(1)).unwrap_or(places.len() - 1);
    let p = &places[mip];
    let data = detile(&t.data[p.off as usize..(p.off + p.len) as usize], p, pat, elem);
    let image = decode(t.format.dxgi, (t.width >> mip.min(31)).max(1), (t.height >> mip.min(31)).max(1), &data)?;
    Ok((image, mip as u32))
}

/// Level 0 as PNG, in the form that keeps every stored bit: 16-bit grey for R16, 16-bit RGBA for
/// R10G10B10A2, 16-bit RGB for R16G16_FLOAT, 8-bit grey for R8 and A8, 8-bit RGB for R8G8, else 8-bit RGBA.
pub fn png(t: &Texture, lv0: &[u8]) -> Result<Vec<u8>> {
    use png::{BitDepth::*, ColorType::*};
    let img = pixels(t, lv0)?;
    // the channels written, of the image's
    let (color, depth, keep): (_, _, &[usize]) = match (img.kind, t.format.dxgi) {
        (Px::Grey16, _) => (Grayscale, Sixteen, &[0]),
        (Px::Rgba16, 34) => (Rgb, Sixteen, &[0, 1, 2]),
        (Px::Rgba16, _) => (Rgba, Sixteen, &[0, 1, 2, 3]),
        (Px::Rgba8, 61 | 65) => (Grayscale, Eight, &[0]),
        (Px::Rgba8, 49) => (Rgb, Eight, &[0, 1, 2]),
        (Px::Rgba8, _) => (Rgba, Eight, &[0, 1, 2, 3]),
    };
    let (ch, size) = img.kind.shape();
    let mut data = Vec::with_capacity(img.px.len() / ch * keep.len());
    for p in img.px.chunks_exact(ch * size) {
        for &c in keep {
            data.extend(p[c * size..(c + 1) * size].iter().rev()); // PNG's samples are big-endian
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(color);
        enc.set_depth(depth);
        enc.write_header()?.write_image_data(&data)?;
    }
    Ok(out)
}

/// The formats of more range than 0 to 1 that `hdr_png` shows: BC6H and the 16- and 32-bit floats.
pub fn is_hdr(dxgi: u32) -> bool {
    matches!(dxgi, 95 | 96 | 10 | 34 | 41 | 54)
}

/// Level 0 of an HDR texture (`is_hdr`) as a PNG to look at: its colours times 2^`ev` (stops of exposure),
/// tone mapped as bcpack-rs previews BC6H (Reinhard, x / (1 + x), then to the power 1/2.2), alpha opaque.
pub fn hdr_png(t: &Texture, lv0: &[u8], ev: f32) -> Result<Vec<u8>> {
    let (w, h) = (t.width as usize, t.height as usize);
    let f16 = |b: &[u8]| half::f16::from_le_bytes([b[0], b[1]]).to_f32();
    let f32_ = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let rgb: Vec<[f32; 3]> = match t.format.dxgi {
        95 | 96 => {
            // shortcut: bcpack-rs gives BC6H only tone mapped to 8 bits, which is undone here, so steps show in
            // the brightest values and 255 comes back as 254's (about 110); decode its halves if that matters
            let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
            let px = pixels::blocks_to_rgba(bcpack::format::Mode::Bc6h, t.format.dxgi == 96, lv0, bw, bh, w, h)?;
            let lin = |v: u8| {
                let l = (v.min(254) as f32 / 255.0).powf(2.2);
                l / (1.0 - l)
            };
            px.chunks_exact(4).map(|p| [lin(p[0]), lin(p[1]), lin(p[2])]).collect()
        }
        10 => lv0.chunks_exact(8).map(|p| [f16(&p[0..]), f16(&p[2..]), f16(&p[4..])]).collect(),
        34 => lv0.chunks_exact(4).map(|p| [f16(&p[0..]), f16(&p[2..]), 0.0]).collect(),
        54 => lv0.chunks_exact(2).map(|p| [f16(p); 3]).collect(),
        41 => lv0.chunks_exact(4).map(|p| [f32_(p); 3]).collect(),
        d => bail!("DXGI {d} ({}) is not an HDR format", dxgi_name(d)),
    };
    ensure!(rgb.len() >= w * h, "level 0 holds {} pixels, not {w} x {h}", rgb.len());
    let scale = 2f32.powf(ev);
    let map = |x: f32| {
        let x = (x * scale).max(0.0);
        let x = if x.is_finite() { x / (1.0 + x) } else { 1.0 };
        (x.powf(1.0 / 2.2) * 255.0).round() as u8
    };
    let px: Vec<u8> = rgb[..w * h].iter().flat_map(|c| [map(c[0]), map(c[1]), map(c[2]), 255]).collect();
    png(&Texture { format: (t.platform.format)(28), data: Vec::new(), name: String::new(), ..*t }, &px)
}

/// A PNG as `Image`: 16-bit grey stays 16-bit grey, other 16-bit images become 16-bit RGBA, 8-bit ones
/// 8-bit RGBA.
pub fn read_png(bytes: &[u8]) -> Result<Image> {
    let not = |e: png::DecodingError| anyhow::anyhow!("{e}: the file is not a whole PNG image (a JPEG, WebP or a damaged file?); save the image as PNG");
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().map_err(not)?;
    let mut buf = vec![0; r.output_buffer_size().context("PNG too large")?];
    let info = r.next_frame(&mut buf).map_err(not)?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let sixteen = info.bit_depth == png::BitDepth::Sixteen;
    if sixteen && info.color_type == png::ColorType::Grayscale {
        return Ok(Image { width: w, height: h, kind: Px::Grey16, px: buf.chunks_exact(2).flat_map(|p| [p[1], p[0]]).collect() });
    }
    let (kind, size) = if sixteen { (Px::Rgba16, 2) } else { (Px::Rgba8, 1) };
    // the channel each of R, G, B and A comes from; None: opaque
    let from = match info.color_type {
        png::ColorType::Rgba => [Some(0), Some(1), Some(2), Some(3)],
        png::ColorType::Rgb => [Some(0), Some(1), Some(2), None],
        png::ColorType::GrayscaleAlpha => [Some(0), Some(0), Some(0), Some(1)],
        png::ColorType::Grayscale => [Some(0), Some(0), Some(0), None],
        c => bail!("PNG colour type {c:?} is not supported"),
    };
    let mut px = Vec::with_capacity(w as usize * h as usize * 4 * size);
    for p in buf.chunks_exact(info.color_type.samples() * size) {
        for c in from {
            match c {
                Some(c) => px.extend(p[c * size..(c + 1) * size].iter().rev()),
                None => px.resize(px.len() + size, 255),
            }
        }
    }
    Ok(Image { width: w, height: h, kind, px })
}

/// `img` halved (box filter; an odd size repeats its last row or column).
pub(crate) fn half(img: &Image) -> Image {
    let (w, h) = ((img.width / 2).max(1), (img.height / 2).max(1));
    let (ch, size) = img.kind.shape();
    let sample = |x: u32, y: u32, c: usize| -> u32 {
        let (x, y) = (x.min(img.width - 1) as usize, y.min(img.height - 1) as usize);
        let o = ((y * img.width as usize + x) * ch + c) * size;
        if size == 2 { u16::from_le_bytes([img.px[o], img.px[o + 1]]) as u32 } else { img.px[o] as u32 }
    };
    let mut px = Vec::with_capacity(w as usize * h as usize * ch * size);
    for y in 0..h {
        for x in 0..w {
            for c in 0..ch {
                let (sx, sy) = (2 * x, 2 * y);
                let v = (sample(sx, sy, c) + sample(sx + 1, sy, c) + sample(sx, sy + 1, c) + sample(sx + 1, sy + 1, c) + 2) / 4;
                if size == 2 {
                    px.extend_from_slice(&(v as u16).to_le_bytes())
                } else {
                    px.push(v as u8)
                }
            }
        }
    }
    Image { width: w, height: h, kind: img.kind, px }
}

/// The elements (row-major) of `img` in DXGI format `dxgi`: the inverse of `decode` for the pixel formats.
fn encode(dxgi: u32, img: &Image) -> Result<Vec<u8>> {
    use block_compression::{encode::compress_rgba8, BC7Settings, CompressionVariant as V};
    // 8-bit RGBA (of 16-bit samples the top byte)
    let rgba = || -> Result<Vec<u8>> {
        Ok(match img.kind {
            Px::Rgba8 => img.px.clone(),
            Px::Rgba16 => img.px.chunks_exact(2).map(|s| s[1]).collect(),
            Px::Grey16 => bail!("a 16-bit grey image for an RGBA format"),
        })
    };
    // 16-bit RGBA (8-bit samples times 257)
    let rgba16 = || -> Result<Vec<u16>> {
        Ok(match img.kind {
            Px::Rgba16 => img.px.chunks_exact(2).map(|s| u16::from_le_bytes([s[0], s[1]])).collect(),
            Px::Rgba8 => img.px.iter().map(|&v| v as u16 * 257).collect(),
            Px::Grey16 => bail!("a 16-bit grey image for an RGBA format"),
        })
    };
    Ok(match dxgi {
        53..=57 if img.kind == Px::Grey16 => img.px.clone(),
        53..=57 => rgba16()?.chunks_exact(4).flat_map(|p| p[0].to_le_bytes()).collect(),
        27..=32 => rgba()?,
        11 => rgba16()?.iter().flat_map(|v| v.to_le_bytes()).collect(),
        87..=93 => rgba()?.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect(),
        61 | 65 => rgba()?.chunks_exact(4).map(|p| p[0]).collect(),
        49 => rgba()?.chunks_exact(4).flat_map(|p| [p[0], p[1]]).collect(),
        24 => rgba16()?.chunks_exact(4).flat_map(|p| (p[0] as u32 >> 6 | (p[1] as u32 >> 6) << 10 | (p[2] as u32 >> 6) << 20 | (p[3] as u32 >> 14) << 30).to_le_bytes()).collect(),
        34 => rgba16()?.chunks_exact(4).flat_map(|p| {
            let (r, g) = (p[0].to_le_bytes(), p[1].to_le_bytes());
            [r[0], r[1], g[0], g[1]]
        }).collect(),
        // BC6H from the image's samples as values 0 to 1 (a PNG holds no more range than that)
        95 | 96 => {
            use block_compression::{encode::compress_rgba16, BC6HSettings};
            let src = rgba16()?;
            let (w, h) = (img.width as usize, img.height as usize);
            let (pw, ph) = (w.next_multiple_of(4), h.next_multiple_of(4));
            let mut padded = vec![half::f16::ZERO; pw * ph * 4];
            for y in 0..ph {
                for x in 0..pw {
                    let o = (y.min(h - 1) * w + x.min(w - 1)) * 4;
                    for c in 0..4 {
                        padded[(y * pw + x) * 4 + c] = half::f16::from_f32(src[o + c] as f32 / 65535.0);
                    }
                }
            }
            let variant = V::BC6H(BC6HSettings::basic());
            let mut out = vec![0u8; variant.blocks_byte_size(pw as u32, ph as u32)];
            compress_rgba16(variant, &padded, &mut out, pw as u32, ph as u32, pw as u32 * 4);
            out
        }
        _ => {
            let variant = match dxgi {
                70..=72 => V::BC1,
                73..=75 => V::BC2,
                76..=78 => V::BC3,
                79 | 80 => V::BC4,
                82 | 83 => V::BC5,
                97..=99 => V::BC7(BC7Settings::alpha_basic()),
                d => bail!("encoding DXGI format {d} is not supported"),
            };
            // whole blocks: pad by repeating the last column and row
            let src = rgba()?;
            let (w, h) = (img.width as usize, img.height as usize);
            let (pw, ph) = (w.next_multiple_of(4), h.next_multiple_of(4));
            let mut padded = vec![0u8; pw * ph * 4];
            for y in 0..ph {
                for x in 0..pw {
                    let o = (y.min(h - 1) * w + x.min(w - 1)) * 4;
                    padded[(y * pw + x) * 4..][..4].copy_from_slice(&src[o..o + 4]);
                }
            }
            let clear = if matches!(dxgi, 70..=72) { fill_clear(&mut padded, pw) } else { Vec::new() };
            let mut out = vec![0u8; variant.blocks_byte_size(pw as u32, ph as u32)];
            compress_rgba8(variant, &padded, &mut out, pw as u32, ph as u32, pw as u32 * 4);
            for (k, mask) in clear {
                clear_block(&mut out[k * 8..][..8], &std::array::from_fn(|i| padded[block_px(k, i, pw)..][..3].try_into().unwrap()), mask);
            }
            out
        }
    })
}

/// Where pixel `i` (of 16) of block `k` is in an RGBA image `pw` pixels wide.
fn block_px(k: usize, i: usize, pw: usize) -> usize {
    let bw = pw / 4;
    ((k / bw * 4 + i / 4) * pw + k % bw * 4 + i % 4) * 4
}

/// The blocks of `px` (whole blocks, `pw` pixels wide) with see-through pixels, alpha under 128, and a bit for each
/// of those pixels. They take the colours of the block's solid ones in turn: one colour for all of them would pull
/// at the block's two.
fn fill_clear(px: &mut [u8], pw: usize) -> Vec<(usize, u16)> {
    let mut found = Vec::new();
    for k in 0..px.len() / 64 {
        let mask = (0..16).filter(|&i| px[block_px(k, i, pw) + 3] < 128).fold(0u16, |m, i| m | 1 << i);
        if mask == 0 {
            continue;
        }
        let solid: Vec<[u8; 3]> = (0..16).filter(|i| mask >> i & 1 == 0).map(|i| px[block_px(k, i, pw)..][..3].try_into().unwrap()).collect();
        for (i, c) in (0..16).filter(|i| mask >> i & 1 == 1).zip(solid.iter().cycle()) {
            px[block_px(k, i, pw)..][..3].copy_from_slice(c);
        }
        found.push((k, mask));
    }
    found
}

/// The BC1 block `b` of the colours `px` with the pixels of `mask` see-through: its two colours the other way round,
/// which makes index 2 their middle and index 3 see-through, and each other pixel the nearest of the three.
fn clear_block(b: &mut [u8], px: &[[u8; 3]; 16], mask: u16) {
    let (p, q) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
    let (lo, hi) = (p.min(q), p.max(q));
    let rgb = |v: u16| {
        let (r, g, b) = ((v >> 11) as i32, (v >> 5 & 63) as i32, (v & 31) as i32);
        [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
    };
    let (l, h) = (rgb(lo), rgb(hi));
    let three = [l, h, std::array::from_fn(|c| (l[c] + h[c]) / 2)];
    let bits = (0..16).fold(0u32, |bits, i| {
        let far = |j: &u32| (0..3).map(|c| (three[*j as usize][c] - px[i][c] as i32).pow(2)).sum::<i32>();
        bits | if mask >> i & 1 == 1 { 3 } else { (0..3).min_by_key(far).unwrap() } << (2 * i)
    });
    b[..2].copy_from_slice(&lo.to_le_bytes());
    b[2..4].copy_from_slice(&hi.to_le_bytes());
    b[4..].copy_from_slice(&bits.to_le_bytes());
}

/// Row-major elements of one level into its stored bytes (the inverse of `detile`); the padding,
/// and the other levels sharing a mip-tail tile, keep their bytes.
fn retile(stored: &mut [u8], p: &Place, pat: &str, elem: usize, elems: &[u8]) {
    let pw = p.pw as usize;
    let order = bcpack::ttpf::untile_order(stored.len() / elem, pw, p.ph as usize, pat);
    let (w, h, ox, oy) = (p.w as usize, p.h as usize, p.ox as usize, p.oy as usize);
    for (i, d) in order.iter().enumerate() {
        let Some(d) = *d else { continue };
        let (x, y) = (d % pw, d / pw);
        if (ox..ox + w).contains(&x) && (oy..oy + h).contains(&y) {
            let s = ((y - oy) * w + x - ox) * elem;
            stored[i * elem..i * elem + elem].copy_from_slice(&elems[s..s + elem]);
        }
    }
}

/// `t`'s stored bytes in `entry` replaced by `img`, every mip level made from it. Returns false (and
/// changes nothing) when `img` is already level 0's pixels, so an unedited PNG keeps the encoding. Only
/// what the image changes is encoded again: an element of a level (a pixel, or a block of 4x4) keeps its
/// stored bytes when no pixel of level 0 it is made from (by the halving below) changed, so an edit of a
/// block-compressed texture changes the edited blocks and the mip blocks made from them, nothing else.
pub fn replace(entry: &mut [u8], t: &Texture, img: &Image) -> Result<bool> {
    ensure!((img.width, img.height) == (t.width, t.height), "{}: the image is {}x{}, the texture {}x{}: give the image at the texture's size", t.name, img.width, img.height, t.width, t.height);
    let stored_levels = levels(t)?;
    let old = pixels(t, &stored_levels[0]).ok();
    // a 16-bit image for a texture of 8-bit samples: its top bytes, which are all `encode` takes of it
    let narrowed;
    let img = match &old {
        Some(o) if o.kind == Px::Rgba8 && img.kind == Px::Rgba16 => {
            narrowed = Image { width: img.width, height: img.height, kind: Px::Rgba8, px: img.px.chunks_exact(2).map(|s| s[1]).collect() };
            &narrowed
        }
        _ => img,
    };
    if old.as_ref() == Some(img) {
        return Ok(false);
    }
    let (w0, h0) = (t.width as usize, t.height as usize);
    let size = img.kind.shape().0 * img.kind.shape().1;
    let mut changed: Vec<bool> = match &old {
        Some(o) if o.kind == img.kind => o.px.chunks_exact(size).zip(img.px.chunks_exact(size)).map(|(a, b)| a != b).collect(),
        _ => vec![true; w0 * h0],
    };
    let (levels, pat, elem) = chain(t)?;
    let stored = &mut entry[t.at..t.at + t.data.len()];
    let mut level = img.clone();
    let (mut w, mut h) = (w0, h0);
    let b = if t.format.block { 4 } else { 1 };
    for (i, p) in levels.iter().enumerate() {
        if i > 0 {
            level = half(&level);
            // as `half` takes its pixels: 2x2, an odd size repeating its last row or column
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            changed = (0..nw * nh).map(|k| (0..4).any(|q| changed[(2 * (k / nw) + q / 2).min(h - 1) * w + (2 * (k % nw) + q % 2).min(w - 1)])).collect();
            (w, h) = (nw, nh);
        }
        let mut elems = encode(t.format.dxgi, &level)?;
        ensure!(elems.len() == stored_levels[i].len(), "level {i}: {} bytes encoded, {} stored", elems.len(), stored_levels[i].len());
        let bw = w.div_ceil(b);
        for (k, e) in elems.chunks_exact_mut(elem).enumerate() {
            let (x0, y0) = (k % bw * b, k / bw * b);
            if !(y0..(y0 + b).min(h)).any(|y| (x0..(x0 + b).min(w)).any(|x| changed[y * w + x])) {
                e.copy_from_slice(&stored_levels[i][k * elem..(k + 1) * elem]);
            }
        }
        retile(&mut stored[p.off as usize..(p.off + p.len) as usize], p, pat, elem, &elems);
    }
    Ok(true)
}

/// `vicerpf texture encode`: the stored bytes of an Xbox texture whose object header (at least 0x48 bytes, read as
/// `dictionary` reads one: width +0x38, height +0x3A, depth +0x3C, kind +0x3E, format code +0x3F, tile mode +0x40,
/// levels +0x42, stored size u32 +0x08 times u16 +0x0C & 0xFFF) is `header`, with `img` at level 0 and every other
/// level made from it, as `replace` writes them into an archive. `stored`, the texture's current bytes, keeps what the
/// image does not change; without it the texture starts from zeros. A single 2D texture only (kind 1, depth 1).
pub fn encode_stored(header: &[u8], stored: Option<&[u8]>, img: &Image) -> Result<Vec<u8>> {
    ensure!(header.len() >= 0x48, "the header is {} bytes: give at least 0x48 bytes of the texture object", header.len());
    let (kind, depth) = (header[0x3E], u16_(header, 0x3C)?.max(1));
    ensure!(kind == 1 && depth == 1, "kind {kind}, depth {depth}: only a single 2D texture (kind 1, depth 1) is written");
    let size = (u32_(header, 8)? as usize).checked_mul(u16_(header, 0xC)? as usize & 0xFFF).context("texture size overflow")?;
    let data = match stored {
        Some(s) => {
            ensure!(s.len() == size, "the stored bytes are {} long, the header says {size}", s.len());
            s.to_vec()
        }
        None => vec![0; size],
    };
    let platform = &vicerpf_core::platform::XBOX_SERIES;
    let t = Texture {
        name: "texture".into(),
        name_hash: None,
        width: u16_(header, 0x38)? as u32,
        height: u16_(header, 0x3A)? as u32,
        depth: 1,
        kind,
        levels: header[0x42].max(1) as u32,
        format: (platform.format)(header[0x3F]),
        tile_mode: header[0x40],
        platform,
        data: data.clone(),
        at: 0,
    };
    let mut out = data;
    replace(&mut out, &t, img)?;
    Ok(out)
}

/// A DXGI format's name (DXGI_FORMAT_ without its prefix), for the ones textures are seen in.
fn dxgi_name(dxgi: u32) -> &'static str {
    match dxgi {
        2 => "R32G32B32A32_FLOAT",
        10 => "R16G16B16A16_FLOAT",
        11 => "R16G16B16A16_UNORM",
        24 => "R10G10B10A2_UNORM",
        26 => "R11G11B10_FLOAT",
        27 => "R8G8B8A8_TYPELESS",
        28 => "R8G8B8A8_UNORM",
        29 => "R8G8B8A8_UNORM_SRGB",
        34 => "R16G16_FLOAT",
        35 => "R16G16_UNORM",
        41 => "R32_FLOAT",
        49 => "R8G8_UNORM",
        53 => "R16_TYPELESS",
        54 => "R16_FLOAT",
        56 => "R16_UNORM",
        57 => "R16_UINT",
        61 => "R8_UNORM",
        65 => "A8_UNORM",
        71 => "BC1_UNORM",
        72 => "BC1_UNORM_SRGB",
        74 => "BC2_UNORM",
        75 => "BC2_UNORM_SRGB",
        77 => "BC3_UNORM",
        78 => "BC3_UNORM_SRGB",
        80 => "BC4_UNORM",
        81 => "BC4_SNORM",
        83 => "BC5_UNORM",
        84 => "BC5_SNORM",
        87 => "B8G8R8A8_UNORM",
        88 => "B8G8R8X8_UNORM",
        91 => "B8G8R8A8_UNORM_SRGB",
        93 => "B8G8R8X8_UNORM_SRGB",
        95 => "BC6H_UF16",
        96 => "BC6H_SF16",
        98 => "BC7_UNORM",
        99 => "BC7_UNORM_SRGB",
        _ => "a format without a name here",
    }
}

/// The UNORM form of an sRGB format: the two have the same bytes.
pub(crate) fn unorm(dxgi: u32) -> u32 {
    match dxgi {
        29 | 72 | 75 | 78 | 99 => dxgi - 1,
        91 => 87,
        93 => 88,
        d => d,
    }
}

/// The levels of DDS file `d` for `t` (up to `t.levels` of them, each its elements row-major), checked
/// against `t`: the same size, the same format (the DX10 header's DXGI number, or a FourCC that names
/// it; a format's sRGB and UNORM forms are taken for each other), one 2D texture.
pub fn read_dds(t: &Texture, d: &[u8]) -> Result<Vec<Vec<u8>>> {
    let DdsForm { width: w, height: h, mips, dxgi, start } = dds_form(d, &format!(" ({})", dxgi_name(t.format.dxgi)))?;
    ensure!(
        (w, h) == (t.width, t.height) && unorm(dxgi) == unorm(t.format.dxgi),
        "the DDS is {w}x{h} in DXGI format {dxgi} ({}); texture {} is {}x{} in DXGI format {} ({}) with {} levels: save it in that size and format, or give a PNG",
        dxgi_name(dxgi), t.name, t.width, t.height, t.format.dxgi, dxgi_name(t.format.dxgi), t.levels
    );
    let elem = t.format.bytes.with_context(|| format!("DXGI format {} is not supported", t.format.dxgi))?;
    let (mut out, mut at) = (Vec::new(), start);
    for i in 0..mips.min(t.levels) {
        let (lw, lh) = ((w >> i).max(1), (h >> i).max(1));
        let n = if t.format.block { lw.div_ceil(4) * lh.div_ceil(4) } else { lw * lh } as usize * elem;
        out.push(d.get(at..at + n).with_context(|| format!("the DDS ends inside level {i}"))?.to_vec());
        at += n;
    }
    Ok(out)
}

/// What the header of a DDS file says of its one 2D texture, and where its levels start.
pub(crate) struct DdsForm {
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub dxgi: u32,
    pub start: usize,
}

/// The header of DDS file `d`. `like` is the format to save it in, for the errors: ` (BC7_UNORM)`, or nothing.
pub(crate) fn dds_form(d: &[u8], like: &str) -> Result<DdsForm> {
    let u = |o: usize| -> Result<u32> { Ok(u32::from_le_bytes(d.get(o..o + 4).context("a DDS file shorter than its header: save it again, or give a PNG")?.try_into()?)) };
    ensure!(d.starts_with(b"DDS ") && u(4)? == 124, "not a DDS file: save the texture as DDS with a DX10 header, or give a PNG");
    let (h, w, mips, cc) = (u(12)?, u(16)?, u(28)?.max(1), u(84)?);
    ensure!(u(80)? & 4 != 0, "a DDS whose pixel format is given by masks: save it with a DX10 header{like}, or give a PNG");
    ensure!(u(112)? & (0x200 | 0x20_0000) == 0, "the DDS is a cube map or a volume, not one 2D texture");
    let (dxgi, start) = match &cc.to_le_bytes() {
        b"DX10" => {
            ensure!(u(132)? == 3 && u(136)? & 4 == 0 && u(140)? <= 1, "the DDS is not one 2D texture (an array, a cube map or a volume)");
            (u(128)?, 148)
        }
        b"DXT1" => (71, 128),
        b"DXT3" => (74, 128),
        b"DXT5" => (77, 128),
        b"ATI1" | b"BC4U" => (80, 128),
        b"BC4S" => (81, 128),
        b"ATI2" | b"BC5U" => (83, 128),
        b"BC5S" => (84, 128),
        // the D3DFMT numbers of the float formats
        _ => match cc {
            111 => (54, 128),
            112 => (34, 128),
            113 => (10, 128),
            114 => (41, 128),
            _ => bail!("the DDS's FourCC {} is not one vicerpf takes: save it with a DX10 header{like}, or give a PNG", cc.to_le_bytes().escape_ascii()),
        },
    };
    // a FourCC form followed by a DX10 header anyway (only the FourCC `DX10` has one): its levels would be read 20 bytes off
    ensure!(
        start == 148 || !(u(128).is_ok_and(|f| unorm(f) == unorm(dxgi)) && u(132).is_ok_and(|v| v == 3) && u(140).is_ok_and(|v| v == 1)),
        "the DDS has the FourCC {} and a DX10 header after it, which goes with the FourCC DX10 only: save it again with one header",
        cc.to_le_bytes().escape_ascii()
    );
    Ok(DdsForm { width: w, height: h, mips, dxgi, start })
}

/// `image` as a DDS file with one level, in a format of the game's ped pictures: `BC5` or `BC1`.
#[allow(dead_code)] // Kept for upstream conversion helpers.
pub(crate) fn one_level(image: &Image, dxgi: u32) -> Result<Vec<u8>> {
    let platform = vicerpf_core::platform::XBOX_SERIES.stores;
    let t = Texture { name_hash: None, name: String::new(), width: image.width, height: image.height, depth: 1, kind: 1, levels: 1, format: (platform.format)(dxgi as u8), tile_mode: 0, platform, data: Vec::new(), at: 0 };
    Ok(dds(&t, &[encode(dxgi, image)?]))
}

/// BC5_UNORM (red and green), that of the bumps.
#[allow(dead_code)] // Kept for upstream conversion helpers.
pub(crate) const BC5: u32 = 83;
/// BC1_UNORM, one of the two of the masks.
#[allow(dead_code)] // Kept for upstream conversion helpers.
pub(crate) const BC1: u32 = 71;

/// `t`'s stored bytes in `entry` replaced by `levels` (`read_dds`) as they are, without decoding. Levels
/// the DDS lacks are made from its last one, each from the one before as `replace` makes them, where
/// vicerpf decodes and encodes the format; else the DDS is refused. Returns whether a byte changed.
pub fn replace_dds(entry: &mut [u8], t: &Texture, levels: &[Vec<u8>]) -> Result<bool> {
    let (places, pat, elem) = chain(t)?;
    ensure!(!levels.is_empty(), "a DDS of no levels");
    let stored = &mut entry[t.at..t.at + t.data.len()];
    let old = stored.to_vec();
    let mut made: Option<Image> = None;
    for (i, p) in places.iter().enumerate() {
        let elems = match levels.get(i) {
            Some(l) => l.clone(),
            None => {
                let mut more = || -> Result<(Image, Vec<u8>)> {
                    let last = match made.take() {
                        Some(img) => img,
                        None => decode(t.format.dxgi, (t.width >> (i - 1)).max(1), (t.height >> (i - 1)).max(1), &levels[i - 1])?,
                    };
                    let img = half(&last);
                    let elems = encode(t.format.dxgi, &img)?;
                    Ok((img, elems))
                };
                let (img, elems) = more().with_context(|| format!("the DDS has {} of the {} levels of {}, and vicerpf cannot make the others in DXGI format {}: give all {}", levels.len(), t.levels, t.name, t.format.dxgi, t.levels))?;
                made = Some(img);
                elems
            }
        };
        retile(&mut stored[p.off as usize..(p.off + p.len) as usize], p, pat, elem, &elems);
    }
    Ok(*stored != old[..])
}

// Levels as a DDS file: a DX10 header with the texture's own DXGI format, then `levels` (all of `t`'s,
// from `levels`, level 0 first).
pub fn dds(t: &Texture, levels: &[Vec<u8>]) -> Vec<u8> {
    dds_slices(t, &[levels.to_vec()])
}

/// `dds` of every slice of an array or of cube maps (`slices`), each with its levels.
pub fn dds_slices(t: &Texture, slices: &[Vec<Vec<u8>>]) -> Vec<u8> {
    let levels = &slices[0];
    let cube = t.kind == 2 && slices.len() % 6 == 0;
    // a volume (one level): its depth slices in turn are the DDS's data, as they are here
    let volume = t.kind == 3;
    let lv0 = &levels[0];
    let mut d = Vec::with_capacity(148 + slices.iter().flatten().map(Vec::len).sum::<usize>());
    let mut put = |v: u32| d.extend_from_slice(&v.to_le_bytes());
    put(0x2053_4444); // "DDS "
    put(124);
    put(0x1 | 0x2 | 0x4 | 0x1000 | 0x20000 | if t.format.block { 0x80000 } else { 0x8 } | if volume { 0x80_0000 } else { 0 }); // CAPS HEIGHT WIDTH PIXELFORMAT MIPMAPCOUNT LINEARSIZE|PITCH DEPTH
    put(t.height);
    put(t.width);
    put(if t.format.block { lv0.len() as u32 } else { lv0.len() as u32 / t.height.max(1) });
    put(if volume { slices.len() as u32 } else { 0 });
    put(levels.len() as u32);
    for _ in 0..11 {
        put(0);
    }
    put(32);
    put(0x4); // DDPF_FOURCC
    put(u32::from_le_bytes(*b"DX10"));
    for _ in 0..5 {
        put(0);
    }
    put(0x1000 | if levels.len() > 1 || slices.len() > 1 { 0x8 } else { 0 } | if levels.len() > 1 { 0x40_0000 } else { 0 }); // TEXTURE, COMPLEX, MIPMAP
    put(if cube { 0x200 | 0xFC00 } else if volume { 0x20_0000 } else { 0 }); // CUBEMAP and its six faces, VOLUME
    for _ in 0..3 {
        put(0);
    }
    put(t.format.dxgi);
    put(if volume { 4 } else { 3 }); // TEXTURE3D, TEXTURE2D
    put(if cube { 4 } else { 0 }); // TEXTURECUBE
    put(if cube { slices.len() / 6 } else if volume { 1 } else { slices.len() } as u32);
    put(0);
    for l in slices.iter().flatten() {
        d.extend_from_slice(l);
    }
    d
}

