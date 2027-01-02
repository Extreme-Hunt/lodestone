//! Jagex's own clients, for RS3 and for Old School: download from Jagex's CDN,
//! verify, and install.

pub mod install;
pub mod manifest;

use crate::clients::download::DownloadError;
use crate::verify::VerifyError;

#[derive(Debug, thiserror::Error)]
pub enum Rs3Error {
    #[error("network error: {0}")]
    Http(String),
    #[error("malformed list of files: {0}")]
    Malformed(String),
    #[error("refusing non-HTTPS or invalid URL: {0}")]
    BadUrl(String),
    #[error("unsafe path in the list of files: {0}")]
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

impl From<DownloadError> for Rs3Error {
    fn from(e: DownloadError) -> Self {
        match e {
            e @ DownloadError::NotFound(_) => Self::Http(e.to_string()),
            DownloadError::Http(e) => Self::Http(e),
            DownloadError::BadUrl(u) => Self::BadUrl(u),
            DownloadError::TooLarge => Self::TooLarge("the download".into()),
            e @ DownloadError::Stopped => Self::Http(e.to_string()),
        }
    }
}
