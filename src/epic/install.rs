use super::{
    Kind, VaultItem,
    download::{DATA, open_locked, require_space, saved_manifest},
};
use crate::{
    Code, Error,
    detect::find_editor,
    files::{ProjectDir, Tree, TreeFile, inside, overwrite, plain_relative, replace},
    jobs::Control,
    paths,
    projects::copy_project,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

const WORK: &str = "Saved/UnrealHub";
const PREFIX: &str = "install-";
const LOCK: &str = "install.lock";
const JOURNAL: &str = "journal.json";
const NEW: &str = "new";
const BACKUP: &str = "backup";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallTarget {
    Project(PathBuf),
    Engine(PathBuf),
    NewProject { folder: PathBuf, name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnConflict {
    Overwrite,
    Skip,
}

#[derive(Debug, Serialize)]
pub struct InstallPlan {
    pub kind: Kind,
    pub target: InstallTarget,
    pub destination: PathBuf,
    pub files: usize,
    pub size: u64,
    pub conflicts: Vec<PathBuf>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    base: &'static str,
    #[serde(skip)]
    source: PathBuf,
    #[serde(skip)]
    entries: Vec<TreeFile>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Installed {
    pub path: PathBuf,
    pub files: usize,
    pub kept: Vec<PathBuf>,
    pub backup: Option<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
struct Journal {
    files: Vec<String>,
    folders: Vec<String>,
}

pub fn plan_install(
    item: &VaultItem,
    kind: Option<&Kind>,
    target: InstallTarget,
    control: &Control,
) -> Result<InstallPlan, Error> {
    let unsupported = |detail: &str| Error::new(Code::PackageUnsupported, &item.path, detail);
    if !item.complete {
        let detail = "the download is unfinished";
        return Err(Error::new(Code::DownloadIncomplete, &item.path, detail));
    }
    let known = kind.filter(|kind| !matches!(kind, Kind::Other(_)));
    let kind = known
        .or(item.kind.as_ref())
        .ok_or_else(|| unsupported("unknown package type"))?;
    let data = inside(&item.path, Path::new(DATA))?;
    let (source, base, root) = match (kind, &target) {
        (Kind::AssetPack, InstallTarget::Project(project)) => {
            ("Content", "Content", ProjectDir::open(project)?.dir)
        }
        (Kind::CodePlugin, InstallTarget::Project(project)) => {
            ("Engine/Plugins", "Plugins", ProjectDir::open(project)?.dir)
        }
        (Kind::CodePlugin, InstallTarget::Engine(engine)) => {
            let engine = paths::absolute(engine);
            if find_editor(&engine).is_none() {
                return Err(Error::new(Code::EngineMissing, engine, "no editor"));
            }
            ("Engine/Plugins", "Plugins", engine.join("Engine"))
        }
        (Kind::CompleteProject, InstallTarget::NewProject { folder, name }) => {
            let folder = paths::absolute(folder);
            let destination = folder.join(name);
            if fs::symlink_metadata(&destination).is_ok() {
                return Err(Error::new(Code::AlreadyExists, destination, "exists"));
            }
            let tree = Tree::read(&data, &[], control)?.complete()?;
            return Ok(InstallPlan {
                kind: kind.clone(),
                destination,
                files: tree.files.len(),
                size: tree.size,
                conflicts: Vec::new(),
                root: folder,
                base: "",
                source: data,
                entries: Vec::new(),
                target,
            });
        }
        _ => return Err(unsupported("wrong target for this package type")),
    };
    let folder = inside(&data, Path::new(source))?;
    if !folder.is_dir() {
        return Err(unsupported("the package has no files for this target"));
    }
    let mut tree = Tree::read(&folder, &[], control)?.complete()?;
    if let Some(manifest) = saved_manifest(&item.path) {
        let key = |path: &Path| paths::absolute_key(path);
        let mut listed: HashSet<_> = manifest
            .files
            .iter()
            .filter_map(|file| file.path.strip_prefix(Path::new(source)).ok())
            .map(key)
            .collect();
        tree.files.retain(|file| listed.remove(&key(&file.path)));
        if !listed.is_empty() {
            let detail = "a file of the package is missing";
            return Err(Error::new(Code::DownloadIncomplete, &item.path, detail));
        }
    }
    if tree.files.is_empty() {
        return Err(unsupported("the package is empty"));
    }
    recover(&root)?;
    Ok(InstallPlan {
        kind: kind.clone(),
        destination: root.join(base),
        files: tree.files.len(),
        size: tree.files.iter().map(|file| file.size).sum(),
        conflicts: conflicts(&root, base, &tree.files)?,
        root,
        base,
        source: folder,
        entries: tree.files,
        target,
    })
}

pub fn install(
    plan: &InstallPlan,
    on_conflict: OnConflict,
    control: &Control,
) -> Result<Installed, Error> {
    if let InstallTarget::NewProject { name, .. } = &plan.target {
        return install_project(plan, name, control);
    }
    let work = inside(&plan.root, Path::new(WORK))?;
    fs::create_dir_all(&work).map_err(|error| failed(&work, error))?;
    let _lock = recover(&plan.root)?;
    let existing = conflicts(&plan.root, plan.base, &plan.entries)?;
    if existing != plan.conflicts {
        let detail = "the target folder changed after the preview";
        return Err(Error::new(Code::FileChanged, &plan.destination, detail));
    }
    let existing: HashSet<_> = existing.iter().collect();
    let chosen: Vec<_> = plan
        .entries
        .iter()
        .map(|file| (&file.path, file.size, Path::new(plan.base).join(&file.path)))
        .filter(|(_, _, target)| on_conflict == OnConflict::Overwrite || !existing.contains(target))
        .collect();
    let size = chosen.iter().map(|(_, size, _)| size).sum();
    require_space(&work, size)?;

    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
    let work = work.join(format!("{PREFIX}{stamp}"));
    let staged = work.join(NEW);
    let result = (|| {
        fs::create_dir(&work).map_err(|error| failed(&work, error))?;
        let mut done = 0;
        for (path, size, target) in &chosen {
            control.check()?;
            let from = plan.source.join(path);
            control.report(done, plan.size, &from);
            copy_into(&from, &staged.join(target)).map_err(|error| failed(&from, error))?;
            done += size;
        }
        let targets: Vec<_> = chosen.iter().map(|(_, _, target)| &**target).collect();
        let journal = journal(&plan.root, &targets)?;
        let bytes = serde_json::to_vec(&journal).unwrap_or_default();
        overwrite(&work.join(JOURNAL), &bytes).map_err(|error| failed(&work, error))?;
        for folder in &journal.folders {
            let folder = plan.root.join(folder);
            fs::create_dir(&folder).map_err(|error| failed(&folder, error))?;
        }
        for target in targets {
            control.check()?;
            place(
                &plan.root,
                &work,
                target,
                existing.contains(&target.to_path_buf()),
            )?;
        }
        control.check()
    })();
    if let Err(error) = result {
        undo(&plan.root, &work)?;
        return Err(error);
    }
    let commit = work.join(JOURNAL);
    fs::remove_file(&commit).map_err(|error| failed(&commit, error))?;
    clean(&work);
    let backup = work.join(BACKUP);
    Ok(Installed {
        path: plan.destination.clone(),
        files: chosen.len(),
        kept: match on_conflict {
            OnConflict::Skip => plan.conflicts.clone(),
            OnConflict::Overwrite => Vec::new(),
        },
        backup: backup.is_dir().then_some(backup),
    })
}

fn install_project(plan: &InstallPlan, name: &str, control: &Control) -> Result<Installed, Error> {
    let mut projects = Vec::new();
    for entry in fs::read_dir(&plan.source)
        .map_err(|error| Error::new(Code::FileRead, &plan.source, error))?
        .flatten()
    {
        projects.extend(ProjectDir::open(entry.path()));
    }
    let [project] = &projects[..] else {
        let detail = "expected one .uproject file";
        return Err(Error::new(Code::PackageUnsupported, &plan.source, detail));
    };
    fs::create_dir_all(&plan.root).map_err(|error| failed(&plan.root, error))?;
    require_space(&plan.root, plan.size)?;
    let copied = copy_project(project, &plan.root, name, &[], control)?;
    Ok(Installed {
        path: copied.path,
        files: copied.files,
        kept: copied.skipped,
        backup: None,
    })
}

fn failed(path: &Path, error: io::Error) -> Error {
    Error::new(Code::FileWrite, path, error)
}

fn conflicts(root: &Path, base: &str, files: &[TreeFile]) -> Result<Vec<PathBuf>, Error> {
    let mut found = Vec::new();
    for file in files {
        let relative = Path::new(base).join(&file.path);
        let target = inside(root, &relative)?;
        match fs::symlink_metadata(&target) {
            Ok(item) if item.is_file() => found.push(relative),
            Ok(_) => {
                let detail = "a folder has the name of a file";
                return Err(Error::new(Code::UnsafePath, target, detail));
            }
            Err(_) => {}
        }
    }
    found.sort();
    Ok(found)
}

fn copy_into(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(from, to).map(drop)
}

fn journal(root: &Path, targets: &[&Path]) -> Result<Journal, Error> {
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_string)
            .ok_or_else(|| Error::new(Code::InvalidName, path, "not a Unicode name"))
    };
    let mut folders = BTreeSet::new();
    for target in targets {
        for folder in target.ancestors().skip(1) {
            if folder.as_os_str().is_empty() || folders.contains(folder) {
                break;
            }
            if !root.join(folder).exists() {
                folders.insert(folder);
            }
        }
    }
    Ok(Journal {
        files: targets
            .iter()
            .map(|path| text(path))
            .collect::<Result<_, _>>()?,
        folders: folders.into_iter().map(text).collect::<Result<_, _>>()?,
    })
}

fn place(root: &Path, work: &Path, relative: &Path, replaces: bool) -> Result<(), Error> {
    let target = inside(root, relative)?;
    let exists = fs::symlink_metadata(&target).is_ok();
    if exists != replaces {
        return Err(Error::new(Code::FileChanged, target, "changed meanwhile"));
    }
    let backup = work.join(BACKUP).join(relative);
    let moved = || {
        if exists {
            backup.parent().map_or(Ok(()), fs::create_dir_all)?;
            replace(&target, &backup)?;
        }
        replace(&work.join(NEW).join(relative), &target)
    };
    moved().map_err(|error| failed(&target, error))
}

fn undo(root: &Path, work: &Path) -> Result<(), Error> {
    let path = work.join(JOURNAL);
    let corrupt = |detail: &str| Error::new(Code::FileCorrupt, &path, detail);
    match fs::read(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(Error::new(Code::FileRead, path, error)),
        Ok(bytes) => {
            let journal: Journal =
                serde_json::from_slice(&bytes).map_err(|_| corrupt("not a journal"))?;
            let plain = |name: &String| plain_relative(name).ok_or_else(|| corrupt("unsafe path"));
            let files: Vec<_> = journal.files.iter().map(plain).collect::<Result<_, _>>()?;
            let folders: Vec<_> = journal
                .folders
                .iter()
                .map(plain)
                .collect::<Result<_, _>>()?;
            for relative in files.iter().rev() {
                let target = inside(root, relative)?;
                take_back(work, relative, &target).map_err(|error| failed(&target, error))?;
            }
            for relative in folders.iter().rev() {
                let _ = fs::remove_dir(inside(root, relative)?);
            }
            fs::remove_file(&path).map_err(|error| failed(&path, error))?;
        }
    }
    clean(work);
    Ok(())
}

fn take_back(work: &Path, relative: &Path, target: &Path) -> io::Result<()> {
    let staged = work.join(NEW).join(relative);
    let backup = work.join(BACKUP).join(relative);
    if !staged.exists() {
        staged.parent().map_or(Ok(()), fs::create_dir_all)?;
        match replace(target, &staged) {
            Err(error) if error.kind() == ErrorKind::NotFound => fs::write(&staged, "")?,
            result => result?,
        }
    }
    if backup.exists() {
        replace(&backup, target)?;
    }
    Ok(())
}

fn clean(work: &Path) {
    let _ = fs::remove_dir_all(work.join(NEW));
    remove_empty(work);
}

fn remove_empty(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty(&entry.path());
        }
    }
    let _ = fs::remove_dir(folder);
}

fn recover(root: &Path) -> Result<Option<fs::File>, Error> {
    let folder = inside(root, Path::new(WORK))?;
    if !folder.is_dir() {
        return Ok(None);
    }
    let lock = open_locked(&inside(&folder, Path::new(LOCK))?)?;
    let entries = fs::read_dir(&folder).map_err(|error| Error::new(Code::FileRead, &folder, error));
    for entry in entries?.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with(PREFIX)
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
        {
            undo(root, &entry.path())?;
        }
    }
    Ok(Some(lock))
}
