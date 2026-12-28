//! RGBA image buffers and the frozen `VIMG1` little-endian blob.
//!
//! ```text
//! magic       5s   b"VIMG1"
//! version     u16  = 1
//! width       u32
//! height      u32
//! mip         u32  mip index of `rgba` (0 = base)
//! mip_count   u32
//! codec       u16 length + utf-8   ("rgba8" for raw tight RGBA)
//! fallback    u16 length + utf-8
//! name        u16 length + utf-8
//! rgba_len    u32
//! rgba        rgba_len bytes
//! ```
//!
//! No trailing bytes. `codec == "rgba8"` requires `rgba.len() == width * height * 4`.

use crate::{StudioError, StudioResult};
use serde::{Deserialize, Serialize};

const MAGIC: &[u8; 5] = b"VIMG1";
const VERSION: u16 = 1;

/// One image level. `rgba` is raw pixels when `codec` is `rgba8`, otherwise an opaque payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRgba {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub mip: u32,
    pub mip_count: u32,
    pub codec: String,
    pub fallback: String,
    pub rgba: Vec<u8>,
}

impl ImageRgba {
    fn validate(&self) -> StudioResult<()> {
        for (label, value) in [
            ("codec", self.codec.len()),
            ("fallback", self.fallback.len()),
            ("name", self.name.len()),
        ] {
            if value > u16::MAX as usize {
                return Err(StudioError::invalid_argument(format!(
                    "{label} must fit in a u16 length"
                )));
            }
        }
        if self.rgba.len() > u32::MAX as usize {
            return Err(StudioError::invalid_argument("rgba longer than u32::MAX"));
        }
        if self.mip_count == 0 {
            return Err(StudioError::invalid_argument("mip_count must be >= 1"));
        }
        if self.mip >= self.mip_count {
            return Err(StudioError::out_of_bounds(format!(
                "mip {} is outside 0..{}",
                self.mip, self.mip_count
            )));
        }
        if self.codec == "rgba8" {
            let expected = (self.width as u64)
                .checked_mul(self.height as u64)
                .and_then(|px| px.checked_mul(4))
                .ok_or_else(|| StudioError::invalid_argument("rgba8 dimensions overflow"))?;
            if self.rgba.len() as u64 != expected {
                return Err(StudioError::invalid_argument(format!(
                    "rgba8 payload is {} bytes, expected {expected}",
                    self.rgba.len()
                )));
            }
        }
        Ok(())
    }

    pub fn to_vimg1_bytes(&self) -> StudioResult<Vec<u8>> {
        self.validate()?;
        let mut buf = Vec::with_capacity(32 + self.codec.len() + self.fallback.len() + self.name.len() + self.rgba.len());
        buf.extend_from_slice(MAGIC);
        push_u16(&mut buf, VERSION);
        push_u32(&mut buf, self.width);
        push_u32(&mut buf, self.height);
        push_u32(&mut buf, self.mip);
        push_u32(&mut buf, self.mip_count);
        push_str(&mut buf, &self.codec)?;
        push_str(&mut buf, &self.fallback)?;
        push_str(&mut buf, &self.name)?;
        push_u32(&mut buf, self.rgba.len() as u32);
        buf.extend_from_slice(&self.rgba);
        Ok(buf)
    }

    pub fn from_vimg1_bytes(bytes: &[u8]) -> StudioResult<Self> {
        let mut r = Reader::new(bytes);
        let magic = r.take(5)?;
        if magic != MAGIC {
            return Err(StudioError::invalid_format("VIMG1 magic mismatch").with_offset(0));
        }
        let version = r.u16()?;
        if version != VERSION {
            return Err(
                StudioError::invalid_format(format!("unsupported VIMG1 version {version}"))
                    .with_offset(5),
            );
        }
        let width = r.u32()?;
        let height = r.u32()?;
        let mip = r.u32()?;
        let mip_count = r.u32()?;
        let codec = r.str()?;
        let fallback = r.str()?;
        let name = r.str()?;
        let rgba_len = r.u32()? as usize;
        let rgba = r.take(rgba_len)?.to_vec();
        if r.remaining() != 0 {
            return Err(StudioError::invalid_format(format!(
                "{} trailing VIMG1 bytes",
                r.remaining()
            ))
            .with_offset(r.offset as u64));
        }
        let image = Self {
            name,
            width,
            height,
            mip,
            mip_count,
            codec,
            fallback,
            rgba,
        };
        image.validate()?;
        Ok(image)
    }
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_str(buf: &mut Vec<u8>, s: &str) -> StudioResult<()> {
    let len = u16::try_from(s.len())
        .map_err(|_| StudioError::invalid_argument("string longer than u16::MAX"))?;
    push_u16(buf, len);
    buf.extend_from_slice(s.as_bytes());
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }
    fn take(&mut self, n: usize) -> StudioResult<&'a [u8]> {
        let end = self.offset.checked_add(n).ok_or_else(|| {
            StudioError::out_of_bounds("read size overflow").with_offset(self.offset as u64)
        })?;
        if end > self.bytes.len() {
            return Err(StudioError::out_of_bounds(format!(
                "need {n} bytes at {}, have {}",
                self.offset,
                self.remaining()
            ))
            .with_offset(self.offset as u64));
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }
    fn u16(&mut self) -> StudioResult<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> StudioResult<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn str(&mut self) -> StudioResult<String> {
        let start = self.offset;
        let len = self.u16()? as usize;
        let raw = self.take(len)?;
        String::from_utf8(raw.to_vec()).map_err(|_| {
            StudioError::invalid_format("string is not utf-8").with_offset(start as u64)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ImageRgba {
        ImageRgba {
            name: "headlight".into(),
            width: 2,
            height: 2,
            mip: 0,
            mip_count: 1,
            codec: "rgba8".into(),
            fallback: "bc7".into(),
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
            ],
        }
    }

    #[test]
    fn vimg1_round_trip() {
        let image = sample();
        let bytes = image.to_vimg1_bytes().expect("encode");
        assert_eq!(&bytes[..5], b"VIMG1");
        let back = ImageRgba::from_vimg1_bytes(&bytes).expect("decode");
        assert_eq!(back, image);
    }

    #[test]
    fn vimg1_rejects_short_rgba8_and_trailing() {
        let mut image = sample();
        image.rgba.pop();
        assert_eq!(
            image.to_vimg1_bytes().unwrap_err().kind,
            crate::StudioErrorKind::InvalidArgument
        );
        let mut bytes = sample().to_vimg1_bytes().unwrap();
        bytes.push(1);
        assert_eq!(
            ImageRgba::from_vimg1_bytes(&bytes).unwrap_err().kind,
            crate::StudioErrorKind::InvalidFormat
        );
    }
}
