use crate::{
    Code, Error,
    files::{GENERATED, ProjectDir, Tree, replace},
    jobs::Control,
    projects::Copied,
};
use chrono::{DateTime, Datelike, Local, Timelike};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::Path,
    process,
    time::SystemTime,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const LEVEL: i64 = 3;
const CHUNK: usize = 1 << 20;

pub fn backup_name(project: &Path) -> Result<String, Error> {
    let dir = ProjectDir::open(project)?.dir;
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let stamp = Local::now().format("%Y-%m-%d_%H-%M-%S");
    Ok(format!("{name}_Backup_{stamp}.zip"))
}

pub fn create_backup(project: &Path, target: &Path, control: &Control) -> Result<Copied, Error> {
    let project = ProjectDir::open(project)?;
    let failed = |error: io::Error| Error::new(Code::FileWrite, target, error);
    let named = target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
    let Some(name) = target.file_name().filter(|_| named) else {
        return Err(Error::new(Code::InvalidName, target, "not a .zip path"));
    };
    if fs::symlink_metadata(target).is_ok() {
        return Err(Error::new(Code::AlreadyExists, target, "already exists"));
    }
    let tree = Tree::read(&project.dir, GENERATED, control)?.complete()?;
    let name = format!("{}.{}.partial", name.to_string_lossy(), process::id());
    let partial = target.with_file_name(name);
    let file = File::create_new(&partial).map_err(failed)?;
    let size = write(&project.dir, &tree, file, control)
        .and_then(|size| replace(&partial, target).map(|()| size).map_err(failed))
        .inspect_err(|_| {
            let _ = fs::remove_file(&partial);
        })?;
    Ok(Copied {
        path: target.to_path_buf(),
        files: tree.files.len(),
        size,
        skipped: tree.links,
    })
}

fn write(root: &Path, tree: &Tree, file: File, control: &Control) -> Result<u64, Error> {
    let failed = |path: &Path, error: io::Error| Error::new(Code::BackupFailed, path, error);
    let mut zip = ZipWriter::new(BufWriter::with_capacity(CHUNK, file));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(LEVEL));
    for directory in &tree.directories {
        zip.add_directory(entry_name(directory), options)
            .map_err(|error| failed(directory, error.into()))?;
    }
    let mut buffer = vec![0; CHUNK];
    let mut done = 0;
    for item in &tree.files {
        let path = root.join(&item.path);
        let mut add = || -> Result<(), Error> {
            let failed = |error| failed(&path, error);
            let mut source = File::open(&path).map_err(failed)?;
            let modified = source
                .metadata()
                .and_then(|metadata| metadata.modified())
                .map_err(failed)?;
            let options = options
                .last_modified_time(zip_time(modified))
                .large_file(item.size >= u64::from(u32::MAX) / 2);
            zip.start_file(entry_name(&item.path), options)
                .map_err(|error| failed(error.into()))?;
            loop {
                control.check()?;
                control.report(done, tree.size, &path);
                let count = source.read(&mut buffer).map_err(failed)?;
                if count == 0 {
                    return Ok(());
                }
                zip.write_all(&buffer[..count]).map_err(failed)?;
                done += count as u64;
            }
        };
        add()?;
    }
    control.check()?;
    let finish = || -> io::Result<u64> {
        let file = zip.finish()?.into_inner()?;
        file.sync_all()?;
        Ok(file.metadata()?.len())
    };
    finish().map_err(|error| failed(root, error))
}

fn entry_name(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
    parts.join("/")
}

fn zip_time(time: SystemTime) -> zip::DateTime {
    let time: DateTime<Local> = time.into();
    zip::DateTime::from_date_and_time(
        u16::try_from(time.year()).unwrap_or_default(),
        time.month() as u8,
        time.day() as u8,
        time.hour() as u8,
        time.minute() as u8,
        time.second() as u8,
    )
    .unwrap_or_default()
}
