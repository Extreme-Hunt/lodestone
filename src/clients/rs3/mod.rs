//! RS3: download from Jagex's CDN, verify, and install atomically.

pub mod install;
pub mod manifest;

use crate::verify::VerifyError;

#[derive(Debug, thiserror::Error)]
pub enum Rs3Error {
    #[error("network error: {0}")]
    Http(String),
    #[error("malformed RS3 manifest: {0}")]
    Malformed(String),
    #[error("refusing non-HTTPS or invalid URL: {0}")]
    BadUrl(String),
    #[error("unsafe path in RS3 manifest: {0}")]
    UnsafePath(String),
    #[error("piece digest mismatch")]
    DigestMismatch,
    #[error("download exceeds a size limit: {0}")]
    TooLarge(String),
    #[error("assembled size {actual} does not match the manifest ({expected})")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("update failed ({update}) and restoring the previous install also failed ({restore})")]
    RestoreFailed { update: String, restore: String },
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Verify(#[from] VerifyError),
}
