use super::{
    Locations, Read, Reporter, Resolver, Source, SourceStatus,
    walk::{Entry, list, walk},
};
use crate::{
    Code, Error, paths,
    store::{self, LaunchProfile, ProjectOverride, Store, StoredProject},
    text,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Mutex,
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, from = "String")]
pub enum Thumbnail {
    File(PathBuf),
    Data(String),
}

impl From<String> for Thumbnail {
    fn from(value: String) -> Self {
        if value.starts_with("data:") {
            Self::Data(value)
        } else {
            Self::File(value.into())
        }
    }
}

impl Thumbnail {
    fn parse(value: &str) -> Self {
        match value.strip_prefix("local-file://") {
            Some(encoded) => Self::File(paths::absolute(percent_decode(encoded))),
            None => value.to_string().into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub path: PathBuf,
    pub name: String,
    pub version: String,
    pub engine_version: Option<String>,
    pub last_modified: f64,
    pub thumbnail: Option<Thumbnail>,
    pub launch_profiles: Vec<LaunchProfile>,
}

#[derive(Clone, Debug, Default)]
pub struct ProjectInput {
    pub folders: Vec<PathBuf>,
    pub manual: Vec<StoredProject>,
    pub hidden: Vec<String>,
    pub overrides: HashMap<String, ProjectOverride>,
    pub errors: Vec<Error>,
}

impl ProjectInput {
    pub fn load(store: &Store) -> Self {
        fn take<T: Default>(result: Result<T, Error>, errors: &mut Vec<Error>) -> T {
            result.unwrap_or_else(|error| {
                errors.push(error);
                T::default()
            })
        }
        let mut errors = Vec::new();
        let config = take(store.read(&store::CONFIG), &mut errors);
        Self {
            folders: config.project_paths.iter().map(PathBuf::from).collect(),
            manual: take(store.read(&store::PROJECTS), &mut errors),
            hidden: take(store.read(&store::EXCLUDED), &mut errors),
            overrides: config
                .project_overrides
                .into_iter()
                .map(|(path, value)| (paths::key(path), value))
                .collect(),
            errors,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ProjectScan {
    pub projects: Vec<Project>,
    pub sources: Vec<SourceStatus>,
    pub errors: Vec<Error>,
    pub directories: usize,
    pub cancelled: bool,
}

struct Collector<'a> {
    input: &'a ProjectInput,
    reporter: &'a Reporter<Project>,
    resolver: Resolver,
    seen: Mutex<HashSet<String>>,
    projects: Mutex<Vec<Project>>,
}

impl Collector<'_> {
    fn add(&self, path: &Path, stored: Option<&StoredProject>) -> bool {
        let path = paths::absolute(path);
        let key = paths::absolute_key(&path);
        let Some(last_modified) = modified(&path) else {
            return false;
        };
        if !self.seen.lock().unwrap().insert(key.clone()) {
            return true;
        }
        let version = association(&path)
            .or_else(|| {
                stored
                    .map(|project| project.version.clone())
                    .filter(|version| !version.is_empty())
            })
            .unwrap_or_else(|| "Unknown".into());
        let changes = self.input.overrides.get(&key);
        let text = |value: Option<&String>| value.filter(|text| !text.is_empty()).cloned();
        let project = Project {
            name: text(changes.and_then(|item| item.name.as_ref()))
                .or_else(|| text(stored.map(|item| &item.name)))
                .unwrap_or_else(|| {
                    path.file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                }),
            engine_version: self.resolver.version(&path, &version),
            version,
            last_modified,
            thumbnail: text(changes.and_then(|item| item.thumbnail.as_ref()))
                .or_else(|| text(stored.and_then(|item| item.thumbnail.as_ref())))
                .map(|value| Thumbnail::parse(&value))
                .or_else(|| screenshot(&path).map(Thumbnail::File)),
            launch_profiles: changes
                .and_then(|item| item.launch_profiles.clone())
                .or_else(|| stored.and_then(|item| item.launch_profiles.clone()))
                .unwrap_or_default(),
            path,
        };
        self.reporter.found(project.clone());
        self.projects.lock().unwrap().push(project);
        true
    }
}

pub fn scan_projects(
    locations: &Locations,
    input: &ProjectInput,
    reporter: &Reporter<Project>,
) -> ProjectScan {
    let collector = Collector {
        input,
        reporter,
        resolver: Resolver::new(locations),
        seen: Mutex::new(input.hidden.iter().map(paths::key).collect()),
        projects: Mutex::default(),
    };
    let mut sources = Vec::new();
    let mut record = |source, present, results: Vec<bool>, errors| {
        let found = results.iter().filter(|found| **found).count();
        sources.push(SourceStatus::new(
            source,
            present,
            found,
            results.len() - found,
            errors,
        ));
    };

    let manual = input
        .manual
        .iter()
        .take_while(|_| !reporter.cancel.is_cancelled())
        .map(|project| collector.add(Path::new(&project.path), Some(project)))
        .collect();
    record(Source::Manual, !input.manual.is_empty(), manual, Vec::new());

    let recent = editor_projects(locations);
    let results = recent
        .items
        .iter()
        .take_while(|_| !reporter.cancel.is_cancelled())
        .map(|path| collector.add(path, None))
        .collect();
    record(
        Source::EditorSettings,
        recent.present,
        results,
        recent.errors,
    );

    let results = Mutex::new(Vec::new());
    let walked = walk(
        &input.folders,
        &reporter.cancel,
        &|directories, path| reporter.progress(directories, path),
        &|_, entries, _| {
            for entry in entries.iter().filter(|entry| entry.is_project()) {
                let found = collector.add(&entry.path, None);
                results.lock().unwrap().push(found);
            }
        },
    );
    record(
        Source::Folders,
        walked.directories > 0,
        results.into_inner().unwrap(),
        walked.errors,
    );

    let mut projects = collector.projects.into_inner().unwrap();
    projects.sort_by(|a, b| {
        b.last_modified
            .total_cmp(&a.last_modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    ProjectScan {
        projects,
        sources,
        errors: input.errors.clone(),
        directories: walked.directories,
        cancelled: reporter.cancel.is_cancelled(),
    }
}

pub(crate) fn modified(path: &Path) -> Option<f64> {
    let metadata = fs::metadata(path).ok().filter(|item| item.is_file())?;
    let time = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(time.as_secs_f64() * 1000.0)
}

pub(crate) fn association(path: &Path) -> Option<String> {
    let project: Value = serde_json::from_str(&text::read(path).ok()?).ok()?;
    project["EngineAssociation"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn screenshot(project: &Path) -> Option<PathBuf> {
    let file = project.parent()?.join("Saved").join("AutoScreenshot.png");
    file.is_file().then_some(file)
}

fn editor_projects(locations: &Locations) -> Read<PathBuf> {
    let mut read = Read::default();
    let Some(root) = &locations.unreal_settings else {
        return read;
    };
    let folders = |dir: &Path| {
        let mut folders = list(dir).unwrap_or_default();
        folders.retain(|entry| entry.is_dir);
        folders
    };
    let mut created = HashSet::new();
    for version in folders(root) {
        for platform in folders(&version.path.join("Saved").join("Config")) {
            let file = platform.path.join("EditorSettings.ini");
            let text = match text::read(&file) {
                Ok(text) => text,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    read.errors.push(Error::new(Code::SourceRead, file, error));
                    continue;
                }
            };
            read.present = true;
            let (recent, parents) = parse_editor_settings(&text);
            read.items.extend(recent);
            created.extend(parents.into_iter().map(paths::absolute));
        }
    }
    let projects = |entries: &[Entry]| -> Vec<PathBuf> {
        entries
            .iter()
            .filter(|entry| entry.is_project())
            .map(|entry| entry.path.clone())
            .collect()
    };
    for parent in created {
        let entries = list(&parent).unwrap_or_default();
        read.items.extend(projects(&entries));
        for folder in entries.iter().filter(|entry| entry.is_dir) {
            read.items
                .extend(projects(&list(&folder.path).unwrap_or_default()));
        }
    }
    let mut seen = HashSet::new();
    read.items.retain(|path| seen.insert(paths::key(path)));
    read
}

fn parse_editor_settings(text: &str) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut recent, mut created) = (Vec::new(), Vec::new());
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let path = match value.split_once("ProjectName=\"") {
            Some((_, rest)) => rest.split('"').next().unwrap_or_default(),
            None => value.trim_matches('"'),
        };
        if path.is_empty() {
            continue;
        }
        match key.trim().trim_start_matches(['+', '.']) {
            "RecentlyOpenedProjectFiles" => recent.push(path.into()),
            "CreatedProjectPaths" => created.push(path.into()),
            _ => {}
        }
    }
    (recent, created)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let code = (bytes[index] == b'%')
            .then(|| text.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        output.push(code.unwrap_or(bytes[index]));
        index += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&output).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_editor_settings_of_both_generations() {
        let text = concat!(
            "[/Script/UnrealEd.EditorSettings]\r\n",
            "CreatedProjectPaths=C:\\Work\r\n",
            "RecentlyOpenedProjectFiles=(ProjectName=\"C:/Work/A B/A.uproject\",LastOpenTime=2026.02.02-19.41.30)\r\n",
            "+RecentlyOpenedProjectFiles=D:/Old/Old.uproject\r\n",
            "RecentlyOpenedProjectFiles=\r\n",
        );
        assert_eq!(
            parse_editor_settings(text),
            (
                vec![
                    "C:/Work/A B/A.uproject".into(),
                    "D:/Old/Old.uproject".into()
                ],
                vec![r"C:\Work".into()]
            )
        );
    }

    #[test]
    fn reads_legacy_thumbnails() {
        assert_eq!(percent_decode("C%3A%2FA%20%C3%A7%zz%"), "C:/A ç%zz%");
        assert_eq!(
            Thumbnail::parse("data:image/png;base64,AA"),
            Thumbnail::Data("data:image/png;base64,AA".into())
        );
        assert!(matches!(
            Thumbnail::parse("local-file://C%3A%2Fa.png"),
            Thumbnail::File(_)
        ));
    }
}
