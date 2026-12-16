use super::{engines::Build, scan::Cancel};
use crate::{Code, Error, paths};
use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

const IGNORED: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    ".vs",
    "node_modules",
    "binaries",
    "intermediate",
    "deriveddatacache",
    "saved",
    "obj",
    "bin",
    "$recycle.bin",
    "system volume information",
];
const PROJECT_INTERNALS: &[&str] = &["content", "source", "plugins", "build", "config"];
const ENGINE_INTERNALS: &[&str] = &["engine", "featurepacks", "templates"];
const UNITY_INTERNALS: &[&str] = &["library", "temp", "logs"];
const PROGRESS_STEP: usize = 32;

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub is_file: bool,
}

impl Entry {
    pub fn is_project(&self) -> bool {
        self.is_file && self.name.ends_with(".uproject")
    }
}

type Visit<'a> = dyn Fn(&Path, &[Entry], Option<Build>) + Sync + 'a;

pub struct Walk {
    pub directories: usize,
    pub errors: Vec<Error>,
}

pub fn list(directory: &Path) -> std::io::Result<Vec<Entry>> {
    Ok(fs::read_dir(directory)?
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            Some(Entry {
                path: entry.path(),
                name: entry.file_name().to_string_lossy().to_lowercase(),
                is_dir: kind.is_dir(),
                is_file: kind.is_file(),
            })
        })
        .collect())
}

pub fn walk(
    roots: &[PathBuf],
    cancel: &Cancel,
    progress: &(dyn Fn(usize, &Path) + Sync),
    visit: &Visit,
) -> Walk {
    let mut visited = HashSet::new();
    let mut errors = Vec::new();
    let mut level = start(roots, &mut visited, &mut errors);
    let directories = AtomicUsize::new(0);
    let workers = thread::available_parallelism().map_or(4, |count| count.get().min(8));

    while !level.is_empty() && !cancel.is_cancelled() {
        let next = AtomicUsize::new(0);
        let output = Mutex::new((Vec::new(), Vec::new()));
        let work = || {
            while let Some(directory) = level.get(next.fetch_add(1, Ordering::Relaxed)) {
                if cancel.is_cancelled() {
                    return;
                }
                let entries = match list(directory) {
                    Ok(entries) => entries,
                    Err(error) => {
                        if error.kind() != ErrorKind::NotFound {
                            output.lock().unwrap().1.push(Error::new(
                                Code::ScanDirectory,
                                directory,
                                error,
                            ));
                        }
                        continue;
                    }
                };
                let count = directories.fetch_add(1, Ordering::Relaxed);
                if count.is_multiple_of(PROGRESS_STEP) {
                    progress(count + 1, directory);
                }
                let has_engine = entries
                    .iter()
                    .any(|entry| entry.is_dir && entry.name == "engine");
                let build = has_engine.then(|| Build::read(directory)).flatten();
                visit(directory, &entries, build);
                let children = children(entries, build.is_some());
                output.lock().unwrap().0.extend(children);
            }
        };
        if level.len() < 4 {
            work();
        } else {
            thread::scope(|scope| {
                for _ in 0..workers.min(level.len()) {
                    scope.spawn(work);
                }
            });
        }
        let (found, failed) = output.into_inner().unwrap();
        errors.extend(failed);
        level = found
            .into_iter()
            .filter(|path: &PathBuf| visited.insert(paths::absolute_key(path)))
            .collect();
    }
    Walk {
        directories: directories.into_inner(),
        errors,
    }
}

fn start(
    roots: &[PathBuf],
    visited: &mut HashSet<String>,
    errors: &mut Vec<Error>,
) -> Vec<PathBuf> {
    let mut level = Vec::new();
    for root in roots {
        let mut root = paths::absolute(root);
        match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.is_symlink() => root = paths::canonical(&root),
            Ok(_) => {}
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    errors.push(Error::new(Code::ScanDirectory, root, error));
                }
                continue;
            }
        }
        if !root.is_dir() {
            continue;
        }
        let key = paths::absolute_key(&root);
        let real = paths::absolute_key(&paths::canonical(&root));
        if visited.contains(&key) || visited.contains(&real) {
            continue;
        }
        visited.insert(key);
        visited.insert(real);
        level.push(root);
    }
    level
}

fn children(entries: Vec<Entry>, engine: bool) -> Vec<PathBuf> {
    let has = |name: &str| {
        entries
            .iter()
            .any(|entry| entry.is_dir && entry.name == name)
    };
    let mut skipped = vec![IGNORED];
    if engine {
        skipped.push(ENGINE_INTERNALS);
    }
    if entries.iter().any(Entry::is_project) {
        skipped.push(PROJECT_INTERNALS);
    }
    if has("assets") && has("projectsettings") {
        skipped.push(UNITY_INTERNALS);
    }
    entries
        .into_iter()
        .filter(|entry| entry.is_dir && !skipped.iter().any(|names| names.contains(&&*entry.name)))
        .map(|entry| entry.path)
        .collect()
}
