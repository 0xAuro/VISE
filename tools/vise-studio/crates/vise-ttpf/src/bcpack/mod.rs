// bcpack-rs by Ahmet Dedeler (https://github.com/Ahmet-Dedeler, https://ahmetdedeler.com)
// Source: https://github.com/Ahmet-Dedeler/bcpack-rs
// SPDX-License-Identifier: MIT OR Apache-2.0
// Vendored into VISE. Keep this header. See ../../THIRD_PARTY_NOTICES.md.
//! Xbox Series BCPack (BC1, BC3, BC4, BC5, BC6H, BC7) and the RDS5/Gfx10 reader
//! from bcpack-rs. Tables are the MIT silicon-rans model. Do not edit the
//! vendored modules except for path adjustments required to compile them here.

#![allow(dead_code, rustdoc::broken_intra_doc_links)]

pub mod bc1;
pub mod bc6h;
mod bc6h_layout;
mod bc6h_pixels;
pub mod bc7;
pub mod bcn;
pub mod format;
pub mod pixels;
pub mod rans;
pub mod tables;
pub mod texture;
pub mod ttpf;

#[allow(unused_imports)]
pub use texture::*;

/// A decoded chunk in stored block order, including entropy and rebuild diagnostics.
pub struct DecodedChunk {
    pub blocks: Vec<u8>,
    pub dictionary_refs: usize,
    pub unfitted_blocks: usize,
    pub consumed: usize,
    pub cycles: u64,
}

/// Decode one chunk using its block count. The supplied window and quads apply to BC1.
pub fn decode_chunk(
    mode: format::Mode,
    chunk: &[u8],
    blocks: usize,
    window: &bc1::Window,
    quads: &bc1::QuadTable,
) -> Result<DecodedChunk, rans::DecodeError> {
    decode_chunk_with_bc6h_tables(mode, chunk, blocks, window, quads, None)
}

/// Decode using bundled histories, or an explicit caller-supplied BC6H table.
/// Missing entries in an override refuse; they never fall back to bundled values.
pub fn decode_chunk_with_bc6h_tables(
    mode: format::Mode,
    chunk: &[u8],
    blocks: usize,
    window: &bc1::Window,
    quads: &bc1::QuadTable,
    bc6h_tables: Option<&bc6h::Tables>,
) -> Result<DecodedChunk, rans::DecodeError> {
    use format::Mode;
    let lanes = mode.decode_symbols(chunk, blocks)?;
    let (blocks, dictionary_refs, unfitted_blocks) = match mode {
        Mode::Bc6h => {
            let tables = bc6h_tables.unwrap_or_else(|| bc6h::Tables::default_table());
            let r = bc6h::assemble(&lanes, tables)?;
            (r.blocks, r.dictionary_refs, 0)
        }
        Mode::Bc1 => {
            let r = bc1::assemble(&lanes, window, quads);
            (r.blocks, r.prestart_refs, r.unfitted_blocks)
        }
        Mode::Bc7 => {
            let r = bc7::assemble(&lanes, bc7::Tables::default_table());
            if r.unknown_controls != 0 {
                return Err(rans::DecodeError::Invalid(format!(
                    "{} unknown BC7 controls",
                    r.unknown_controls
                )));
            }
            (r.blocks, r.dictionary_refs, r.unfitted_blocks)
        }
        mode => {
            let tables = bcn::Tables::default_for(mode).expect("BC3/BC4/BC5 tables");
            let r = bcn::assemble(&lanes, tables);
            (r.blocks, r.dictionary_refs, r.unfitted_blocks)
        }
    };
    if unfitted_blocks != 0 {
        return Err(rans::DecodeError::Invalid(format!(
            "{unfitted_blocks} blocks depend on unknown table entries"
        )));
    }
    Ok(DecodedChunk {
        blocks,
        dictionary_refs,
        unfitted_blocks,
        consumed: lanes.consumed,
        cycles: lanes.cycles,
    })
}
