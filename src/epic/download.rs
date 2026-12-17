use super::{
    Asset, Epic, Kind, Shop,
    http::{Http, POLL, Request, detached},
    manifest::{CHUNK_LIMIT, Guid, Hash, Manifest, decode_chunk, hex, parse_hex, sha1},
    plain_id,
};
use crate::{
    Code, Error,
    detect::{Locations, fab_downloads},
    files::{inside, overwrite},
    jobs::Control,
    paths,
    store::VAULT,
};
use serde::Serialize;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, OpenOptions, TryLockError},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, sync_channel},
    },
    thread,
};

const WORKERS: usize = 16;
const ATTEMPTS: usize = 5;
const MANIFEST_LIMIT: u64 = 64 << 20;
const BUFFER: usize = 1 << 20;
const MARKER: &str = "asset.downloading";
const MANIFEST: &str = "manifest";
pub(super) const DATA: &str = "data";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VaultItem {
    pub id: String,
    pub path: PathBuf,
    pub title: Option<String>,
    pub kind: Option<Kind>,
    pub complete: bool,
    pub size: Option<u64>,
}

pub fn vault_item(vault: &Path, id: &str) -> Result<VaultItem, Error> {
    let path = inside(vault, Path::new(plain_id(id)?))?;
    read_item(&path).ok_or_else(|| Error::new(Code::AssetMissing, path, "no data folder"))
}

pub fn discard_download(vault: &Path, id: &str) -> Result<(), Error> {
    let path = inside(vault, Path::new(plain_id(id)?))?;
    let marker = path.join(MARKER);
    if !marker.is_file() {
        let detail = "not an unfinished download";
        return Err(Error::new(Code::UnsafePath, path, detail));
    }
    drop(open_locked(&marker)?);
    fs::remove_dir_all(&path).map_err(|error| Error::new(Code::FileWrite, path, error))
}

pub(super) fn saved_manifest(item: &Path) -> Option<Manifest> {
    let file = item.join(MANIFEST);
    let size = fs::metadata(&file).ok()?.len();
    if size > MANIFEST_LIMIT {
        return None;
    }
    Manifest::parse(&fs::read(file).ok()?).ok()
}

fn read_item(path: &Path) -> Option<VaultItem> {
    let data = path.join(DATA);
    if !data.is_dir() {
        return None;
    }
    Some(VaultItem {
        id: path.file_name()?.to_string_lossy().into_owned(),
        title: None,
        kind: layout(&data),
        complete: !path.join(MARKER).exists(),
        size: saved_manifest(path).map(|manifest| manifest.size),
        path: path.to_path_buf(),
    })
}

fn layout(data: &Path) -> Option<Kind> {
    let project = fs::read_dir(data).ok()?.flatten().any(|entry| {
        Path::new(&entry.file_name())
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("uproject"))
    });
    if project {
        Some(Kind::CompleteProject)
    } else if data.join("Engine").join("Plugins").is_dir() {
        Some(Kind::CodePlugin)
    } else {
        data.join("Content").is_dir().then_some(Kind::AssetPack)
    }
}

pub(super) fn open_locked(path: &Path) -> Result<fs::File, Error> {
    let failed = |error: io::Error| Error::new(Code::FileWrite, path, error);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::new(Code::EpicBusy, path, "in use")),
        Err(TryLockError::Error(error)) => Err(failed(error)),
    }
}

pub(super) fn require_space(folder: &Path, needed: u64) -> Result<(), Error> {
    check_space(folder, needed, free_space(folder))
}

fn check_space(folder: &Path, needed: u64, free: Option<u64>) -> Result<(), Error> {
    match free {
        Some(free) if free < needed => {
            let detail = format!("{needed} bytes needed, {free} free");
            Err(Error::new(Code::DiskFull, folder, detail))
        }
        _ => Ok(()),
    }
}

#[cfg(windows)]
fn free_space(folder: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder = windows_core::HSTRING::from(folder.as_os_str());
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&folder, Some(&mut free), None, None) }
        .ok()
        .map(|()| free)
}

#[cfg(not(windows))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

struct Mirror {
    url: String,
    signed: AtomicBool,
}

impl Mirror {
    fn chunk(&self, http: &Http, path: &str) -> Result<Vec<u8>, Error> {
        let (plain, query) = self.url.split_once('?').unwrap_or((&self.url, ""));
        let base = plain.rsplit_once('/').map_or(plain, |(base, _)| base);
        let url = format!("{base}/{path}");
        let signed = format!("{url}?{query}");
        if self.signed.load(Ordering::Relaxed) {
            return http
                .download("chunk", &signed, CHUNK_LIMIT)
                .map_err(|(_, error)| error);
        }
        match http.download("chunk", &url, CHUNK_LIMIT) {
            Err((401 | 403, _)) if !query.is_empty() => {
                let raw = http
                    .download("signed-chunk", &signed, CHUNK_LIMIT)
                    .map_err(|(_, error)| error)?;
                self.signed.store(true, Ordering::Relaxed);
                Ok(raw)
            }
            result => result.map_err(|(_, error)| error),
        }
    }
}

struct Fetch {
    http: Http,
    mirrors: Vec<Mirror>,
    manifest: Manifest,
    queue: Mutex<VecDeque<usize>>,
    control: Control,
}

impl Fetch {
    fn next(&self) -> Option<usize> {
        self.queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
    }

    fn chunk(&self, index: usize) -> Result<Vec<u8>, Error> {
        let chunk = &self.manifest.chunks[index];
        let path = self.manifest.chunk_path(chunk);
        let mut attempt = 0;
        loop {
            self.control.check()?;
            let mirror = &self.mirrors[attempt % self.mirrors.len()];
            let result = mirror.chunk(&self.http, &path).and_then(|raw| {
                decode_chunk(&raw, chunk)
                    .map_err(|detail| Error::new(Code::DownloadCorrupt, &path, detail))
            });
            attempt += 1;
            if result.is_ok() || attempt == ATTEMPTS {
                return result;
            }
            self.http.back_off(attempt as u32, &self.control)?;
        }
    }

    fn run(
        self: &Arc<Self>,
        queue: VecDeque<usize>,
        mut write: impl FnMut(usize, &[u8]) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let count = queue.len();
        *self.queue.lock().unwrap_or_else(PoisonError::into_inner) = queue;
        let (sender, receiver) = sync_channel(2);
        for _ in 0..WORKERS.min(count) {
            let (fetch, sender) = (self.clone(), sender.clone());
            thread::spawn(move || {
                while let Some(index) = fetch.next() {
                    let result = fetch.chunk(index).map(|data| (index, data));
                    if sender.send(result).is_err() {
                        return;
                    }
                }
            });
        }
        drop(sender);
        for _ in 0..count {
            let (index, data) = loop {
                self.control.check()?;
                match receiver.recv_timeout(POLL) {
                    Ok(result) => break result?,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        return Err(Error::new(Code::JobFailed, "", "download thread stopped"));
                    }
                }
            };
            write(index, &data)?;
        }
        Ok(())
    }
}

struct Journal {
    file: fs::File,
    path: PathBuf,
    done: HashSet<Guid>,
    resumed: bool,
}

impl Journal {
    fn open(path: PathBuf, manifest: &Hash) -> Result<Self, Error> {
        let mut file = open_locked(&path)?;
        let failed = |error: io::Error| Error::new(Code::FileWrite, &path, error);
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(failed)?;
        let header = format!("unrealhub {}\n", hex(manifest));
        let resumed = bytes.starts_with(header.as_bytes());
        let mut done = HashSet::new();
        if resumed {
            let end = bytes.iter().rposition(|byte| *byte == b'\n').unwrap_or(0) + 1;
            let text = String::from_utf8_lossy(&bytes[..end]);
            done.extend(text.lines().skip(1).filter_map(Guid::parse));
            file.set_len(end as u64).map_err(failed)?;
            file.seek(SeekFrom::End(0)).map_err(failed)?;
        } else {
            file.set_len(0)
                .and_then(|()| file.rewind())
                .and_then(|()| file.write_all(header.as_bytes()))
                .and_then(|()| file.sync_all())
                .map_err(failed)?;
        }
        Ok(Self {
            file,
            done,
            resumed,
            path,
        })
    }

    fn record(&mut self, guid: Guid) -> Result<(), Error> {
        self.done.insert(guid);
        self.file
            .write_all(format!("{guid}\n").as_bytes())
            .map_err(|error| Error::new(Code::FileWrite, &self.path, error))
    }

    fn forget(&mut self) -> Result<(), Error> {
        self.done.clear();
        self.file
            .set_len(0)
            .and_then(|()| self.file.rewind())
            .map_err(|error| Error::new(Code::FileWrite, &self.path, error))
    }
}

struct Use {
    file: usize,
    at: u64,
    offset: usize,
    size: usize,
}

impl Epic {
    pub fn vault_dir(&self, locations: &Locations) -> Result<PathBuf, Error> {
        let configured = self.store.read(&VAULT)?.vault_dir;
        Ok(match configured.filter(|dir| !dir.is_empty()) {
            Some(dir) => paths::absolute(dir),
            None => epic_vault(locations).unwrap_or_else(|| self.store.dir().join("VaultCache")),
        })
    }

    pub fn set_vault_dir(&self, dir: &Path) -> Result<(), Error> {
        let dir = paths::absolute(dir);
        fs::create_dir_all(&dir).map_err(|error| Error::new(Code::FileWrite, &dir, error))?;
        let text = dir.to_string_lossy().into_owned();
        self.store
            .update(&VAULT, |config| config.vault_dir = Some(text))?;
        Ok(())
    }

    pub fn vault_items(&self, locations: &Locations) -> (Vec<VaultItem>, Vec<Error>) {
        let mut errors = Vec::new();
        let mut items: Vec<VaultItem> = Vec::new();
        let mut seen = HashSet::new();
        let configured = self
            .vault_dir(locations)
            .map_err(|error| errors.push(error))
            .ok();
        for vault in configured.into_iter().chain(epic_vault(locations)) {
            let entries = match fs::read_dir(&vault) {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    errors.push(Error::new(Code::FileRead, vault, error));
                    continue;
                }
            };
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir())
                    && seen.insert(paths::key(entry.path()))
                {
                    items.extend(read_item(&entry.path()));
                }
            }
        }
        let downloads = fab_downloads(locations).unwrap_or_else(|error| {
            errors.push(error);
            Vec::new()
        });
        for download in downloads {
            let key = paths::key(&download.path);
            let known = items.iter_mut().find(|item| paths::key(&item.path) == key);
            if let Some(item) = known {
                item.title = Some(download.title);
            } else if seen.insert(key) {
                let mut item = read_item(&download.path).unwrap_or(VaultItem {
                    id: download.id,
                    kind: layout(&download.path),
                    complete: true,
                    size: Some(download.size),
                    path: download.path,
                    title: None,
                });
                item.title = Some(download.title);
                items.push(item);
            }
        }
        (items, errors)
    }

    pub fn download(
        &self,
        vault: &Path,
        asset: &Asset,
        artifact_id: &str,
        control: &Control,
    ) -> Result<VaultItem, Error> {
        let id = plain_id(artifact_id)?;
        if !asset.versions.iter().any(|item| item.artifact_id == id) {
            return Err(Error::new(Code::AssetMissing, id, "not a version of this"));
        }
        if asset.kind == Some(Kind::Engine) {
            let detail = "engines are installed by the Epic Games Launcher";
            return Err(Error::new(Code::PackageUnsupported, id, detail));
        }
        let (hash, urls) = match asset.shop {
            Shop::Fab => self.fab_manifest(asset, id, control)?,
            Shop::Marketplace => self.marketplace_manifest(asset, id, control)?,
        };
        let (raw, manifest, mirrors) = self.fetch_manifest(hash, urls, control)?;
        fs::create_dir_all(vault).map_err(|error| Error::new(Code::FileWrite, vault, error))?;
        let folder = inside(vault, Path::new(id))?;
        let fetch = Arc::new(Fetch {
            http: self.http.clone(),
            mirrors,
            manifest,
            queue: Mutex::default(),
            control: control.clone(),
        });
        let marker = fetch_files(&fetch, &folder, &sha1(&raw))?;
        overwrite(&folder.join(MANIFEST), &raw)
            .and_then(|()| fs::remove_file(marker))
            .map_err(|error| Error::new(Code::FileWrite, &folder, error))?;
        vault_item(vault, id)
    }

    fn fab_manifest(
        &self,
        asset: &Asset,
        id: &str,
        control: &Control,
    ) -> Result<(Hash, Vec<String>), Error> {
        let url = format!("{}/e/artifacts/{id}/manifest", self.endpoints.fab);
        let fields = [
            ("item_id", &*asset.id),
            ("namespace", &*asset.namespace),
            ("platform", "Windows"),
        ];
        let reply = self.authorized(Request::post("fab-manifest", url, &fields), control)?;
        let value = reply.json()?;
        let found = value["downloadInfo"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|info| {
                let points = info["distributionPoints"].as_array()?;
                let urls = points.iter().filter_map(|point| {
                    let url = point["manifestUrl"].as_str()?;
                    Some(url.to_string())
                });
                Some((
                    info["manifestHash"].as_str().and_then(parse_hex)?,
                    urls.collect(),
                ))
            });
        found.ok_or_else(|| reply.unexpected("no manifest address"))
    }

    fn marketplace_manifest(
        &self,
        asset: &Asset,
        id: &str,
        control: &Control,
    ) -> Result<(Hash, Vec<String>), Error> {
        let url = format!(
            "{}/launcher/api/public/assets/v2/platform/Windows/namespace/{}/catalogItem/{}/app/{id}/label/Live",
            self.endpoints.launcher,
            plain_id(&asset.namespace)?,
            plain_id(&asset.id)?,
        );
        let reply = self.authorized(Request::get("launcher-manifest", url), control)?;
        let value = reply.json()?;
        let element = &value["elements"][0];
        let with_query = |item: &Value| {
            let mut url = item["uri"].as_str()?.to_string();
            for field in item["queryParams"].as_array().into_iter().flatten() {
                let (name, value) = (field["name"].as_str()?, field["value"].as_str()?);
                url.push(if url.contains('?') { '&' } else { '?' });
                url.push_str(&format!("{name}={value}"));
            }
            Some(url)
        };
        let urls = element["manifests"].as_array().into_iter().flatten();
        match element["hash"].as_str().and_then(parse_hex) {
            Some(hash) => Ok((hash, urls.filter_map(with_query).collect())),
            None => Err(reply.unexpected("no manifest address")),
        }
    }

    fn fetch_manifest(
        &self,
        hash: Hash,
        urls: Vec<String>,
        control: &Control,
    ) -> Result<(Vec<u8>, Manifest, Vec<Mirror>), Error> {
        let mut last = Error::new(Code::EpicRefused, "", "no manifest address");
        let mut allowed = Vec::new();
        for url in urls {
            match self.http.allowed(&url) {
                Ok(_) => allowed.push(url),
                Err(error) => last = error,
            }
        }
        for attempt in 0..allowed.len() * 2 {
            let index = attempt % allowed.len();
            if attempt > 0 && index == 0 {
                self.http.back_off(1, control)?;
            }
            control.report(0, 0, Path::new(MANIFEST));
            let (http, url) = (self.http.clone(), allowed[index].clone());
            let raw = detached(control, move || {
                http.download("manifest", &url, MANIFEST_LIMIT)
                    .map_err(|(_, error)| error)
            });
            match raw {
                Ok(raw) if sha1(&raw) == hash => {
                    let manifest = Manifest::parse(&raw)?;
                    allowed.rotate_left(index);
                    let mirrors = allowed.into_iter().map(|url| Mirror {
                        url,
                        signed: AtomicBool::new(false),
                    });
                    return Ok((raw, manifest, mirrors.collect()));
                }
                Ok(_) => {
                    let detail = "the manifest hash does not match";
                    last = Error::new(Code::DownloadCorrupt, MANIFEST, detail);
                }
                Err(error) if error.code == Code::Cancelled => return Err(error),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}

fn epic_vault(locations: &Locations) -> Option<PathBuf> {
    let data = locations.program_data.as_ref()?;
    Some(
        data.join("Epic")
            .join("EpicGamesLauncher")
            .join("VaultCache"),
    )
}

fn fetch_files(fetch: &Arc<Fetch>, folder: &Path, hash: &Hash) -> Result<PathBuf, Error> {
    let (manifest, control) = (&fetch.manifest, &fetch.control);
    let failed = |path: &Path, error: io::Error| Error::new(Code::FileWrite, path, error);
    fs::create_dir_all(folder).map_err(|error| failed(folder, error))?;
    let data = inside(folder, Path::new(DATA))?;
    let marker = inside(folder, Path::new(MARKER))?;
    let files: Vec<_> = manifest
        .files
        .iter()
        .map(|file| inside(&data, &file.path))
        .collect::<Result<_, _>>()?;
    let mut journal = Journal::open(marker.clone(), hash)?;

    let mut pending = Vec::new();
    for (index, file) in manifest.files.iter().enumerate() {
        if !journal.resumed {
            control.report(0, manifest.size, &files[index]);
            if !matches(&files[index], file.size, &file.sha, control)? {
                pending.push(index);
            }
            continue;
        }
        pending.push(index);
        if !fs::metadata(&files[index]).is_ok_and(|item| item.len() == file.size) {
            for part in &file.parts {
                journal.done.remove(&manifest.chunks[part.chunk].guid);
            }
        }
    }
    let missing: u64 = pending
        .iter()
        .flat_map(|index| &manifest.files[*index].parts)
        .filter(|part| !journal.done.contains(&manifest.chunks[part.chunk].guid))
        .map(|part| u64::from(part.size))
        .sum();
    require_space(folder, missing.saturating_mul(2))?;
    fs::create_dir_all(&data).map_err(|error| failed(&data, error))?;
    for index in &pending {
        control.check()?;
        let path = &files[*index];
        let size = manifest.files[*index].size;
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| {
                let mut options = OpenOptions::new();
                let file = options
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(path)?;
                file.set_len(size)
            })
            .map_err(|error| failed(path, error))?;
    }

    for _ in 0..2 {
        let mut uses: Vec<Vec<Use>> = manifest.chunks.iter().map(|_| Vec::new()).collect();
        let mut queue = VecDeque::new();
        let mut written = manifest.size;
        for &file in &pending {
            let mut at = 0;
            for part in &manifest.files[file].parts {
                let size = u64::from(part.size);
                if !journal.done.contains(&manifest.chunks[part.chunk].guid) {
                    if uses[part.chunk].is_empty() {
                        queue.push_back(part.chunk);
                    }
                    uses[part.chunk].push(Use {
                        file,
                        at,
                        offset: part.offset as usize,
                        size: part.size as usize,
                    });
                    written -= size;
                }
                at += size;
            }
        }
        control.report(written, manifest.size, folder);
        let mut open: Option<(usize, fs::File)> = None;
        fetch.run(queue, |chunk, data| {
            for item in &uses[chunk] {
                let path = &files[item.file];
                let bytes = data
                    .get(item.offset..item.offset + item.size)
                    .ok_or_else(|| {
                        Error::new(Code::DownloadCorrupt, path, "the chunk is too short")
                    })?;
                if open.as_ref().is_none_or(|(index, _)| *index != item.file) {
                    let file = OpenOptions::new().write(true).open(path);
                    open = Some((item.file, file.map_err(|error| failed(path, error))?));
                }
                if let Some((_, file)) = &mut open {
                    file.seek(SeekFrom::Start(item.at))
                        .and_then(|_| file.write_all(bytes))
                        .map_err(|error| failed(path, error))?;
                }
                written += item.size as u64;
                control.report(written, manifest.size, path);
            }
            journal.record(manifest.chunks[chunk].guid)
        })?;
        drop(open);
        let mut damaged = Vec::new();
        for index in pending {
            let file = &manifest.files[index];
            control.report(manifest.size, manifest.size, &files[index]);
            if !matches(&files[index], file.size, &file.sha, control)? {
                damaged.push(index);
            }
        }
        if damaged.is_empty() {
            return Ok(marker);
        }
        pending = damaged;
        journal.forget()?;
    }
    let path = &files[pending[0]];
    let detail = "the file hash does not match";
    Err(Error::new(Code::DownloadCorrupt, path, detail))
}

fn matches(path: &Path, size: u64, hash: &Hash, control: &Control) -> Result<bool, Error> {
    let failed = |error: io::Error| Error::new(Code::FileRead, path, error);
    control.check()?;
    let mut file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(failed(error)),
    };
    if file.metadata().map_err(failed)?.len() != size {
        return Ok(false);
    }
    let mut digest = Sha1::new();
    let mut buffer = vec![0; BUFFER.min(size as usize + 1)];
    loop {
        control.check()?;
        let count = file.read(&mut buffer).map_err(failed)?;
        if count == 0 {
            return Ok(digest.finalize().as_slice() == hash);
        }
        digest.update(&buffer[..count]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_enough_free_space() {
        let folder = Path::new("x");
        assert!(check_space(folder, 5, Some(5)).is_ok());
        assert!(check_space(folder, 5, None).is_ok());
        let error = check_space(folder, 5, Some(4)).unwrap_err();
        assert_eq!(error.code, Code::DiskFull);
        if cfg!(windows) {
            assert!(free_space(&std::env::temp_dir()).is_some_and(|free| free > 0));
        }
    }
}
