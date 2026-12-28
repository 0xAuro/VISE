//! Studio-wide error contract. Every worker crate returns [`StudioResult`].

use serde::{Deserialize, Serialize};
use std::fmt;

/// Discriminant stored on every [`StudioError`]. Serialized as snake_case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudioErrorKind {
    Io,
    InvalidFormat,
    UnsupportedCompression,
    OutOfBounds,
    InvalidArgument,
    LiveBridge,
    NotFound,
    SafetyRefusal,
}

impl StudioErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::InvalidFormat => "invalid_format",
            Self::UnsupportedCompression => "unsupported_compression",
            Self::OutOfBounds => "out_of_bounds",
            Self::InvalidArgument => "invalid_argument",
            Self::LiveBridge => "live_bridge",
            Self::NotFound => "not_found",
            Self::SafetyRefusal => "safety_refusal",
        }
    }
}

impl fmt::Display for StudioErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One failure from a studio worker or the desktop shell.
///
/// `path` and `offset` are optional locators. `detail` is always human-readable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{kind}: {detail}")]
pub struct StudioError {
    pub kind: StudioErrorKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    pub detail: String,
}

impl StudioError {
    pub fn new(kind: StudioErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            path: None,
            offset: None,
            detail: detail.into(),
        }
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn with_offset(mut self, offset: u64) -> Self {
        self.offset = Some(offset);
        self
    }

    pub fn io(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::Io, detail)
    }

    pub fn invalid_format(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::InvalidFormat, detail)
    }

    pub fn unsupported_compression(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::UnsupportedCompression, detail)
    }

    pub fn out_of_bounds(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::OutOfBounds, detail)
    }

    pub fn invalid_argument(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::InvalidArgument, detail)
    }

    pub fn live_bridge(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::LiveBridge, detail)
    }

    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::NotFound, detail)
    }

    pub fn safety_refusal(detail: impl Into<String>) -> Self {
        Self::new(StudioErrorKind::SafetyRefusal, detail)
    }
}

impl From<std::io::Error> for StudioError {
    fn from(err: std::io::Error) -> Self {
        Self::io(err.to_string())
    }
}

pub type StudioResult<T> = Result<T, StudioError>;
