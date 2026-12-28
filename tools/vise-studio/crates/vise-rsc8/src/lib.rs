//! Clean-room RSC8 reader and uncompressed writer for VISE Studio.
//!
//! Page padding follows `scripts/stream-prop/rsc8.py`: 16-byte alignment until
//! a section is larger than 64 KiB, then whole 64 KiB blocks. Zlib pages are
//! inflated with `vise-inflate`. Oodle is rejected.

mod header;
mod pages;

pub use header::{
    parse_header, GRAPHICS_SIZE_MASK, HEADER_SIZE, MAGIC, PAGE_SIZE, SYSTEM_SIZE_MASK,
};
pub use pages::{pack_uncompressed, unpack_loose, Rsc8Image};
pub use vise_studio_api::{Rsc8HeaderInfo, StudioError, StudioResult};

pub use vise_inflate;
pub use vise_studio_api as api;

pub fn stub() -> &'static str {
    "vise-rsc8"
}
