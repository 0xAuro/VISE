//! Clean-room RFC 1950 / RFC 1951 inflate for VISE Studio.
//!
//! No preset dictionaries. Output is hard-capped by [`MAX_INFLATE_BYTES`].

mod deflate;
mod zlib;

pub use deflate::inflate_raw;
pub use zlib::{adler32, deflate_stored_zlib, inflate_zlib, inflate_zlib_bounded};

/// Hard cap on inflated output. Stops zip/zlib bombs from allocating without bound.
pub const MAX_INFLATE_BYTES: usize = 64 * 1024 * 1024;
