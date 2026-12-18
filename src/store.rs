use crate::{
    epic::Library,
    error::{Code, Error},
    files::{overwrite, replace},
    paths, text,
};
use serde::{Deserialize, Serialize, Serializer, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    fs, io,
    marker::PhantomData,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

pub const BACKUP_DIR: &str = "backup-before-2.0";
const NOT_BACKED_UP: &str = "epic_token.json";

pub struct File<T> {
    pub name: &'static str,
    kind: PhantomData<fn() -> T>,
}

impl<T> File<T> {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            name,
            kind: PhantomData,
        }
    }
}

pub const CONFIG: File<Config> = File::new("config.json");
pub const PROJECTS: File<Vec<StoredProject>> = File::new("projects.json");
pub const FAVORITES: File<Vec<String>> = File::new("favorites.json");
pub const TAGS: File<BTreeMap<String, Vec<String>>> = File::new("project-tags.json");
pub const NOTES: File<BTreeMap<String, String>> = File::new("project-notes.json");
pub const KANBAN: File<BTreeMap<String, KanbanBoard>> = File::new("project-kanban.json");
pub const SIZES: File<BTreeMap<String, ProjectSize>> = File::new("project-sizes.json");
pub const VAULT: File<VaultConfig> = File::new("vault_config.json");
pub const FAB_LIBRARY: File<Library> = File::new("fab-library.json");
pub const EXCLUDED: File<Vec<String>> = File::new("excluded-projects.json");
pub const EXCLUDED_PLUGIN: File<Vec<String>> = File::new("excluded.json");

type Extra = Map<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub engine_paths: Vec<String>,
    #[serde(default)]
    pub project_paths: Vec<String>,
    #[serde(default)]
    pub project_overrides: BTreeMap<String, ProjectOverride>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Config {
    fn default() -> Self {
        let mut engine_paths = Vec::new();
        if cfg!(windows) {
            for root in [
                r"C:\Program Files\Epic Games",
                r"D:\Epic Games",
                r"C:\Epic Games",
            ] {
                engine_paths.push(root.to_string());
            }
        } else if cfg!(target_os = "macos") {
            engine_paths.push("/Users/Shared/Epic Games".into());
        } else if cfg!(target_os = "linux") {
            if let Some(home) = paths::variable("HOME") {
                engine_paths.push(home.join("UnrealEngine").to_string_lossy().into_owned());
            }
            engine_paths.push("/opt/UnrealEngine".into());
        }
        Self {
            engine_paths,
            project_paths: Vec::new(),
            project_overrides: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_profiles: Option<Vec<LaunchProfile>>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LaunchProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub args: String,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredProject {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_version: Option<String>,
    #[serde(default, serialize_with = "js_number")]
    pub last_modified: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_profiles: Option<Vec<LaunchProfile>>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSize {
    pub size: u64,
    #[serde(serialize_with = "js_number")]
    pub last_modified: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_dir: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KanbanBoard {
    #[serde(default)]
    pub lists: Vec<KanbanList>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KanbanList {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub cards: Vec<KanbanCard>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KanbanCard {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, serialize_with = "js_number")]
    pub created_at: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

pub struct Store {
    dir: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn default_dir() -> Option<PathBuf> {
        paths::app_support().map(|dir| dir.join("unreal-hub"))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn read<T: DeserializeOwned + Default>(&self, file: &File<T>) -> Result<T, Error> {
        let path = self.dir.join(file.name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
            Err(error) => return Err(Error::new(Code::StoreRead, path, error)),
        };
        let text = text::decode(&bytes)
            .ok_or_else(|| Error::new(Code::StoreCorrupt, &path, "invalid text encoding"))?;
        serde_json::from_str(&text).map_err(|error| Error::new(Code::StoreCorrupt, path, error))
    }

    pub fn update<T>(&self, file: &File<T>, change: impl FnOnce(&mut T)) -> Result<T, Error>
    where
        T: Serialize + DeserializeOwned + Default + Clone + PartialEq,
    {
        let _guard = self.guard();
        let before = self.read(file)?;
        let mut after = before.clone();
        change(&mut after);
        if after != before {
            self.write(file, &after)?;
        }
        Ok(after)
    }

    pub fn toggle_favorite(&self, project: &str) -> Result<Vec<String>, Error> {
        self.update(&FAVORITES, |favorites| {
            let count = favorites.len();
            remove_path(favorites, project);
            if favorites.len() == count {
                favorites.push(project.to_string());
            }
        })
    }

    pub fn hide_project(&self, project: &str) -> Result<(), Error> {
        self.change_hidden(|hidden, _| add_path(hidden, project))
    }

    pub fn unhide_project(&self, project: &str) -> Result<(), Error> {
        self.change_hidden(|hidden, plugin| {
            remove_path(hidden, project);
            remove_path(plugin, project);
        })
    }

    pub fn sync_hidden(&self) -> Result<(), Error> {
        self.change_hidden(|_, _| {})
    }

    pub fn remember_engines<P: AsRef<Path>>(&self, engines: &[P]) -> Result<Config, Error> {
        self.update(&CONFIG, |config| {
            for engine in engines {
                let engine = paths::absolute(engine);
                let named = engine
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("UE_"));
                let known = |path: &Path| {
                    let key = paths::key(path);
                    config
                        .engine_paths
                        .iter()
                        .any(|item| paths::key(item) == key)
                };
                if !known(&engine) && !(named && engine.parent().is_some_and(known)) {
                    config
                        .engine_paths
                        .push(engine.to_string_lossy().into_owned());
                }
            }
        })
    }

    pub fn set_aside_corrupt<T: DeserializeOwned + Default>(
        &self,
        file: &File<T>,
    ) -> Result<Option<PathBuf>, Error> {
        let _guard = self.guard();
        match self.read(file) {
            Err(error) if error.code == Code::StoreCorrupt => {}
            other => return other.map(|_| None),
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let target = self.dir.join(format!("{}.corrupt-{stamp}", file.name));
        fs::rename(self.dir.join(file.name), &target)
            .map_err(|error| Error::new(Code::StoreWrite, &target, error))?;
        Ok(Some(target))
    }

    pub fn set_aside(&self, name: &str) -> Result<Option<PathBuf>, Error> {
        macro_rules! named {
            ($($file:ident),*) => {
                match name {
                    $(_ if name == $file.name => self.set_aside_corrupt(&$file),)*
                    _ => Ok(None),
                }
            };
        }
        named!(
            CONFIG,
            PROJECTS,
            FAVORITES,
            TAGS,
            NOTES,
            KANBAN,
            SIZES,
            VAULT,
            FAB_LIBRARY,
            EXCLUDED,
            EXCLUDED_PLUGIN
        )
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn change_hidden(
        &self,
        change: impl FnOnce(&mut Vec<String>, &mut Vec<String>),
    ) -> Result<(), Error> {
        let _guard = self.guard();
        let before = (self.read(&EXCLUDED)?, self.read(&EXCLUDED_PLUGIN)?);
        let (mut hidden, mut plugin) = before.clone();
        change(&mut hidden, &mut plugin);
        for project in &hidden {
            add_path(&mut plugin, project);
        }
        if plugin != before.1 {
            self.write(&EXCLUDED_PLUGIN, &plugin)?;
        }
        if hidden != before.0 {
            self.write(&EXCLUDED, &hidden)?;
        }
        Ok(())
    }

    fn write<T: Serialize>(&self, file: &File<T>, value: &T) -> Result<(), Error> {
        let target = self.dir.join(file.name);
        let failed = |error: io::Error| Error::new(Code::StoreWrite, &target, error);
        let bytes = serde_json::to_vec_pretty(value).map_err(|error| failed(error.into()))?;
        fs::create_dir_all(&self.dir).map_err(failed)?;
        self.backup()
            .map_err(|error| Error::new(Code::StoreBackup, self.dir.join(BACKUP_DIR), error))?;
        overwrite(&target, &bytes).map_err(failed)
    }

    fn backup(&self) -> io::Result<()> {
        let target = self.dir.join(BACKUP_DIR);
        if target.try_exists()? {
            return Ok(());
        }
        let partial = self.dir.join(format!("{BACKUP_DIR}.partial"));
        if partial.try_exists()? {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir(&partial)?;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let json = Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
            if json && name != NOT_BACKED_UP && entry.file_type()?.is_file() {
                fs::copy(entry.path(), partial.join(name))?;
            }
        }
        replace(&partial, &target)
    }
}

fn js_number<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    const SAFE_INTEGER: f64 = 9_007_199_254_740_992.0;
    if value.fract() == 0.0 && value.abs() < SAFE_INTEGER {
        serializer.serialize_i64(*value as i64)
    } else {
        serializer.serialize_f64(*value)
    }
}

pub fn find<'a, V>(map: &'a BTreeMap<String, V>, project: &str) -> Option<&'a V> {
    map.get(project).or_else(|| {
        let key = paths::key(project);
        map.iter()
            .find(|(path, _)| paths::key(path) == key)
            .map(|(_, value)| value)
    })
}

pub(crate) fn slot<'a, V: Default>(map: &'a mut BTreeMap<String, V>, project: &str) -> &'a mut V {
    let key = paths::key(project);
    let known = if map.contains_key(project) {
        None
    } else {
        map.keys().find(|path| paths::key(path) == key).cloned()
    };
    map.entry(known.unwrap_or_else(|| project.to_string()))
        .or_default()
}

pub(crate) fn add_path(list: &mut Vec<String>, path: &str) {
    let key = paths::key(path);
    if !list.iter().any(|item| paths::key(item) == key) {
        list.push(path.to_string());
    }
}

pub(crate) fn remove_path(list: &mut Vec<String>, path: &str) {
    let key = paths::key(path);
    list.retain(|item| paths::key(item) != key);
}
