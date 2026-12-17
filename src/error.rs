use serde::Serialize;
use std::{
    fmt,
    path::{Path, PathBuf},
};

macro_rules! codes {
    ($($code:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum Code {
            $($code),*
        }

        impl Code {
            pub const ALL: &[Self] = &[$(Self::$code),*];
        }
    };
}

codes! {
    StoreRead,
    StoreCorrupt,
    StoreWrite,
    StoreBackup,
    SourceRead,
    SourceCorrupt,
    ScanDirectory,
    ScanFailed,
    NotProject,
    UnsafePath,
    AlreadyExists,
    InvalidName,
    InvalidValue,
    FileRead,
    FileWrite,
    FileCorrupt,
    FileChanged,
    EngineMissing,
    EngineUnregistered,
    LaunchFailed,
    RecycleFailed,
    BackupFailed,
    GitMissing,
    GitLfsMissing,
    GitNotRepository,
    GitNoChanges,
    GitBusy,
    GitFailed,
    EpicSignedOut,
    EpicLoginFailed,
    EpicToken,
    EpicRefused,
    EpicBusy,
    NetworkFailed,
    HostRefused,
    AssetMissing,
    ManifestCorrupt,
    DownloadCorrupt,
    DownloadIncomplete,
    DiskFull,
    PackageUnsupported,
    UpdateRefused,
    Cancelled,
    JobFailed,
}

impl Code {
    pub fn key(self) -> String {
        let name = format!("{self:?}");
        format!("errors.{}{}", name[..1].to_lowercase(), &name[1..])
    }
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
