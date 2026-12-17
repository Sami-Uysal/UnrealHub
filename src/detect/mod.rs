mod engines;
mod fab;
mod locations;
mod projects;
mod scan;
mod version;
pub(crate) mod walk;

pub use engines::{Engine, EngineKind, EngineScan, Resolver, find_editor, scan_engines};
pub use fab::{FabDownload, fab_downloads};
pub use locations::{Locations, Read, Registry};
pub use projects::{Project, ProjectInput, ProjectScan, Thumbnail, scan_projects};
pub(crate) use projects::{association, modified};
pub use scan::{Cancel, Event, Reporter, Scanner, Snapshot};
pub use version::{Version, compare_versions, version_group};

use crate::Error;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    LauncherV2,
    UserRegistry,
    MachineRegistry,
    LegacyLauncher,
    Folders,
    Manual,
    EditorSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SourceState {
    Ok,
    Missing,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SourceStatus {
    pub source: Source,
    pub state: SourceState,
    pub found: usize,
    pub stale: usize,
    pub errors: Vec<Error>,
}

impl SourceStatus {
    fn new(source: Source, present: bool, found: usize, stale: usize, errors: Vec<Error>) -> Self {
        let state = if !errors.is_empty() {
            SourceState::Failed
        } else if present {
            SourceState::Ok
        } else {
            SourceState::Missing
        };
        Self {
            source,
            state,
            found,
            stale,
            errors,
        }
    }
}
