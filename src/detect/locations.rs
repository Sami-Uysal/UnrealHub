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
            program_data: if cfg!(windows) {
                Some(paths::variable("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into()))
            } else if cfg!(target_os = "macos") {
                Some(PathBuf::from("/Users/Shared"))
            } else {
                None
            },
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

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn install_ini(path: &std::path::Path) -> Read<(String, PathBuf)> {
    let text = match crate::text::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Read::default(),
        Err(error) => {
            return Read {
                errors: vec![Error::new(crate::Code::SourceRead, path, error)],
                ..Read::default()
            };
        }
    };
    let mut items = Vec::new();
    let mut in_section = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(section) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            in_section = section.trim().eq_ignore_ascii_case("Installations");
            continue;
        }
        if in_section && let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim().trim_matches('"');
            if !key.is_empty() && !value.is_empty() {
                items.push((key.to_string(), PathBuf::from(value)));
            }
        }
    }
    Read {
        items,
        present: true,
        errors: Vec::new(),
    }
}

#[cfg(not(windows))]
impl Registry {
    pub fn system() -> Self {
        let builds = paths::app_support()
            .map(|dir| dir.join("Epic").join("UnrealEngine").join("Install.ini"))
            .map(|path| install_ini(&path))
            .unwrap_or_default();
        Self {
            builds,
            ..Self::default()
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_unix_install_ini() {
        let dir = tempfile::tempdir().unwrap();
        let missing = install_ini(&dir.path().join("missing.ini"));
        assert!(!missing.present);
        assert!(missing.items.is_empty());

        let file = dir.path().join("Install.ini");
        fs::write(
            &file,
            "[Other]\nFoo=/tmp/ignored\n[Installations]\n{GUID-1}=/Users/Shared/UE_5.7\n5.8=\"/opt/UnrealEngine\"\n",
        )
        .unwrap();
        let read = install_ini(&file);
        assert!(read.present);
        assert!(read.errors.is_empty());
        assert_eq!(
            read.items,
            vec![
                ("{GUID-1}".into(), PathBuf::from("/Users/Shared/UE_5.7")),
                ("5.8".into(), PathBuf::from("/opt/UnrealEngine")),
            ]
        );
    }
}
