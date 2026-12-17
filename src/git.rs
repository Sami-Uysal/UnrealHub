use crate::{Code, Error, files::ProjectDir, jobs::Control};
use serde::Serialize;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const IGNORE: &str = "\
/Binaries/
/DerivedDataCache/
/Intermediate/
/Saved/
/Plugins/**/Intermediate/
.vs/
*.sln
*.slnx
*.VC.db
*.opensdf
*.sdf
*.suo
";
const LARGE_FILES: &str = "\
*.uasset filter=lfs diff=lfs merge=lfs -text
*.umap filter=lfs diff=lfs merge=lfs -text
*.fbx filter=lfs diff=lfs merge=lfs -text
*.png filter=lfs diff=lfs merge=lfs -text
*.jpg filter=lfs diff=lfs merge=lfs -text
*.tga filter=lfs diff=lfs merge=lfs -text
*.psd filter=lfs diff=lfs merge=lfs -text
*.exr filter=lfs diff=lfs merge=lfs -text
*.hdr filter=lfs diff=lfs merge=lfs -text
*.wav filter=lfs diff=lfs merge=lfs -text
*.mp4 filter=lfs diff=lfs merge=lfs -text
";
const SHOWN_FILES: usize = 200;
const UNFINISHED: [&str; 5] = [
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "rebase-merge",
    "rebase-apply",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub changes: usize,
    pub files: Vec<Change>,
    pub conflicts: usize,
    pub unfinished: bool,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Modified,
    Renamed,
    Deleted,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    pub refs: Vec<String>,
    pub message: String,
    pub body: String,
}

pub fn is_repository(project: &Path) -> Result<bool, Error> {
    inside(&ProjectDir::open(project)?.dir)
}

fn inside(dir: &Path) -> Result<bool, Error> {
    match run(dir, &["rev-parse", "--is-inside-work-tree"]) {
        Ok(output) => Ok(output.trim() == "true"),
        Err(error) if error.code == Code::GitNotRepository => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn status(project: &Path) -> Result<Status, Error> {
    let dir = ProjectDir::open(project)?.dir;
    let output = run(&dir, &["status", "--porcelain=v2", "--branch", "-z"])?;
    let mut status = Status::default();
    let mut items = output.split('\0');
    while let Some(item) = items.next() {
        let Some((kind, rest)) = item.split_once(' ') else {
            continue;
        };
        match (kind, rest.split_once(' ')) {
            ("#", Some(("branch.oid", id))) if id != "(initial)" => {
                status.commit = Some(id.into());
            }
            ("#", Some(("branch.head", name))) if name != "(detached)" => {
                status.branch = Some(name.into());
            }
            ("#", Some(("branch.upstream", name))) => status.upstream = Some(name.into()),
            ("#", Some(("branch.ab", counts))) => {
                let mut counts = counts
                    .split(' ')
                    .map(|count| count[1..].parse().unwrap_or(0));
                status.ahead = counts.next().unwrap_or(0);
                status.behind = counts.next().unwrap_or(0);
            }
            ("#", _) => {}
            (kind, _) => {
                status.changes += 1;
                if kind == "u" {
                    status.conflicts += 1;
                }
                if kind == "2" {
                    items.next();
                }
                if kind == "u" {
                    let place = (status.conflicts - 1).min(status.files.len());
                    status.files.splice(place..place, change(item));
                    status.files.truncate(SHOWN_FILES);
                } else if status.files.len() < SHOWN_FILES {
                    status.files.extend(change(item));
                }
            }
        }
    }
    let format = "--format=%(symref)%(refname)";
    let refs = run(
        &dir,
        &["for-each-ref", format, "refs/heads", "refs/remotes"],
    )?;
    for name in refs.lines() {
        if let Some(name) = name.strip_prefix("refs/heads/") {
            status.branches.push(name.into());
        } else if let Some(name) = name.strip_prefix("refs/remotes/")
            && !name.contains("refs/remotes/")
        {
            status.remotes.push(name.into());
        }
    }
    status.unfinished = unfinished(&dir)?.is_some();
    Ok(status)
}

fn change(item: &str) -> Option<Change> {
    let (fields, kind) = match item.as_bytes().first()? {
        b'1' => (9, None),
        b'2' => (10, Some(ChangeKind::Renamed)),
        b'u' => (11, Some(ChangeKind::Conflict)),
        _ => (2, Some(ChangeKind::Added)),
    };
    let kind = kind.unwrap_or_else(|| match item.get(2..4) {
        Some(state) if state.contains('D') => ChangeKind::Deleted,
        Some(state) if state.contains('A') => ChangeKind::Added,
        _ => ChangeKind::Modified,
    });
    let path = item.splitn(fields, ' ').nth(fields - 1)?.to_string();
    Some(Change { kind, path })
}

fn unfinished(dir: &Path) -> Result<Option<&'static str>, Error> {
    let state = PathBuf::from(run(dir, &["rev-parse", "--absolute-git-dir"])?.trim_end());
    Ok(UNFINISHED
        .into_iter()
        .find(|name| state.join(name).exists()))
}

pub fn history(
    project: &Path,
    branch: Option<&str>,
    skip: usize,
    limit: usize,
) -> Result<Vec<Commit>, Error> {
    let dir = ProjectDir::open(project)?.dir;
    let branch = branch.map(|name| format!("refs/{name}"));
    let output = run(
        &dir,
        &[
            "log",
            branch.as_deref().unwrap_or("--all"),
            "--date-order",
            "--no-color",
            "--no-show-signature",
            "-z",
            "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%aI%x1f%D%x1f%s%x1f%b",
            &format!("--skip={skip}"),
            &format!("--max-count={limit}"),
            "--",
        ],
    )?;
    Ok(output.split('\0').filter_map(commit).collect())
}

fn commit(text: &str) -> Option<Commit> {
    let mut fields = text.splitn(8, '\u{1f}');
    let mut next = || fields.next().map(str::to_string);
    let list = |text: String, separator: &str| -> Vec<String> {
        text.split(separator)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect()
    };
    Some(Commit {
        hash: next().filter(|hash| !hash.is_empty())?,
        parents: list(next()?, " "),
        author: next()?,
        email: next()?,
        date: next()?,
        refs: list(next()?, ", "),
        message: next()?,
        body: next()?.trim_end().to_string(),
    })
}

pub fn init(project: &Path, large_files: bool) -> Result<(), Error> {
    let project = ProjectDir::open(project)?;
    if inside(&project.dir)? {
        let detail = "already in a git repository";
        return Err(Error::new(Code::AlreadyExists, project.dir, detail));
    }
    let ignore = project.inside(".gitignore")?;
    let attributes = project.inside(".gitattributes")?;
    if large_files && let Err(error) = run(&project.dir, &["lfs", "version"]) {
        return Err(Error {
            code: Code::GitLfsMissing,
            ..error
        });
    }
    run(&project.dir, &["init"])?;
    create(&ignore, IGNORE)?;
    if large_files {
        run(&project.dir, &["lfs", "install", "--local"])?;
        create(&attributes, LARGE_FILES)?;
    }
    Ok(())
}

fn create(path: &Path, text: &str) -> Result<(), Error> {
    match fs::File::create_new(path).and_then(|mut file| file.write_all(text.as_bytes())) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
            Err(Error::new(Code::FileWrite, path, error))
        }
        _ => Ok(()),
    }
}

pub fn commit_all(project: &Path, control: &Control) -> Result<String, Error> {
    let dir = ProjectDir::open(project)?.dir;
    if let Some(name) = unfinished(&dir)? {
        return Err(Error::new(Code::GitBusy, dir, name));
    }
    let changes = run(
        &dir,
        &[
            "status",
            "--porcelain",
            "--ignore-submodules=dirty",
            "--",
            ".",
        ],
    )?;
    if changes.is_empty() {
        return Err(Error::new(Code::GitNoChanges, dir, "nothing to commit"));
    }
    control.check()?;
    run(&dir, &["add", "--all", "--", "."])?;
    control.check()?;
    let date = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    let message = format!("Auto-Backup: {date}");
    run(&dir, &["commit", "--quiet", "-m", &message, "--", "."])?;
    Ok(run(&dir, &["rev-parse", "HEAD"])?.trim().to_string())
}

fn run(dir: &Path, arguments: &[&str]) -> Result<String, Error> {
    let mut command = Command::new("git");
    command
        .args(arguments)
        .current_dir(dir)
        .stdin(Stdio::null())
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().map_err(|error| {
        let code = if error.kind() == io::ErrorKind::NotFound {
            Code::GitMissing
        } else {
            Code::GitFailed
        };
        Error::new(code, dir, error)
    })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    let code = if detail.contains("not a git repository") {
        Code::GitNotRepository
    } else {
        Code::GitFailed
    };
    Err(Error::new(code, dir, detail.trim()))
}
