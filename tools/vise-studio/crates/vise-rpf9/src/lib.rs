//! Clean-room RPF9 prefix reader and payload carver for VISE Studio.
//!
//! The 64-byte plaintext prefix is parsed and the payload is scanned for known
//! magics. Sealed table-of-contents bytes are not decrypted: this crate does
//! not contain keys or a cipher. Supply a [`TocKeySource`] from outside if a
//! later build is allowed to open a TOC.

mod carve;
mod header;

pub use carve::carve_magics;
pub use header::{parse_header, NoKey, TocKeySource, MAGIC, PREFIX_LEN};
pub use vise_studio_api::{AssetEntry, AssetKind, CarvedChunk, Rpf9HeaderInfo, StudioError, StudioResult};

pub use vise_hash;
pub use vise_inflate;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-rpf9"
}
