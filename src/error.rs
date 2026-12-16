use serde::Serialize;
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    StoreRead,
    StoreCorrupt,
    StoreWrite,
    StoreBackup,
    SourceRead,
    SourceCorrupt,
    ScanDirectory,
    ScanFailed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Error {
    pub code: Code,
    pub path: PathBuf,
    pub detail: String,
}

impl Error {
    pub fn new(code: Code, path: impl AsRef<Path>, detail: impl fmt::Display) -> Self {
        Self {
            code,
            path: path.as_ref().to_path_buf(),
            detail: detail.to_string(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{:?} {}: {}",
            self.code,
            self.path.display(),
            self.detail
        )
    }
}

impl std::error::Error for Error {}
