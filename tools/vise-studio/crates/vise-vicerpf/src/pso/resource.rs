//! PSO resources: entries whose decoded bytes have `0DRP` at +0x10 (data.rpf's `.zmt` resources, the
//! vehicle metadata, the map files of type 73, the text tables ...). Such a resource is a PSIN file as
//! the game holds it in memory once read (0x1420ACB90 builds the same object from a PSIN file's LRSC):
//! the root at offset 0 points at the schemas, which the resource carries, and at the blocks of
//! structures, which it calls regions. So it converts to XML and back as a PSIN file does (pso.rs).
//!
//! The root, pointers being 0x50000000 + an offset into the virtual block or 0x60000000 + one into the
//! physical block: +0x20 the root's reference
//! (as a PSIN reference: region number in the low 20 bits, offset in the next 36); +0x28 the structure
//! schemas, 32 bytes each { u32 name, u32 signature, 8 bytes, u64 members, u32 size, u16, u16 count },
//! the members 16 bytes each as in `LSCH`; +0x30 the enum schemas, 24 bytes each { u32 name, u32,
//! u64 values, u32 count, 4 bytes }, the values 16 bytes each { s64 value, u64 name } as in `LENM`;
//! +0x38 the regions, 16 bytes each { u32 type, u32 size, u64 pointer }; u16 counts at +0x48, +0x4A
//! and +0x4C (src/texttable.rs, docs/FORMAT.md).

use super::{member, rd, Doc};
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;

/// The resource `d` (its decoded bytes: `virt` bytes of virtual block, then the physical block) as a
/// document.
pub(super) fn parse(d: &[u8], virt: usize) -> Result<Doc<'_>> {
    let u16_ = |o: usize| -> Result<usize> { Ok(u16::from_le_bytes(rd(d, o)?) as usize) };
    let u32_ = |o: usize| -> Result<u32> { Ok(u32::from_le_bytes(rd(d, o)?)) };
    // a pointer: 0x50000000 + an offset into the virtual block, or 0x60000000 + one into the physical
    // block (docs/FORMAT.md, Resources; the regions of 138,827 map files of type 73 are there)
    let ptr = |o: usize| -> Result<usize> {
        let p = u64::from_le_bytes(rd(d, o)?);
        let at = match p {
            0x5000_0000..0x6000_0000 if p - 0x5000_0000 < virt as u64 => p - 0x5000_0000,
            0x6000_0000..0x7000_0000 => (p - 0x6000_0000).saturating_add(virt as u64),
            _ => u64::MAX,
        };
        ensure!(at < d.len() as u64, "PSO resource: pointer 0x{p:x} at +0x{o:x} is outside the resource");
        Ok(at as usize)
    };
    // the records of a table (pointer at `o`, `n` records of `size` bytes), checked to lie in the
    // resource before any is taken; a table of none may be null. `left` is what the tables read so far
    // leave of the resource's size: together they fit in it in every resource of the package
    // (pso_resource_survey), so a table that does not is damaged.
    let mut left = d.len();
    let mut table = |o: usize, n: usize, size: usize| -> Result<Vec<usize>> {
        if n == 0 {
            return Ok(Vec::new());
        }
        let at = ptr(o)?;
        ensure!(at + n * size <= d.len() && n * size <= left, "PSO resource: {n} records of the table at +0x{o:x} do not fit in the resource");
        left -= n * size;
        Ok((0..n).map(|i| at + size * i).collect())
    };
    let mut structs = HashMap::new();
    for s in table(0x28, u16_(0x48)?, 32)? {
        let mems = table(s + 16, u16_(s + 30)?, 16)?.into_iter().map(|m| member(d, m)).collect::<Result<_>>()?;
        structs.insert(u32_(s)?, (u32_(s + 24)?, mems));
    }
    let mut enums = HashMap::new();
    for e in table(0x30, u16_(0x4A)?, 24)? {
        let vals = table(e + 8, u32_(e + 16)? as usize, 16)?.into_iter().map(|v| Ok((i64::from_le_bytes(rd(d, v)?), u32_(v + 8)?))).collect::<Result<_>>()?;
        enums.insert(u32_(e)?, vals);
    }
    let mut blocks = Vec::new();
    for r in table(0x38, u16_(0x4C)?, 16)? {
        let (t, n) = (u32_(r)?, u32_(r + 4)? as usize);
        let at = if n > 0 { ptr(r + 8)? } else { 0 };
        ensure!(at + n <= d.len(), "PSO resource: region past the end");
        blocks.push((t, at, n));
    }
    let mut doc = Doc { d, structs, enums, blocks, root: None, be: false };
    doc.set_root(u64::from_le_bytes(rd(d, 0x20)?)).context("PSO resource: the root")?;
    Ok(doc)
}

/// Why the game would not read the PSO resource `d` as it is written: a region across two of its memory blocks,
/// as vicerpf up to 0.9.9 could leave an array it grew. None when there is none, or `d` is not one that reads.
#[allow(dead_code)] // Kept for upstream conversion helpers.
pub(crate) fn cut_region(d: &[u8], virt: usize) -> Option<String> {
    if !crate::texttable::is_table(d) {
        return None;
    }
    let doc = parse(d, virt).ok()?;
    let (i, cut) = vicerpf_core::write::cut_part(virt, d.len().checked_sub(virt)?, doc.blocks.iter().map(|b| (b.1, b.2)))?;
    let (ty, at, len) = doc.blocks[i];
    Some(format!("region {} (type {ty:08x}, 0x{len:x} bytes at 0x{at:x}) lies across two of the game's memory blocks, which part at 0x{cut:x}: the game can crash on it. Builds up to 0.9.9 wrote this when they added items: make the file again from its XML", i + 1))
}

