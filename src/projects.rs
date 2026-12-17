use crate::{
    Code, Error,
    detect::{Engine, EngineKind, Locations, modified, walk::walk},
    files::{GENERATED, ProjectDir, Tree, is_file_name, replace},
    jobs::Control,
    paths, recycle,
    store::{self, ProjectSize, SIZES, Store},
    uproject::Uproject,
};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process,
    sync::Mutex,
};

pub const CACHE_FOLDERS: [&str; 2] = ["Intermediate", "DerivedDataCache"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Copied {
    pub path: PathBuf,
    pub files: usize,
    pub size: u64,
    pub skipped: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Stats {
    pub blueprints: usize,
    pub assets: usize,
    pub maps: usize,
    pub cpp: usize,
    pub headers: usize,
}

pub fn clean_cache(project: &Path, control: &Control) -> Result<(), Error> {
    let project = ProjectDir::open(project)?;
    let mut folders = Vec::new();
    for name in CACHE_FOLDERS {
        let folder = project.inside(name)?;
        if folder.is_dir() {
            folders.push(folder);
        }
    }
    for folder in folders {
        let failed = |error| Error::new(Code::FileWrite, &folder, error);
        let entries: Vec<_> = fs::read_dir(&folder)
            .and_then(Iterator::collect)
            .map_err(failed)?;
        for (index, entry) in entries.iter().enumerate() {
            control.check()?;
            let path = entry.path();
            control.report(index as u64, entries.len() as u64, &path);
            entry
                .file_type()
                .and_then(|kind| remove(&path, kind))
                .map_err(|error| Error::new(Code::FileWrite, &path, error))?;
        }
        fs::remove_dir(&folder).map_err(failed)?;
    }
    Ok(())
}

fn remove(path: &Path, kind: fs::FileType) -> io::Result<()> {
    if kind.is_dir() {
        fs::remove_dir_all(path)
    } else if kind.is_symlink() {
        fs::remove_dir(path).or_else(|_| fs::remove_file(path))
    } else {
        fs::remove_file(path)
    }
}

pub fn clone_project(project: &Path, name: &str, control: &Control) -> Result<Copied, Error> {
    let project = ProjectDir::open(project)?;
    let folder = project.dir.parent().unwrap_or(&project.dir);
    copy_project(&project, folder, name, GENERATED, control)
}

pub(crate) fn copy_project(
    project: &ProjectDir,
    folder: &Path,
    name: &str,
    skipped: &[&str],
    control: &Control,
) -> Result<Copied, Error> {
    if !is_file_name(name) {
        return Err(Error::new(Code::InvalidName, name, "not a folder name"));
    }
    let target = folder.join(name);
    let exists = |path: &Path| Error::new(Code::AlreadyExists, path, "already exists");
    if fs::symlink_metadata(&target).is_ok() {
        return Err(exists(&target));
    }
    let tree = Tree::read(&project.dir, skipped, control)?.complete()?;
    let file = PathBuf::from(format!("{name}.uproject"));
    let source = Path::new(project.file.file_name().unwrap_or_default());
    let key = paths::key(&file);
    if tree
        .files
        .iter()
        .any(|item| item.path != source && paths::key(&item.path) == key)
    {
        return Err(exists(&project.dir.join(file)));
    }
    let partial = target.with_file_name(format!("{name}.{}.partial", process::id()));
    fs::create_dir(&partial).map_err(|error| Error::new(Code::FileWrite, &partial, error))?;
    let copied = copy(&project.dir, &partial, &tree, source, &file, control).and_then(|()| {
        replace(&partial, &target).map_err(|error| Error::new(Code::FileWrite, &target, error))
    });
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(&partial);
        return Err(error);
    }
    Ok(Copied {
        path: target.join(file),
        files: tree.files.len(),
        size: tree.size,
        skipped: tree.links,
    })
}

fn copy(
    from: &Path,
    to: &Path,
    tree: &Tree,
    source: &Path,
    renamed: &Path,
    control: &Control,
) -> Result<(), Error> {
    for directory in &tree.directories {
        let path = to.join(directory);
        fs::create_dir(&path).map_err(|error| Error::new(Code::FileWrite, &path, error))?;
    }
    let mut done = 0;
    for file in &tree.files {
        control.check()?;
        let path = from.join(&file.path);
        control.report(done, tree.size, &path);
        let target = if file.path == source {
            renamed
        } else {
            &file.path
        };
        fs::copy(&path, to.join(target))
            .map_err(|error| Error::new(Code::FileWrite, &path, error))?;
        done += file.size;
    }
    control.check()
}

pub fn delete_project(project: &Path, control: &Control) -> Result<(), Error> {
    let project = ProjectDir::open(project)?;
    let refuse = |path: &Path, detail: &str| Err(Error::new(Code::UnsafePath, path, detail));
    if fs::symlink_metadata(&project.dir).is_ok_and(|item| item.is_symlink()) {
        return refuse(&project.dir, "link or junction");
    }
    let home = paths::variable(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let real = paths::canonical(&project.dir);
    if home.is_some_and(|home| paths::canonical(&home).starts_with(&real)) {
        return refuse(&project.dir, "contains the user folder");
    }
    let nested = Mutex::new(None);
    walk(
        std::slice::from_ref(&project.dir),
        &control.cancel,
        &|count, path| control.report(count as u64, 0, path),
        &|directory, entries, build| {
            let other = directory != project.dir && entries.iter().any(|entry| entry.is_project());
            if other || build.is_some() {
                *nested.lock().unwrap() = Some(directory.to_path_buf());
            }
        },
    );
    control.check()?;
    if let Some(path) = nested.into_inner().unwrap() {
        return refuse(&path, "another project or engine is inside");
    }
    recycle::recycle(&project.dir, control)
}

pub fn engine_association(engine: &Engine, locations: &Locations) -> Result<String, Error> {
    let key = paths::key(paths::canonical(&engine.path));
    let registered = locations
        .registry
        .builds
        .items
        .iter()
        .find(|(_, path)| paths::key(paths::canonical(path)) == key);
    match registered {
        Some((name, _)) => Ok(name.clone()),
        None if engine.kind == EngineKind::Installed => {
            Ok(format!("{}.{}", engine.version.major, engine.version.minor))
        }
        None => Err(Error::new(
            Code::EngineUnregistered,
            &engine.path,
            "source build is not registered",
        )),
    }
}

pub fn switch_engine(project: &Path, association: &str) -> Result<Option<PathBuf>, Error> {
    let mut file = Uproject::open(&ProjectDir::open(project)?)?;
    if file.association()? == association {
        return Ok(None);
    }
    file.set_association(association);
    let backup = file.back_up()?;
    file.save()?;
    Ok(Some(backup))
}

pub fn project_size(project: &Path, control: &Control) -> Result<u64, Error> {
    let project = ProjectDir::open(project)?;
    Ok(Tree::read(&project.dir, &[], control)?.size)
}

pub fn folder_size(folder: &Path, control: &Control) -> Result<u64, Error> {
    let mut size = 0;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(path) = pending.pop() {
        control.check()?;
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(item) if item.is_dir() => pending.push(entry.path()),
                Ok(item) if item.is_file() => size += item.len(),
                _ => {}
            }
        }
    }
    Ok(size)
}

pub fn cached_size(store: &Store, project: &str) -> Result<Option<u64>, Error> {
    let sizes = store.read(&SIZES)?;
    Ok(store::find(&sizes, project)
        .filter(|cached| Some(cached.last_modified) == modified(Path::new(project)))
        .map(|cached| cached.size))
}

pub fn measure_size(store: &Store, project: &str, control: &Control) -> Result<u64, Error> {
    let size = project_size(Path::new(project), control)?;
    if let Some(last_modified) = modified(Path::new(project)) {
        store.update(&SIZES, |sizes| {
            let cached: &mut ProjectSize = store::slot(sizes, project);
            cached.size = size;
            cached.last_modified = last_modified;
        })?;
    }
    Ok(size)
}

pub fn project_stats(project: &Path, control: &Control) -> Result<Stats, Error> {
    let project = ProjectDir::open(project)?;
    let mut stats = Stats::default();
    for folder in ["Content", "Source"] {
        let folder = project.inside(folder)?;
        if !folder.is_dir() {
            continue;
        }
        for file in Tree::read(&folder, &[], control)?.files {
            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
            let extension = file.path.extension().unwrap_or_default().to_string_lossy();
            match &*extension.to_lowercase() {
                "uasset" => {
                    stats.assets += 1;
                    if name.starts_with("BP_") || name.contains("Blueprint") {
                        stats.blueprints += 1;
                    }
                }
                "umap" => stats.maps += 1,
                "cpp" => stats.cpp += 1,
                "h" => stats.headers += 1,
                _ => {}
            }
        }
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::is_file_name;

    #[test]
    fn accepts_only_plain_folder_names() {
        for name in ["Game", "Öykü 2", ".hidden", "Community", "a.b"] {
            assert!(is_file_name(name), "{name}");
        }
        for name in [
            "", ".", "..", "a/b", r"a\b", r"..\x", "C:x", " a", "a ", "a.", "nul", "COM1.x", "a\n",
            "a*", "nul .txt", "LPT¹", "conin$", "a:b",
        ] {
            assert!(!is_file_name(name), "{name}");
        }
    }
}
