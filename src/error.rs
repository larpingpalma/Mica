use std::path::PathBuf;
use thiserror::Error;

/// Something that went wrong, worded for the person using the app.
#[derive(Debug, Error)]
pub enum MicaError {
    #[error("You don't have permission to access '{}'.", .0.display())]
    AccessDenied(PathBuf),

    #[error("Windows can't find '{}'. Check the spelling and try again.", .0.display())]
    NotFound(PathBuf),

    #[error("'{}' is not available. If it is on a removable or network drive, make sure the drive is connected.", .0.display())]
    Unavailable(PathBuf),

    #[error("{0}")]
    Io(#[from] std::io::Error),

    #[error("The settings could not be saved: {0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Win32(String),

    #[error("The clipboard could not be used: {0}")]
    Clipboard(String),

    #[error("{0}")]
    FileOperation(String),

    #[error("The operation was cancelled.")]
    Cancelled,
}

impl MicaError {
    pub fn from_io(path: impl Into<PathBuf>, err: std::io::Error) -> Self {
        let path = path.into();
        match (err.kind(), err.raw_os_error()) {
            // Not ready, bad network path, network path gone, device gone, name not found.
            (_, Some(21 | 53 | 64 | 55 | 67 | 1231)) => Self::Unavailable(path),
            (std::io::ErrorKind::PermissionDenied, _) => Self::AccessDenied(path),
            (std::io::ErrorKind::NotFound, _) => Self::NotFound(path),
            _ => Self::Io(err),
        }
    }
}

pub type MicaResult<T> = Result<T, MicaError>;
