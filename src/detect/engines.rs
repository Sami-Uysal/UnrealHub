use super::{Locations, Read, Reporter, Source, SourceStatus, Version, walk::walk};
use crate::{Code, Error, paths, text};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineKind {
    Installed,
    Source,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Build {
    pub version: Version,
    pub kind: EngineKind,
}

impl Build {
    pub fn read(directory: &Path) -> Option<Self> {
        let engine = directory.join("Engine");
        let text = text::read(&engine.join("Build").join("Build.version")).ok()?;
        let build: Value = serde_json::from_str(&text).ok()?;
        let part = |name: &str| u32::try_from(build[name].as_u64()?).ok();
        let version = Version {
            major: part("MajorVersion")?,
            minor: part("MinorVersion")?,
            patch: part("PatchVersion")?,
        };
        let installed = engine.join("Build").join("InstalledBuild.txt").exists();
        if !installed && !engine.join("Source").is_dir() && !engine.join("Binaries").is_dir() {
            return None;
        }
        Some(Self {
            version,
            kind: if installed {
                EngineKind::Installed
            } else {
                EngineKind::Source
            },
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Engine {
    pub path: PathBuf,
    pub version: Version,
    #[serde(rename = "type")]
    pub kind: EngineKind,
    pub editor: Option<PathBuf>,
    pub sources: Vec<Source>,
    pub incomplete: bool,
    pub needs_repair: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct EngineScan {
    pub engines: Vec<Engine>,
    pub sources: Vec<SourceStatus>,
    pub directories: usize,
    pub cancelled: bool,
}

#[derive(Debug, Default)]
struct Candidate {
    path: PathBuf,
    incomplete: bool,
    needs_repair: bool,
}

impl From<PathBuf> for Candidate {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }
}

#[derive(Default)]
struct Found {
    engines: Vec<Engine>,
    index: HashMap<String, usize>,
}

impl Found {
    fn add(&mut self, source: Source, candidate: Candidate, build: Build) -> Option<Engine> {
        let key = paths::absolute_key(&paths::canonical(&candidate.path));
        if let Some(&index) = self.index.get(&key) {
            let sources = &mut self.engines[index].sources;
            if !sources.contains(&source) {
                sources.push(source);
            }
            return None;
        }
        let path = paths::absolute(&candidate.path);
        let engine = Engine {
            editor: find_editor(&path),
            path,
            version: build.version,
            kind: build.kind,
            sources: vec![source],
            incomplete: candidate.incomplete,
            needs_repair: candidate.needs_repair,
        };
        self.index.insert(key, self.engines.len());
        self.engines.push(engine.clone());
        Some(engine)
    }
}

pub fn scan_engines(
    locations: &Locations,
    folders: &[PathBuf],
    reporter: &Reporter<Engine>,
) -> EngineScan {
    let registry = |read: &Read<(String, PathBuf)>| Read {
        items: read
            .items
            .iter()
            .map(|(_, path)| path.clone().into())
            .collect(),
        present: read.present,
        errors: read.errors.clone(),
    };
    let reads: [(Source, Read<Candidate>); 4] = [
        (Source::LauncherV2, launcher_v2(locations)),
        (Source::UserRegistry, registry(&locations.registry.builds)),
        (
            Source::MachineRegistry,
            registry(&locations.registry.installed),
        ),
        (Source::LegacyLauncher, legacy_launcher(locations)),
    ];

    let mut found = Found::default();
    let mut sources = Vec::new();
    for (source, read) in reads {
        let (mut valid, mut stale) = (0, 0);
        for candidate in read.items {
            match Build::read(&candidate.path) {
                Some(build) => {
                    valid += 1;
                    if let Some(engine) = found.add(source, candidate, build) {
                        reporter.found(engine);
                    }
                }
                None => stale += 1,
            }
        }
        sources.push(SourceStatus::new(
            source,
            read.present,
            valid,
            stale,
            read.errors,
        ));
    }

    let count = Mutex::new(0);
    let shared = Mutex::new(found);
    let walked = walk(
        folders,
        &reporter.cancel,
        &|directories, path| reporter.progress(directories, path),
        &|directory, _, build| {
            if let Some(build) = build {
                *count.lock().unwrap() += 1;
                let candidate = directory.to_path_buf().into();
                let added = shared
                    .lock()
                    .unwrap()
                    .add(Source::Folders, candidate, build);
                if let Some(engine) = added {
                    reporter.found(engine);
                }
            }
        },
    );
    sources.push(SourceStatus::new(
        Source::Folders,
        walked.directories > 0,
        count.into_inner().unwrap(),
        folders.iter().filter(|folder| !folder.is_dir()).count(),
        walked.errors,
    ));

    let mut engines = shared.into_inner().unwrap().engines;
    engines.sort_by(|a, b| b.version.cmp(&a.version).then_with(|| a.path.cmp(&b.path)));
    EngineScan {
        engines,
        sources,
        directories: walked.directories,
        cancelled: reporter.cancel.is_cancelled(),
    }
}

fn read_json(file: &Path, read: &mut Read<Candidate>) -> Option<Value> {
    let text = match text::read(file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            read.errors.push(Error::new(Code::SourceRead, file, error));
            return None;
        }
    };
    read.present = true;
    serde_json::from_str(&text)
        .map_err(|error| {
            read.errors
                .push(Error::new(Code::SourceCorrupt, file, error));
        })
        .ok()
}

fn location(value: &Value) -> Option<PathBuf> {
    value
        .as_str()
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
}

fn launcher_v2(locations: &Locations) -> Read<Candidate> {
    let mut read = Read::default();
    let Some(dir) = locations.epic_dir() else {
        return read;
    };
    let file = dir.join("cache").join("prod").join("engines-cache.json");
    match read_json(&file, &mut read) {
        Some(Value::Array(items)) => {
            read.items = items
                .iter()
                .filter_map(|item| {
                    Some(Candidate {
                        path: location(&item["installLocation"])?,
                        incomplete: item["incomplete"] == true,
                        needs_repair: item["needsRepair"] == true,
                    })
                })
                .collect();
        }
        Some(_) => read
            .errors
            .push(Error::new(Code::SourceCorrupt, file, "expected a list")),
        None => {}
    }
    read
}

fn legacy_launcher(locations: &Locations) -> Read<Candidate> {
    let mut read = Read::default();
    let Some(epic) = locations.program_data.as_ref().map(|dir| dir.join("Epic")) else {
        return read;
    };
    let add = |item: &Value, read: &mut Read<Candidate>| {
        let engine = item["AppName"]
            .as_str()
            .and_then(|name| name.get(..3))
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("UE_"));
        if let (true, Some(path)) = (engine, location(&item["InstallLocation"])) {
            read.items.push(path.into());
        }
    };
    let installed = epic
        .join("UnrealEngineLauncher")
        .join("LauncherInstalled.dat");
    if let Some(value) = read_json(&installed, &mut read) {
        match value["InstallationList"].as_array() {
            Some(items) => items.iter().for_each(|item| add(item, &mut read)),
            None => read.errors.push(Error::new(
                Code::SourceCorrupt,
                installed,
                "InstallationList is missing",
            )),
        }
    }
    let manifests = epic
        .join("EpicGamesLauncher")
        .join("Data")
        .join("Manifests");
    for entry in fs::read_dir(manifests).into_iter().flatten().flatten() {
        let file = entry.path();
        if file.extension().is_some_and(|ext| ext == "item")
            && let Some(item) = read_json(&file, &mut read)
        {
            add(&item, &mut read);
        }
    }
    read
}

pub fn find_editor(engine: &Path) -> Option<PathBuf> {
    let binaries = engine.join("Engine").join("Binaries");
    ["UnrealEditor", "UE4Editor"]
        .into_iter()
        .flat_map(|name| {
            [
                binaries.join("Win64").join(format!("{name}.exe")),
                binaries
                    .join("Mac")
                    .join(format!("{name}.app/Contents/MacOS/{name}")),
                binaries.join("Linux").join(name),
            ]
        })
        .find(|file| file.is_file())
}

pub struct Resolver {
    builds: HashMap<String, PathBuf>,
    cache: Mutex<HashMap<PathBuf, Option<Build>>>,
}

impl Resolver {
    pub fn new(locations: &Locations) -> Self {
        let registry = &locations.registry;
        Self {
            builds: registry
                .installed
                .items
                .iter()
                .chain(&registry.builds.items)
                .map(|(name, path)| (association_key(name), path.clone()))
                .collect(),
            cache: Mutex::default(),
        }
    }

    pub fn version(&self, project: &Path, association: &str) -> Option<String> {
        if is_release(association) {
            return Some(association.to_string());
        }
        self.registered(association)
            .or_else(|| self.enclosing(project))
            .map(|(_, build)| build.version.to_string())
    }

    pub fn engine_path(
        &self,
        project: &Path,
        association: &str,
        engines: &[Engine],
    ) -> Option<PathBuf> {
        if let Some((path, _)) = self.registered(association) {
            return Some(path);
        }
        if is_release(association) {
            let prefix = format!("{association}.");
            return engines
                .iter()
                .filter(|engine| format!("{}.", engine.version).starts_with(&prefix))
                .max_by_key(|engine| engine.version)
                .map(|engine| engine.path.clone());
        }
        self.enclosing(project).map(|(path, _)| path)
    }

    fn registered(&self, association: &str) -> Option<(PathBuf, Build)> {
        let path = self.builds.get(&association_key(association))?;
        Some((path.clone(), self.build(path)?))
    }

    fn enclosing(&self, project: &Path) -> Option<(PathBuf, Build)> {
        project
            .ancestors()
            .skip(1)
            .find_map(|directory| Some((directory.to_path_buf(), self.build(directory)?)))
    }

    fn build(&self, directory: &Path) -> Option<Build> {
        let mut cache = self.cache.lock().unwrap();
        *cache
            .entry(directory.to_path_buf())
            .or_insert_with(|| Build::read(directory))
    }
}

fn association_key(association: &str) -> String {
    association.replace(['{', '}'], "").to_lowercase()
}

fn is_release(association: &str) -> bool {
    let parts: Vec<_> = association.split('.').collect();
    matches!(parts.len(), 2 | 3)
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}
