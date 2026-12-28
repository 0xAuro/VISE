//! Texture-duplicate pairs (`EDUP`). From vicerpf `src/tables.rs` (MIT).

use anyhow::{ensure, Context, Result};

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("duplicates table: cut short")?.try_into()?))
}

fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u32_at(d, o)? as u64 | (u32_at(d, o + 4)? as u64) << 32)
}

pub fn duplicates(d: &[u8]) -> Result<Vec<(u64, u64)>> {
    ensure!(d.starts_with(b"EDUP"), "not a duplicates table");
    let n = u32_at(d, 4)? as usize;
    let pairs = n
        .checked_mul(16)
        .and_then(|b| d.get(8..b.checked_add(8)?))
        .context("duplicates table: cut short")?;
    pairs.chunks_exact(16).map(|p| Ok((u64_at(p, 0)?, u64_at(p, 8)?))).collect()
}
