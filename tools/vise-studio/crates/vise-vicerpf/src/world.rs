//! Resource pointer reader used by fragment metadata. From vicerpf `src/world.rs` (MIT).

use anyhow::{ensure, Context, Result};

/// A decoded resource's bytes and where its virtual block ends, for following its pointers.
pub struct R<'a> {
    pub d: &'a [u8],
    pub virt: usize,
}

impl R<'_> {
    pub fn u8(&self, o: usize) -> Result<u8> {
        self.d.get(o).copied().with_context(|| format!("the data ends before 0x{o:X}"))
    }
    pub fn bytes(&self, o: usize, n: usize) -> Result<&[u8]> {
        self.d.get(o..o + n).with_context(|| format!("the data ends before 0x{:X}", o + n))
    }
    pub fn u16(&self, o: usize) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(o, 2)?.try_into()?))
    }
    pub fn i16(&self, o: usize) -> Result<i16> {
        Ok(i16::from_le_bytes(self.bytes(o, 2)?.try_into()?))
    }
    pub fn u32(&self, o: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(o, 4)?.try_into()?))
    }
    pub fn f32(&self, o: usize) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(o, 4)?.try_into()?))
    }
    pub fn f3(&self, o: usize) -> Result<[f32; 3]> {
        Ok([self.f32(o)?, self.f32(o + 4)?, self.f32(o + 8)?])
    }
    /// The pointer at `o` as an offset into the data: 0x5... the virtual block, 0x6... the physical one after it;
    /// None when it is null.
    pub fn ptr(&self, o: usize) -> Result<Option<usize>> {
        let p = u64::from_le_bytes(self.bytes(o, 8)?.try_into()?);
        if p == 0 {
            return Ok(None);
        }
        let at = match p >> 28 {
            5 => (p - 0x5000_0000) as usize,
            6 => (p - 0x6000_0000) as usize + self.virt,
            _ => anyhow::bail!("0x{p:X} at 0x{o:X} is not a resource pointer"),
        };
        ensure!(at < self.d.len(), "0x{p:X} at 0x{o:X} points past the data");
        Ok(Some(at))
    }
}
