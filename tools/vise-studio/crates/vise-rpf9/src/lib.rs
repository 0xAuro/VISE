//! Clean-room RPF9 prefix reader and payload carver for VISE Studio.
//!
//! The 64-byte plaintext prefix is parsed and the payload is scanned for known
//! magics. Sealed table-of-contents bytes are not decrypted: this crate does
//! not contain keys or a cipher. Supply a [`TocKeySource`] from outside if a
//! later build is allowed to open a TOC.

mod carve;
mod header;
mod scan;
mod toc;

pub use carve::carve_magics;
pub use header::{
    parse_header, parse_rpf9_header, platform_label, NestedRpf9, Rpf9Header, Rpf9Report, MAGIC,
    MAGIC_U32, PREFIX_LEN, TOC_OFFSET,
};
pub use scan::{read_hex_preview, report_file, scan_nested_rpf9};
pub use toc::{
    chunk_desc, entries_to_assets, nested_header, parse_plain, parse_toc, read_plain, ChunkDesc,
    CipherDesc, NoKey, TocEntry, TocKeySource, COL_CHUNKS, COL_CIPHER, COL_DIGEST, COL_HASH32,
    COL_LOC, COL_LOC_ALT, COL_LOC_RSC, COL_NAME,
};
pub use vise_studio_api::{AssetEntry, AssetKind, CarvedChunk, Rpf9HeaderInfo, StudioError, StudioResult};

pub use vise_hash;
pub use vise_inflate;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-rpf9"
}
