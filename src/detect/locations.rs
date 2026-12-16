use crate::{Error, paths};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Read<T> {
    pub items: Vec<T>,
    pub present: bool,
    pub errors: Vec<Error>,
}

impl<T> Default for Read<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            present: false,
            errors: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub builds: Read<(String, PathBuf)>,
    pub installed: Read<(String, PathBuf)>,
    pub epic_data: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct Locations {
    pub registry: Registry,
    pub epic_data: Option<PathBuf>,
    pub program_data: Option<PathBuf>,
    pub unreal_settings: Option<PathBuf>,
}

impl Locations {
    pub fn system() -> Self {
        let local = paths::variable("LOCALAPPDATA").filter(|_| cfg!(windows));
        Self {
            registry: Registry::system(),
            epic_data: local.as_ref().map(|dir| dir.join("com.epicgames.eglv2")),
            program_data: cfg!(windows).then(|| {
                paths::variable("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into())
            }),
            unreal_settings: if cfg!(windows) {
                local.map(|dir| dir.join("UnrealEngine"))
            } else {
                paths::app_support().map(|dir| dir.join("Epic").join("UnrealEngine"))
            },
        }
    }

    pub(super) fn epic_dir(&self) -> Option<&PathBuf> {
        self.registry
            .epic_data
            .as_ref()
            .filter(|dir| dir.is_dir())
            .or(self.epic_data.as_ref())
    }
}

#[cfg(not(windows))]
impl Registry {
    pub fn system() -> Self {
        Self::default()
    }
}

#[cfg(windows)]
impl Registry {
    pub fn system() -> Self {
        use crate::Code;
        use std::io;
        use winreg::{
            HKCU, HKLM, RegKey,
            enums::{KEY_READ, KEY_WOW64_64KEY},
        };

        type Paths = io::Result<Vec<(String, PathBuf)>>;

        fn read(
            root: &RegKey,
            path: &str,
            collect: fn(&RegKey) -> Paths,
        ) -> Read<(String, PathBuf)> {
            let key = match root.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) {
                Ok(key) => key,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Read::default(),
                Err(error) => {
                    return Read {
                        errors: vec![Error::new(Code::SourceRead, path, error)],
                        ..Read::default()
                    };
                }
            };
            let (items, errors) = match collect(&key) {
                Ok(items) => (items, Vec::new()),
                Err(error) => (Vec::new(), vec![Error::new(Code::SourceRead, path, error)]),
            };
            Read {
                items,
                present: true,
                errors,
            }
        }

        fn values(key: &RegKey) -> Paths {
            Ok(key
                .enum_values()
                .collect::<io::Result<Vec<_>>>()?
                .into_iter()
                .filter_map(|(name, _)| {
                    let path: String = key.get_value(&name).ok()?;
                    Some((name, path.into()))
                })
                .collect())
        }

        fn subkeys(key: &RegKey) -> Paths {
            Ok(key
                .enum_keys()
                .collect::<io::Result<Vec<_>>>()?
                .into_iter()
                .filter_map(|name| {
                    let path: String = key
                        .open_subkey(&name)
                        .ok()?
                        .get_value("InstalledDirectory")
                        .ok()?;
                    Some((name, path.into()))
                })
                .collect())
        }

        Self {
            builds: read(HKCU, r"Software\Epic Games\Unreal Engine\Builds", values),
            installed: read(HKLM, r"SOFTWARE\EpicGames\Unreal Engine", subkeys),
            epic_data: HKCU
                .open_subkey(r"Software\Epic Games\EpicGamesLauncher")
                .and_then(|key| key.get_value::<String, _>("AppDataPath"))
                .ok()
                .filter(|path| !path.is_empty())
                .map(PathBuf::from),
        }
    }
}
