use crate::{
    Code, Error,
    jobs::Control,
    paths,
    text::{self, Encoding},
};
use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process, thread,
    time::Duration,
};

pub(crate) const GENERATED: &[&str] = &[
    "intermediate",
    "saved",
    "deriveddatacache",
    "binaries",
    ".git",
    ".vs",
];

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectDir {
    pub file: PathBuf,
    pub dir: PathBuf,
}

impl ProjectDir {
    pub fn open(project: impl AsRef<Path>) -> Result<Self, Error> {
        let file = paths::absolute(project);
        let refuse = |detail: &str| Error::new(Code::NotProject, &file, detail);
        let named = file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("uproject"));
        if !named || file.components().any(|part| part == Component::ParentDir) {
            return Err(refuse("not a .uproject path"));
        }
        if !fs::symlink_metadata(&file).is_ok_and(|item| item.is_file()) {
            return Err(refuse("project file is missing"));
        }
        let dir = file
            .parent()
            .filter(|dir| dir.parent().is_some())
            .ok_or_else(|| refuse("project is in a drive root"))?
            .to_path_buf();
        Ok(Self { file, dir })
    }

    pub fn inside(&self, relative: impl AsRef<Path>) -> Result<PathBuf, Error> {
        inside(&self.dir, relative.as_ref())
    }
}

pub(crate) fn inside(root: &Path, relative: &Path) -> Result<PathBuf, Error> {
    let mut path = root.to_path_buf();
    for part in relative.components() {
        let Component::Normal(name) = part else {
            return Err(Error::new(Code::UnsafePath, relative, "not a plain path"));
        };
        path.push(name);
        match fs::symlink_metadata(&path) {
            Ok(item) if item.is_symlink() => {
                return Err(Error::new(Code::UnsafePath, path, "link or junction"));
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(Error::new(Code::FileRead, path, error));
            }
            _ => {}
        }
    }
    if path == root {
        return Err(Error::new(Code::UnsafePath, path, "empty path"));
    }
    Ok(path)
}

pub(crate) fn plain_relative(name: &str) -> Option<PathBuf> {
    name.split(['/', '\\'])
        .map(|part| is_file_name(part).then_some(part))
        .collect()
}

pub(crate) fn is_file_name(name: &str) -> bool {
    const RESERVED: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_lowercase();
    let numbered = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"))
        .is_some_and(|rest| {
            let mut rest = rest.chars();
            rest.next()
                .is_some_and(|last| last.is_ascii_digit() || "¹²³".contains(last))
                && rest.next().is_none()
        });
    !name.is_empty()
        && name.trim() == name
        && !name.ends_with('.')
        && !RESERVED.contains(&&*stem)
        && !numbered
        && !name.contains(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c))
}

pub(crate) struct TextFile {
    path: PathBuf,
    encoding: Encoding,
    original: Vec<u8>,
}

impl TextFile {
    pub fn open(path: PathBuf) -> Result<(Self, String), Error> {
        let original = fs::read(&path).map_err(|error| Error::new(Code::FileRead, &path, error))?;
        let (text, encoding) = text::decode_exact(&original)
            .ok_or_else(|| Error::new(Code::FileCorrupt, &path, "invalid text encoding"))?;
        let file = Self {
            path,
            encoding,
            original,
        };
        Ok((file, text))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(&mut self, text: &str) -> Result<(), Error> {
        let bytes = text::encode(text, self.encoding).ok_or_else(|| {
            let detail = "text does not fit the file encoding";
            Error::new(Code::InvalidValue, &self.path, detail)
        })?;
        if bytes == self.original {
            return Ok(());
        }
        let failed = |error: io::Error| Error::new(Code::FileWrite, &self.path, error);
        if fs::read(&self.path).map_err(failed)? != self.original {
            let detail = "changed by another program";
            return Err(Error::new(Code::FileChanged, &self.path, detail));
        }
        let permissions = fs::metadata(&self.path).map_err(failed)?.permissions();
        if permissions.readonly() {
            return Err(failed(io::Error::other("read-only file")));
        }
        overwrite(&self.path, &bytes).map_err(failed)?;
        self.original = bytes;
        Ok(())
    }

    pub fn back_up(&self) -> Result<PathBuf, Error> {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
        let target = self.path.with_file_name(format!("{name}.{stamp}.bak"));
        fs::File::create_new(&target)
            .and_then(|mut file| {
                file.write_all(&self.original)?;
                file.sync_all()
            })
            .map_err(|error| Error::new(Code::FileWrite, &target, error))?;
        Ok(target)
    }
}

#[derive(Debug)]
pub(crate) struct TreeFile {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Tree {
    pub directories: Vec<PathBuf>,
    pub files: Vec<TreeFile>,
    pub links: Vec<PathBuf>,
    pub errors: Vec<Error>,
    pub size: u64,
}

impl Tree {
    pub fn read(root: &Path, skipped: &[&str], control: &Control) -> Result<Self, Error> {
        let mut tree = Self::default();
        let mut pending = vec![PathBuf::new()];
        while let Some(directory) = pending.pop() {
            control.check()?;
            let path = root.join(&directory);
            control.report(tree.files.len() as u64, 0, &path);
            let failed = |error| Error::new(Code::FileRead, &path, error);
            let entries = match fs::read_dir(&path) {
                Ok(entries) => entries,
                Err(error) => {
                    tree.errors.push(failed(error));
                    continue;
                }
            };
            for entry in entries {
                let item = entry.and_then(|entry| Ok((entry.file_name(), entry.metadata()?)));
                let (name, metadata) = match item {
                    Ok(item) => item,
                    Err(error) => {
                        tree.errors.push(failed(error));
                        continue;
                    }
                };
                let top = directory.as_os_str().is_empty();
                if top && skipped.contains(&&*name.to_string_lossy().to_lowercase()) {
                    continue;
                }
                let relative = directory.join(name);
                if metadata.is_dir() {
                    tree.directories.push(relative.clone());
                    pending.push(relative);
                } else if metadata.is_file() {
                    tree.size += metadata.len();
                    tree.files.push(TreeFile {
                        path: relative,
                        size: metadata.len(),
                    });
                } else {
                    tree.links.push(relative);
                }
            }
        }
        Ok(tree)
    }

    pub fn complete(mut self) -> Result<Self, Error> {
        match self.errors.pop() {
            Some(error) => Err(error),
            None => Ok(self),
        }
    }
}

pub(crate) fn overwrite(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temporary = target.with_file_name(format!("{name}.{}.tmp", process::id()));
    write_synced(&temporary, bytes)
        .and_then(|()| replace(&temporary, target))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub(crate) fn replace(from: &Path, to: &Path) -> io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    for _ in 0..10 {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(windows)
                    && (error.kind() == io::ErrorKind::PermissionDenied
                        || error.raw_os_error() == Some(SHARING_VIOLATION)) =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
    fs::rename(from, to)
}
