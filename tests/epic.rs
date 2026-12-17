use flate2::{Compression, write::ZlibEncoder};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
use tempfile::TempDir;
use unreal_hub::{
    Code, Error,
    detect::{Locations, Reporter, scan_engines},
    epic::{
        Asset, Endpoints, Epic, InstallTarget, Kind, Library, Manifest, OnConflict, Shop,
        VaultItem, discard_download, install, plan_install, vault_item,
    },
    jobs::{Control, Job},
    store::Store,
};

const LOGIN_CODE: &str = "0123456789abcdef0123456789abcdef";
const WINDOW: usize = 4096;

#[derive(Clone, Debug)]
struct Call {
    method: String,
    path: String,
    query: String,
    authorization: String,
    agent: String,
    body: String,
}

struct Answer(u16, Vec<u8>, Vec<(&'static str, String)>);

impl Answer {
    fn json(value: Value) -> Self {
        Self(200, value.to_string().into_bytes(), Vec::new())
    }

    fn status(status: u16) -> Self {
        let body = json!({
            "errorCode": "errors.com.epicgames.test.refused",
            "errorMessage": "contains secret-echo",
        });
        Self(status, body.to_string().into_bytes(), Vec::new())
    }
}

struct Server {
    port: u16,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Server {
    fn start(handler: impl Fn(&Call) -> Answer + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let (handler, seen) = (Arc::new(handler), calls.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (handler, seen) = (handler.clone(), seen.clone());
                thread::spawn(move || serve(stream, &*handler, &seen));
            }
        });
        Self { port, calls }
    }

    fn count(&self, part: &str) -> usize {
        let calls = self.calls.lock().unwrap();
        calls.iter().filter(|call| call.path.contains(part)).count()
    }
}

fn serve(
    stream: TcpStream,
    handler: &dyn Fn(&Call) -> Answer,
    seen: &Mutex<Vec<Call>>,
) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let (method, target) = (words.next()?.to_string(), words.next()?.to_string());
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(':') else {
            break;
        };
        headers.insert(name.to_lowercase(), value.trim().to_string());
    }
    let length = headers
        .get("content-length")
        .map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut header = |name: &str| headers.remove(name).unwrap_or_default();
    let call = Call {
        method,
        path: path.into(),
        query: query.into(),
        authorization: header("authorization"),
        agent: header("user-agent"),
        body: String::from_utf8(body).unwrap(),
    };
    seen.lock().unwrap().push(call.clone());
    let Answer(status, body, extra) = handler(&call);
    let mut stream = stream;
    let mut head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in extra {
        head += &format!("{name}: {value}\r\n");
    }
    stream.write_all((head + "\r\n").as_bytes()).ok()?;
    stream.write_all(&body).ok()
}

fn sha1(bytes: &[u8]) -> [u8; 20] {
    Sha1::digest(bytes).into()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[derive(Clone)]
struct Piece {
    guid: [u32; 4],
    hash: u64,
    group: u8,
    data: Vec<u8>,
}

impl Piece {
    fn name(&self) -> String {
        let [a, b, c, d] = self.guid;
        format!("{a:08X}{b:08X}{c:08X}{d:08X}")
    }

    fn path(&self, folder: &str) -> String {
        format!(
            "{folder}/{:02}/{:016X}_{}.chunk",
            self.group,
            self.hash,
            self.name()
        )
    }

    fn encode(&self) -> Vec<u8> {
        let body = zlib(&self.data);
        let mut bytes = Vec::new();
        for value in [0xB1FE_3AA2, 3, 66, body.len() as u32] {
            bytes.extend(value.to_le_bytes());
        }
        self.guid
            .iter()
            .for_each(|part| bytes.extend(part.to_le_bytes()));
        bytes.extend(self.hash.to_le_bytes());
        bytes.push(1);
        bytes.extend(sha1(&self.data));
        bytes.push(2);
        bytes.extend((self.data.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }
}

#[derive(Clone)]
struct Package {
    files: Vec<(String, Vec<u8>)>,
    pieces: Vec<Piece>,
}

impl Package {
    fn new(files: &[(&str, Vec<u8>)]) -> Self {
        let all: Vec<u8> = files.iter().flat_map(|(_, data)| data.clone()).collect();
        let pieces = all
            .chunks(WINDOW)
            .enumerate()
            .map(|(index, data)| {
                let mut data = data.to_vec();
                data.resize(WINDOW, 0);
                Piece {
                    guid: [index as u32 + 1, 0xABCDEF, 3, 4],
                    hash: 0xA000 + index as u64,
                    group: index as u8 % 100,
                    data,
                }
            })
            .collect();
        let files = files
            .iter()
            .map(|(name, data)| (name.to_string(), data.clone()))
            .collect();
        Self { files, pieces }
    }

    fn parts(&self) -> Vec<Vec<(usize, u32, u32)>> {
        let mut at = 0;
        let mut files = Vec::new();
        for (_, data) in &self.files {
            let end = at + data.len();
            let mut parts = Vec::new();
            while at < end {
                let size = (WINDOW - at % WINDOW).min(end - at);
                parts.push((at / WINDOW, (at % WINDOW) as u32, size as u32));
                at += size;
            }
            files.push(parts);
        }
        files
    }

    fn binary(&self, compressed: bool) -> Vec<u8> {
        fn text(text: &str) -> Vec<u8> {
            if text.is_empty() {
                return vec![0; 4];
            }
            if text.is_ascii() {
                let mut bytes = (text.len() as i32 + 1).to_le_bytes().to_vec();
                bytes.extend(text.bytes());
                bytes.push(0);
                return bytes;
            }
            let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
            let mut bytes = (-(units.len() as i32)).to_le_bytes().to_vec();
            bytes.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
            bytes
        }
        fn section(body: Vec<u8>) -> Vec<u8> {
            let mut bytes = (body.len() as u32 + 4).to_le_bytes().to_vec();
            bytes.extend(body);
            bytes
        }
        fn guid(guid: &[u32; 4]) -> Vec<u8> {
            guid.iter().flat_map(|part| part.to_le_bytes()).collect()
        }

        let mut meta = vec![1];
        meta.extend(21u32.to_le_bytes());
        meta.push(0);
        meta.extend(0u32.to_le_bytes());
        meta.extend(text("TestPack"));
        meta.extend(text("1.0"));
        meta.extend([0; 24]);

        let mut chunks = vec![0];
        chunks.extend((self.pieces.len() as u32).to_le_bytes());
        for piece in &self.pieces {
            chunks.extend(guid(&piece.guid));
        }
        for piece in &self.pieces {
            chunks.extend(piece.hash.to_le_bytes());
        }
        for piece in &self.pieces {
            chunks.extend(sha1(&piece.data));
        }
        chunks.extend(self.pieces.iter().map(|piece| piece.group));
        for piece in &self.pieces {
            chunks.extend((piece.data.len() as u32).to_le_bytes());
        }
        for piece in &self.pieces {
            chunks.extend((piece.encode().len() as u64).to_le_bytes());
        }

        let mut files = vec![0];
        files.extend((self.files.len() as u32).to_le_bytes());
        for (name, _) in &self.files {
            files.extend(text(name));
        }
        files.extend(vec![0; self.files.len() * 4]);
        for (_, data) in &self.files {
            files.extend(sha1(data));
        }
        files.extend(vec![0; self.files.len()]);
        for _ in &self.files {
            files.extend(1u32.to_le_bytes());
            files.extend(text("tag"));
        }
        for parts in self.parts() {
            files.extend((parts.len() as u32).to_le_bytes());
            for (chunk, offset, size) in parts {
                files.extend(28u32.to_le_bytes());
                files.extend(guid(&self.pieces[chunk].guid));
                files.extend(offset.to_le_bytes());
                files.extend(size.to_le_bytes());
            }
        }

        let body = [section(meta), section(chunks), section(files)].concat();
        let stored = if compressed {
            zlib(&body)
        } else {
            body.clone()
        };
        let mut bytes = Vec::new();
        for value in [0x44BE_C00C, 41, body.len() as u32, stored.len() as u32] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend(sha1(&body));
        bytes.push(compressed.into());
        bytes.extend(21u32.to_le_bytes());
        bytes.extend(stored);
        bytes
    }

    fn json(&self) -> Vec<u8> {
        fn blob(bytes: &[u8]) -> String {
            bytes.iter().map(|byte| format!("{byte:03}")).collect()
        }
        let table = |value: &dyn Fn(&Piece) -> String| -> Value {
            let pairs = self.pieces.iter();
            Value::Object(
                pairs
                    .map(|piece| (piece.name(), value(piece).into()))
                    .collect(),
            )
        };
        let files: Vec<_> = self
            .files
            .iter()
            .zip(self.parts())
            .map(|((name, data), parts)| {
                let parts: Vec<_> = parts
                    .iter()
                    .map(|(chunk, offset, size)| {
                        json!({
                            "Guid": self.pieces[*chunk].name(),
                            "Offset": blob(&offset.to_le_bytes()),
                            "Size": blob(&size.to_le_bytes()),
                        })
                    })
                    .collect();
                json!({"Filename": name, "FileHash": blob(&sha1(data)), "FileChunkParts": parts})
            })
            .collect();
        json!({
            "ManifestFileVersion": "013000000000",
            "bIsFileData": false,
            "AppNameString": "TestPack",
            "BuildVersionString": "1.0",
            "FileManifestList": files,
            "ChunkHashList": table(&|piece| blob(&piece.hash.to_le_bytes())),
            "ChunkShaList": table(&|piece| hex(&sha1(&piece.data))),
            "DataGroupList": table(&|piece| blob(&[piece.group])),
        })
        .to_string()
        .into_bytes()
    }
}

fn noise(seed: u32, size: usize) -> Vec<u8> {
    let mut state = seed | 1;
    (0..size)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as u8
        })
        .collect()
}

fn pack() -> Package {
    Package::new(&[
        ("Content/Pack/A.uasset", noise(1, 10_000)),
        ("Content/Pack/Çöl/B.umap", noise(2, 30_000)),
        ("Content/Pack/Empty.txt", Vec::new()),
        ("Content/Pack/small.txt", b"small".to_vec()),
    ])
}

fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn temp() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = unreal_hub::paths::canonical(dir.path());
    (dir, path)
}

fn epic(server: &Server, dir: &Path) -> Epic {
    let store = Arc::new(Store::new(dir));
    Epic::new(store, Endpoints::local(server.port))
}

fn token(number: usize, expires: u32) -> Answer {
    Answer::json(json!({
        "access_token": format!("secret-access-{number}"),
        "refresh_token": format!("secret-refresh-{number}"),
        "account_id": "acc1",
        "displayName": "Ada",
        "expires_in": expires,
        "refresh_expires_in": 100_000,
    }))
}

fn common(call: &Call) -> Option<Answer> {
    match &*call.path {
        "/account/api/oauth/token" => Some(token(1, 7200)),
        _ => None,
    }
}

fn asset(id: &str) -> Asset {
    let library: Library = serde_json::from_value(json!({"assets": [{
        "id": "item1", "namespace": "ns1", "title": "Pack", "shop": "fab", "kind": "asset-pack",
        "versions": [{"artifactId": id, "engines": ["5.6"]}],
    }]}))
    .unwrap();
    library.assets[0].clone()
}

fn info(port: u16, manifest: &[u8], urls: &[&str]) -> Answer {
    let points: Vec<_> = urls
        .iter()
        .map(|url| {
            let url = if url.starts_with("http") {
                url.to_string()
            } else {
                format!("http://127.0.0.1:{port}{url}")
            };
            json!({"manifestUrl": url})
        })
        .collect();
    Answer::json(json!({"downloadInfo": [
        {"manifestHash": hex(&sha1(manifest)), "distributionPoints": points},
    ]}))
}

fn port(call: &Call, ports: &Mutex<u16>) -> u16 {
    assert!(call.agent.starts_with("UnrealHub/"));
    *ports.lock().unwrap()
}

fn package_server(
    package: Package,
    manifest: Vec<u8>,
    urls: &'static [&'static str],
    folder: &'static str,
    special: impl Fn(&Call, &[u8]) -> Option<Answer> + Send + Sync + 'static,
) -> Server {
    let own = Arc::new(Mutex::new(0));
    let ports = own.clone();
    let server = Server::start(move |call| {
        if let Some(answer) = common(call) {
            return answer;
        }
        if call.path.starts_with("/e/artifacts/") {
            assert_eq!(call.method, "POST");
            assert_eq!(call.authorization, "bearer secret-access-1");
            assert_eq!(call.body, "item_id=item1&namespace=ns1&platform=Windows");
            return info(port(call, &ports), &manifest, urls);
        }
        assert_eq!(call.authorization, "", "{}", call.path);
        let piece = package
            .pieces
            .iter()
            .find(|piece| call.path.ends_with(&piece.path(folder)));
        let bytes = match piece {
            Some(piece) => piece.encode(),
            None if call.path.ends_with(".manifest") => manifest.clone(),
            None => return Answer::status(404),
        };
        special(call, &bytes).unwrap_or(Answer(200, bytes, Vec::new()))
    });
    *own.lock().unwrap() = server.port;
    server
}

fn signed_in(server: &Server, root: &Path) -> Epic {
    let epic = epic(server, &root.join("data dir"));
    epic.login(LOGIN_CODE).unwrap();
    epic
}

fn check_files(item: &VaultItem, package: &Package) {
    assert!(item.complete);
    for (name, data) in &package.files {
        assert!(
            fs::read(item.path.join("data").join(name)).unwrap() == *data,
            "{name}"
        );
    }
}

fn hidden(error: &Error) {
    let shown = format!("{error} {error:?} {}", json!(error));
    assert!(!shown.contains("secret"), "{shown}");
}

#[test]
fn signs_in_refreshes_and_signs_out() {
    let refreshes = Arc::new(AtomicUsize::new(0));
    let counter = refreshes.clone();
    let server = Server::start(move |call| match &*call.path {
        "/account/api/oauth/token" => {
            assert!(call.authorization.starts_with("Basic "));
            if call.body.contains("code=ffff") {
                return Answer::status(400);
            }
            if call.body.starts_with("grant_type=authorization_code") {
                assert!(call.body.contains(&format!("code={LOGIN_CODE}")));
                return token(1, 30);
            }
            let number = counter.fetch_add(1, Ordering::SeqCst) + 1;
            let expected = format!("refresh_token=secret-refresh-{number}&");
            assert!(call.body.contains(&expected));
            match number {
                3 => Answer::status(400),
                _ => token(number + 1, 7200),
            }
        }
        "/account/api/oauth/verify" if call.authorization == "bearer secret-access-2" => {
            Answer::status(401)
        }
        "/account/api/oauth/verify" => Answer::json(json!({"account_id": "acc1"})),
        _ => Answer::status(500),
    });
    let (_dir, root) = temp();
    let control = Control::default();
    let client = epic(&server, &root);
    let error = client.verify(&control).unwrap_err();
    assert_eq!(error.code, Code::EpicSignedOut);
    assert_eq!(
        client.login("nonsense").unwrap_err().code,
        Code::EpicLoginFailed
    );
    let error = client.login(&"f".repeat(32)).unwrap_err();
    assert_eq!(error.code, Code::EpicLoginFailed);
    assert!(error.detail.contains("errors.com.epicgames.test.refused"));
    hidden(&error);

    let page = format!(r#"{{"authorizationCode":"{LOGIN_CODE}"}}"#);
    assert_eq!(client.login(&page).unwrap().name, "Ada");
    assert_eq!(client.verify(&control).unwrap().name, "Ada");
    assert_eq!(refreshes.load(Ordering::SeqCst), 2);

    if cfg!(windows) {
        let stored = fs::read(root.join("epic_token.dat")).unwrap();
        assert!(!stored.windows(6).any(|part| part == b"secret"));
        let again = epic(&server, &root);
        assert_eq!(again.verify(&control).unwrap().name, "Ada");
        assert_eq!(refreshes.load(Ordering::SeqCst), 2);
    }
    let shown = format!("{:?} {}", client.status(), json!(client.status()));
    assert!(!shown.contains("secret"));
    assert_eq!(client.logout(), Ok(false));
    assert!(!root.join("epic_token.dat").exists());
    assert_eq!(client.status().account, None);
    let kills = server.calls.lock().unwrap();
    let kill = kills.iter().find(|call| call.method == "DELETE").unwrap();
    assert!(kill.path.ends_with("/sessions/kill/secret-access-3"));
}

#[test]
fn keeps_the_session_when_the_network_fails() {
    let (_dir, root) = temp();
    let failing = Arc::new(AtomicBool::new(true));
    let broken = failing.clone();
    let server = Server::start(move |call| {
        if call.body.contains("authorization_code") {
            token(1, 1)
        } else if broken.load(Ordering::SeqCst) {
            Answer::status(503)
        } else if call.path.ends_with("/token") {
            Answer::status(401)
        } else {
            Answer::json(json!({}))
        }
    });
    let client = epic(&server, &root);
    client.login(LOGIN_CODE).unwrap();
    let error = client.verify(&Control::default()).unwrap_err();
    assert_eq!(error.code, Code::EpicRefused);
    hidden(&error);
    assert!(client.status().account.is_some());
    failing.store(false, Ordering::SeqCst);
    let error = client.verify(&Control::default()).unwrap_err();
    assert_eq!(error.code, Code::EpicSignedOut);
    assert!(client.status().account.is_none());
    assert!(!root.join("epic_token.dat").exists());
}

#[test]
fn reads_pages_merges_shops_and_caches() {
    let catalog_works = Arc::new(AtomicBool::new(false));
    let works = catalog_works.clone();
    let fab = |id: &str, legacy: &str| {
        json!({
            "assetId": id, "assetNamespace": "ns1", "title": format!("Fab {id}"),
            "distributionMethod": "ASSET_PACK", "legacyItemId": legacy,
            "projectVersions": [{"artifactId": format!("art-{id}"), "engineVersions": ["UE_5.6", "UE_5.7"]}],
            "images": [{"url": "https://media.fab.com/x.png", "type": "Thumbnail"}],
            "url": "https://www.fab.com/listings/11111111-2222",
        })
    };
    let (first, second) = (fab("a", "old1"), fab("b", ""));
    let server = Server::start(move |call| {
        if let Some(answer) = common(call) {
            return answer;
        }
        assert_eq!(call.authorization, "bearer secret-access-1");
        match (&*call.path, &*call.query) {
            ("/e/accounts/acc1/ue/library", "count=100") => Answer::json(
                json!({"results": [first, {"broken": 1}, null], "cursors": {"next": "c=2&x"}}),
            ),
            ("/e/accounts/acc1/ue/library", "count=100&cursor=c%3D2%26x") => {
                Answer::json(json!({"results": [second, first], "cursors": {"next": null}}))
            }
            ("/library/api/public/items", "includeMetadata=true") => Answer::json(json!({
                "records": [
                    {"namespace": "ue", "catalogItemId": "old1", "appName": "Old_5.0"},
                    {"namespace": "ue", "catalogItemId": "old2", "appName": "Nice_Tool_4.27"},
                    {"namespace": "ue", "catalogItemId": "old2", "appName": "Nice_Tool_5.1"},
                    {"namespace": "ue", "appName": "..\\evil"},
                    {"namespace": "game", "catalogItemId": "g", "appName": "Game"},
                ],
                "responseMetadata": {"nextCursor": "n"},
            })),
            ("/library/api/public/items", _) => Answer::json(json!({"records": []})),
            ("/catalog/api/shared/namespace/ue/bulk/items", _) => {
                if works.load(Ordering::SeqCst) {
                    Answer::json(json!({"old2": {"title": "Nicer Tool", "developer": "Dev"}}))
                } else {
                    Answer::status(403)
                }
            }
            _ => Answer::status(404),
        }
    });
    let (_dir, root) = temp();
    let client = epic(&server, &root);
    let control = Control::default();
    let error = client.library(false, &control).unwrap_err();
    assert_eq!(error.code, Code::EpicSignedOut);
    client.login(LOGIN_CODE).unwrap();

    let library = client.library(false, &control).unwrap();
    let titles: Vec<_> = library.assets.iter().map(|item| &*item.title).collect();
    assert_eq!(titles, ["Fab a", "Fab b", "Nice Tool"]);
    assert_eq!(library.errors.len(), 1);
    assert_eq!(library.assets[0].versions[0].engines, ["5.6", "5.7"]);
    assert_eq!(library.assets[0].listing.as_deref(), Some("11111111-2222"));
    assert_eq!(library.assets[2].shop, Shop::Marketplace);
    assert_eq!(library.assets[2].versions.len(), 2);

    catalog_works.store(true, Ordering::SeqCst);
    let library = client.library(false, &control).unwrap();
    assert_eq!(library.assets[2].title, "Nicer Tool");
    assert!(library.errors.is_empty());
    let calls = server.count("/ue/library");
    assert_eq!(client.library(false, &control).unwrap(), library);
    assert_eq!(client.cached_library(), Some(library));
    assert_eq!(server.count("/ue/library"), calls);
    client.library(true, &control).unwrap();
    assert_eq!(server.count("/ue/library"), calls + 2);
    assert!(root.join("fab-library.json").is_file());
    assert!(!text(root.join("fab-library.json")).contains("secret"));
    client.logout().unwrap();
    assert_eq!(client.cached_library(), None);
}

#[test]
fn reads_both_manifest_formats() {
    let package = pack();
    let binary = Manifest::parse(&package.binary(true)).unwrap();
    assert_eq!(Manifest::parse(&package.binary(false)).unwrap(), binary);
    let json = Manifest::parse(&package.json()).unwrap();
    assert_eq!((binary.version, json.version), (21, 13));
    assert_eq!(binary.app_name, "TestPack");
    assert_eq!(binary.size, 40_005);
    assert_eq!(binary.files, json.files);
    assert_eq!(
        binary.files[1].path,
        Path::new("Content").join("Pack").join("Çöl").join("B.umap")
    );
    assert_eq!(binary.chunks[2].hash, json.chunks[2].hash);
    assert_eq!(binary.chunks[2].sha, json.chunks[2].sha);
}

#[test]
fn survives_damaged_manifests() {
    let binary = pack().binary(false);
    let resigned = |mut bytes: Vec<u8>| {
        let size = (bytes.len() - 41) as u32;
        bytes[8..12].copy_from_slice(&size.to_le_bytes());
        bytes[12..16].copy_from_slice(&size.to_le_bytes());
        let hash = sha1(&bytes[41..]);
        bytes[16..36].copy_from_slice(&hash);
        bytes
    };
    assert!(Manifest::parse(&resigned(binary.clone())).is_ok());
    for end in 0..binary.len() {
        assert!(Manifest::parse(&binary[..end]).is_err());
        if end > 41 {
            assert!(Manifest::parse(&resigned(binary[..end].to_vec())).is_err());
        }
    }
    for index in 41..binary.len() {
        for value in [0, 0x7F, 0xFF] {
            let mut bytes = binary.clone();
            bytes[index] = value;
            let _ = Manifest::parse(&resigned(bytes));
        }
    }
    let mut changed = binary.clone();
    changed[60] ^= 1;
    let error = Manifest::parse(&changed).unwrap_err();
    assert_eq!(error.code, Code::ManifestCorrupt);

    let json = pack().json();
    for end in (0..json.len()).step_by(7) {
        assert!(Manifest::parse(&json[..end]).is_err());
    }
    let text = String::from_utf8(json).unwrap();
    for (from, to) in [
        ("\"Offset\":\"0", "\"Offset\":\"9"),
        ("\"Size\":\"", "\"Size\":\"-"),
        ("\"Size\":\"000", "\"Size\":\"255255255255"),
        ("\"DataGroupList\"", "\"Other\""),
        ("\"Guid\":\"0", "\"Guid\":\"F"),
        ("\"FileHash\":\"", "\"FileHash\":\"ğ"),
    ] {
        assert!(text.contains(from), "{from}");
        assert!(Manifest::parse(text.replace(from, to).as_bytes()).is_err());
    }
}

#[test]
fn refuses_unsafe_file_names() {
    for name in [
        "../x",
        "a/../../x",
        "/etc/x",
        "C:/x",
        "C:x",
        "\\\\server\\share\\x",
        "a\\..\\..\\x",
        "a.txt:stream",
        "Content/NUL",
        "Content/com1.txt",
        "a/./b",
        "a//b",
        "a. /b",
        "a./b",
        "",
        "a\u{1}",
    ] {
        let package = Package::new(&[(name, b"x".to_vec())]);
        for manifest in [package.binary(true), package.json()] {
            let error = Manifest::parse(&manifest).unwrap_err();
            assert_eq!(error.code, Code::ManifestCorrupt, "{name}");
        }
    }
    if cfg!(windows) {
        let package = Package::new(&[("a/B", b"x".to_vec()), ("A/b", b"y".to_vec())]);
        assert!(Manifest::parse(&package.json()).is_err());
    }
}

#[test]
fn downloads_past_bad_mirrors_damaged_chunks_and_signatures() {
    let package = pack();
    let failures = AtomicUsize::new(0);
    let server = package_server(
        package.clone(),
        package.binary(true),
        &[
            "https://evil.example/x.manifest",
            "/bad/x.manifest?sig=1",
            "/good/base/x.manifest?sig=2",
        ],
        "ChunksV4",
        move |call, bytes| {
            if call.path.starts_with("/bad/") {
                return Some(Answer(200, b"another file".to_vec(), Vec::new()));
            }
            if call.path.ends_with(".chunk") {
                assert!(call.path.starts_with("/good/base/ChunksV4/"));
                if call.query != "sig=2" {
                    return Some(Answer::status(403));
                }
                return match failures.fetch_add(1, Ordering::SeqCst) {
                    0 => Some(Answer(200, bytes[..bytes.len() / 2].to_vec(), Vec::new())),
                    1 => {
                        let mut bytes = bytes.to_vec();
                        let last = bytes.len() - 9;
                        bytes[last] ^= 0xFF;
                        Some(Answer(200, bytes, Vec::new()))
                    }
                    2 => Some(Answer::status(500)),
                    _ => None,
                };
            }
            None
        },
    );
    let (_dir, root) = temp();
    let client = signed_in(&server, &root);
    let vault = root.join("vault");
    let control = Control::default();
    let item = client
        .download(&vault, &asset("art1"), "art1", &control)
        .unwrap();
    check_files(&item, &package);
    assert_eq!(item.kind, Some(Kind::AssetPack));
    assert_eq!(item.size, Some(40_005));
    assert!(!vault.join("art1/asset.downloading").exists());
    assert_eq!(
        fs::read(vault.join("art1/manifest")).unwrap(),
        package.binary(true)
    );
    assert_eq!(control.progress().done, 40_005);

    let calls = server.count(".chunk");
    fs::remove_file(item.path.join("data/Content/Pack/small.txt")).unwrap();
    let item = client
        .download(&vault, &asset("art1"), "art1", &control)
        .unwrap();
    check_files(&item, &package);
    let repaired = server.count(".chunk") - calls;
    assert!((1..=3).contains(&repaired), "{repaired}");
}

#[test]
fn downloads_every_chunk_once_with_a_json_manifest_and_redirect() {
    let package = pack();
    let server = package_server(
        package.clone(),
        package.json(),
        &["/cdn/x.manifest"],
        "ChunksV3",
        |call, _| {
            (call.path == "/cdn/x.manifest").then(|| {
                Answer(
                    302,
                    Vec::new(),
                    vec![("Location", "/cdn/y.manifest".into())],
                )
            })
        },
    );
    let (_dir, root) = temp();
    let client = signed_in(&server, &root);
    let item = client
        .download(&root, &asset("art1"), "art1", &Control::default())
        .unwrap();
    check_files(&item, &package);
    assert_eq!(server.count(".chunk"), package.pieces.len());
}

#[test]
fn refuses_foreign_addresses_and_identifiers() {
    let package = pack();
    let server = package_server(
        package.clone(),
        package.json(),
        &["/cdn/x.manifest"],
        "ChunksV3",
        |_, _| {
            let target = "http://localhost:1/x?secret=1".to_string();
            Some(Answer(302, Vec::new(), vec![("Location", target)]))
        },
    );
    let (_dir, root) = temp();
    let client = signed_in(&server, &root);
    let control = Control::default();
    let error = client
        .download(&root, &asset("art1"), "art1", &control)
        .unwrap_err();
    assert_eq!(error.code, Code::HostRefused);
    hidden(&error);
    for id in ["..", "a/b", "a\\b", "C:x", "nul", "a:b", "a b", ""] {
        let error = client
            .download(&root, &asset(id), id, &control)
            .unwrap_err();
        assert_eq!(error.code, Code::InvalidName, "{id}");
        assert!(vault_item(&root, id).is_err());
        assert!(discard_download(&root, id).is_err());
    }
    assert!(!root.join("art1").exists());
}

#[test]
fn cancels_and_resumes_after_a_restart() {
    let package = pack();
    let (served, open) = (Arc::new(AtomicUsize::new(0)), AtomicBool::new(false));
    let open = Arc::new(open);
    let (count, gate) = (served.clone(), open.clone());
    let server = package_server(
        package.clone(),
        package.binary(true),
        &["/cdn/x.manifest"],
        "ChunksV4",
        move |call, _| {
            if call.path.ends_with(".chunk") && count.fetch_add(1, Ordering::SeqCst) >= 4 {
                for _ in 0..1000 {
                    if gate.load(Ordering::SeqCst) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            }
            None
        },
    );
    let (_dir, root) = temp();
    let client = Arc::new(signed_in(&server, &root));
    let (shared, vault) = (client.clone(), root.join("vault"));
    let target = vault.clone();
    let mut job =
        Job::start(move |control| shared.download(&target, &asset("art1"), "art1", control));
    let marker = vault.join("art1/asset.downloading");
    while job.progress().done < 8000 {
        assert!(job.poll().is_none());
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(Duration::from_millis(100));
    let error = client
        .download(&vault, &asset("art1"), "art1", &Control::default())
        .unwrap_err();
    assert_eq!(error.code, Code::EpicBusy);
    assert_eq!(
        discard_download(&vault, "art1").unwrap_err().code,
        Code::EpicBusy
    );
    job.cancel();
    assert_eq!(job.wait().unwrap().unwrap_err().code, Code::Cancelled);
    let saved = text(&marker).lines().count() - 1;
    assert_eq!(saved, 4);

    let item = vault_item(&vault, "art1").unwrap();
    assert!(!item.complete);
    let project = project(&root);
    let error = plan_install(
        &item,
        None,
        InstallTarget::Project(project),
        &Control::default(),
    );
    assert_eq!(error.unwrap_err().code, Code::DownloadIncomplete);

    open.store(true, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(200));
    fs::OpenOptions::new()
        .append(true)
        .open(&marker)
        .unwrap()
        .write_all(b"0000")
        .unwrap();
    let before = server.count(".chunk");
    let again = signed_in(&server, &root);
    let item = again
        .download(&vault, &asset("art1"), "art1", &Control::default())
        .unwrap();
    check_files(&item, &package);
    assert_eq!(server.count(".chunk") - before, package.pieces.len() - 4);
    let error = discard_download(&vault, "art1").unwrap_err();
    assert_eq!(error.code, Code::UnsafePath);
}

#[test]
fn repairs_data_that_changed_between_runs() {
    let package = pack();
    let broken = Arc::new(AtomicBool::new(true));
    let failing = broken.clone();
    let last = package.pieces.last().unwrap().name();
    let server = package_server(
        package.clone(),
        package.binary(true),
        &["/cdn/x.manifest"],
        "ChunksV4",
        move |call, _| {
            (failing.load(Ordering::SeqCst) && call.path.contains(&last))
                .then(|| Answer(200, vec![0; 100], Vec::new()))
        },
    );
    let (_dir, root) = temp();
    let client = signed_in(&server, &root);
    let control = Control::default();
    let download = || client.download(&root, &asset("art1"), "art1", &control);
    assert_eq!(download().unwrap_err().code, Code::DownloadCorrupt);
    assert!(!vault_item(&root, "art1").unwrap().complete);

    let file = root.join("art1/data/Content/Pack/A.uasset");
    let mut bytes = fs::read(&file).unwrap();
    bytes[5] ^= 1;
    fs::write(&file, bytes).unwrap();
    broken.store(false, Ordering::SeqCst);
    check_files(&download().unwrap(), &package);

    write(root.join("art2/asset.downloading"), "theirs");
    write(root.join("art2/data/Content/x"), "x");
    discard_download(&root, "art2").unwrap();
    assert!(!root.join("art2").exists());
}

#[test]
fn downloads_marketplace_items_through_the_launcher() {
    let package = pack();
    let manifest = package.binary(true);
    let own = Arc::new(Mutex::new(0));
    let ports = own.clone();
    let served = package.clone();
    let server = Server::start(move |call| {
        if let Some(answer) = common(call) {
            return answer;
        }
        let port = ports.lock().unwrap();
        if call.path.starts_with("/launcher/") {
            assert!(
                call.path
                    .ends_with("/namespace/ue/catalogItem/cat1/app/Pack_5.6/label/Live")
            );
            let url = format!("http://127.0.0.1:{port}/cdn/x.manifest");
            return Answer::json(json!({"elements": [{
                "hash": hex(&sha1(&manifest)),
                "manifests": [{"uri": url, "queryParams": [{"name": "k", "value": "v"}]}],
            }]}));
        }
        if call.path.ends_with(".manifest") {
            assert_eq!(call.query, "k=v");
            return Answer(200, manifest.clone(), Vec::new());
        }
        let piece = served.pieces.iter();
        let piece = piece
            .clone()
            .find(|piece| call.path.contains(&piece.name()));
        Answer(200, piece.unwrap().encode(), Vec::new())
    });
    *own.lock().unwrap() = server.port;
    let (_dir, root) = temp();
    let client = signed_in(&server, &root);
    let mut item = asset("Pack_5.6");
    item.shop = Shop::Marketplace;
    item.id = "cat1".into();
    item.namespace = "ue".into();
    let item = client
        .download(&root, &item, "Pack_5.6", &Control::default())
        .unwrap();
    check_files(&item, &package);
}

#[test]
fn lists_vault_folders() {
    let server = Server::start(|_| Answer::status(404));
    let (_dir, root) = temp();
    let client = epic(&server, &root.join("data"));
    let locations = Locations {
        program_data: Some(root.join("pd")),
        ..Locations::default()
    };
    let launcher = root.join("pd/Epic/EpicGamesLauncher/VaultCache");
    assert_eq!(client.vault_dir(&locations).unwrap(), launcher);
    client.set_vault_dir(&root.join("mine")).unwrap();
    assert_eq!(client.vault_dir(&locations).unwrap(), root.join("mine"));
    write(launcher.join("Tool/data/Engine/Plugins/T/T.uplugin"), "{}");
    write(root.join("mine/Game/data/Game.uproject"), "{}");
    write(root.join("mine/Half/data/Content/x"), "");
    write(root.join("mine/Half/asset.downloading"), "");
    write(root.join("mine/other/readme.txt"), "");
    let (mut items, errors) = client.vault_items(&locations);
    assert!(errors.is_empty());
    items.sort_by(|a, b| a.id.cmp(&b.id));
    let found: Vec<_> = items
        .iter()
        .map(|item| (&*item.id, item.kind.clone().unwrap(), item.complete))
        .collect();
    assert_eq!(
        found,
        [
            ("Game", Kind::CompleteProject, true),
            ("Half", Kind::AssetPack, false),
            ("Tool", Kind::CodePlugin, true),
        ]
    );
}

fn project(root: &Path) -> PathBuf {
    let file = root.join("My Game/Game.uproject");
    write(&file, r#"{"EngineAssociation": "5.6"}"#);
    file
}

fn pack_item(root: &Path) -> VaultItem {
    for name in ["Pack/A.uasset", "Pack/New/B.uasset", "C.uasset"] {
        let file = root.join("vault/pack/data/Content").join(name);
        write(file, format!("new {name}"));
    }
    vault_item(&root.join("vault"), "pack").unwrap()
}

fn snapshot(folder: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.ends_with("Saved") {
            continue;
        }
        if path.is_dir() {
            found.extend(snapshot(&path));
            found.push((path, None));
        } else {
            let bytes = fs::read(&path).unwrap();
            found.push((path, Some(bytes)));
        }
    }
    found.sort();
    found
}

#[test]
fn installs_packs_with_conflicts() {
    let (_dir, root) = temp();
    let control = Control::default();
    let item = pack_item(&root);
    let file = project(&root);
    let dir = file.parent().unwrap();
    let target = || InstallTarget::Project(file.clone());
    write(dir.join("Content/Pack/A.uasset"), "old");
    write(dir.join("Content/Pack/Mine.uasset"), "mine");
    let before = snapshot(dir);

    let plan = plan_install(&item, None, target(), &control).unwrap();
    let conflict = Path::new("Content").join("Pack").join("A.uasset");
    assert_eq!((plan.files, &plan.conflicts), (3, &vec![conflict.clone()]));
    assert_eq!(snapshot(dir), before);

    let done = install(&plan, OnConflict::Skip, &control).unwrap();
    assert_eq!((done.files, done.kept), (2, vec![conflict]));
    assert_eq!(done.backup, None);
    assert_eq!(text(dir.join("Content/Pack/A.uasset")), "old");
    assert_eq!(text(dir.join("Content/C.uasset")), "new C.uasset");

    let error = install(&plan, OnConflict::Overwrite, &control).unwrap_err();
    assert_eq!(error.code, Code::FileChanged);

    let plan = plan_install(&item, Some(&Kind::AssetPack), target(), &control).unwrap();
    assert_eq!(plan.conflicts.len(), 3);
    let done = install(&plan, OnConflict::Overwrite, &control).unwrap();
    let backup = done.backup.unwrap();
    assert_eq!(text(backup.join("Content/Pack/A.uasset")), "old");
    assert_eq!(text(dir.join("Content/Pack/A.uasset")), "new Pack/A.uasset");
    assert_eq!(text(dir.join("Content/Pack/Mine.uasset")), "mine");
    plan_install(&item, None, target(), &control).unwrap();
    assert_eq!(text(backup.join("Content/Pack/A.uasset")), "old");
    assert!(!backup.with_file_name("new").exists());

    let engine = InstallTarget::Engine(root.clone());
    let error = plan_install(&item, None, engine, &control).unwrap_err();
    assert_eq!(error.code, Code::PackageUnsupported);
}

#[test]
fn installs_only_files_of_the_manifest() {
    let (_dir, root) = temp();
    let control = Control::default();
    let item = pack_item(&root);
    let names = ["Content/C.uasset", "Content/Pack/A.uasset"];
    let package = Package::new(&names.map(|name| (name, b"x".to_vec())));
    write(item.path.join("manifest"), package.binary(true));
    let target = || InstallTarget::Project(project(&root));
    let plan = plan_install(&item, None, target(), &control).unwrap();
    assert_eq!(plan.files, 2);
    fs::remove_file(item.path.join("data/Content/C.uasset")).unwrap();
    let error = plan_install(&item, None, target(), &control).unwrap_err();
    assert_eq!(error.code, Code::DownloadIncomplete);
}

#[cfg(windows)]
#[test]
fn rolls_back_a_failed_install() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_dir, root) = temp();
    let control = Control::default();
    let item = pack_item(&root);
    let file = project(&root);
    let dir = file.parent().unwrap();
    write(dir.join("Content/C.uasset"), "old c");
    write(dir.join("Content/Pack/A.uasset"), "old a");
    let before = snapshot(dir);
    let plan = plan_install(&item, None, InstallTarget::Project(file.clone()), &control).unwrap();
    for name in ["C.uasset", "Pack/A.uasset"] {
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(dir.join("Content").join(name))
            .unwrap();
        let error = install(&plan, OnConflict::Overwrite, &control).unwrap_err();
        assert_eq!(error.code, Code::FileWrite);
        drop(held);
        assert_eq!(snapshot(dir), before);
    }
    let cancelled = Control::default();
    cancelled.cancel.cancel();
    let error = install(&plan, OnConflict::Overwrite, &cancelled).unwrap_err();
    assert_eq!(error.code, Code::Cancelled);
    assert_eq!(snapshot(dir), before);
    let left = fs::read_dir(dir.join("Saved/UnrealHub")).unwrap().count();
    assert_eq!(left, 1);
    install(&plan, OnConflict::Overwrite, &control).unwrap();
}

#[test]
fn recovers_an_install_stopped_by_a_crash() {
    let (_dir, root) = temp();
    let control = Control::default();
    let item = pack_item(&root);
    let file = project(&root);
    let dir = file.parent().unwrap();
    let work = dir.join("Saved/UnrealHub/install-1");
    write(dir.join("Content/placed"), "new");
    write(work.join("backup/Content/placed"), "old");
    write(dir.join("Content/Added/added"), "new");
    write(work.join("new/Content/moved"), "new");
    write(work.join("backup/Content/moved"), "old");
    write(work.join("new/Content/waiting"), "new");
    write(dir.join("Content/waiting"), "old");
    let journal = json!({
        "files": ["Content/placed", "Content/Added/added", "Content/moved", "Content/waiting"],
        "folders": ["Content/Added"],
    });
    write(work.join("journal.json"), journal.to_string());
    let staging = dir.join("Saved/UnrealHub/install-2");
    write(staging.join("new/Content/placed"), "half");
    let target = || InstallTarget::Project(file.clone());
    plan_install(&item, None, target(), &control).unwrap();
    for name in ["placed", "moved", "waiting"] {
        assert_eq!(text(dir.join("Content").join(name)), "old", "{name}");
    }
    assert!(!dir.join("Content/Added").exists());
    assert!(!work.exists() && !staging.exists());

    let outside = root.join("outside.txt");
    write(&outside, "keep");
    let journal = json!({"files": ["../outside.txt"], "folders": []});
    write(work.join("journal.json"), journal.to_string());
    let error = plan_install(&item, None, target(), &control).unwrap_err();
    assert_eq!(error.code, Code::FileCorrupt);
    assert_eq!(text(&outside), "keep");
}

#[cfg(windows)]
#[test]
fn refuses_links_out_of_the_project() {
    let (_dir, root) = temp();
    let item = pack_item(&root);
    let file = project(&root);
    let outside = root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let link = file.with_file_name("Content");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([&link, &outside])
        .output()
        .unwrap();
    assert!(made.status.success());
    let target = InstallTarget::Project(file);
    let error = plan_install(&item, None, target, &Control::default()).unwrap_err();
    assert_eq!(error.code, Code::UnsafePath);
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}

#[test]
fn installs_plugins_and_complete_projects() {
    let (_dir, root) = temp();
    let control = Control::default();
    let vault = root.join("vault");
    let plugin = "Marketplace/Tool/Tool.uplugin";
    write(
        vault.join("tool/data/Engine/Plugins").join(plugin),
        "plugin",
    );
    let item = vault_item(&vault, "tool").unwrap();
    let file = project(&root);
    let plan = plan_install(&item, None, InstallTarget::Project(file.clone()), &control).unwrap();
    install(&plan, OnConflict::Skip, &control).unwrap();
    let installed = file.with_file_name("Plugins").join(plugin);
    assert_eq!(text(installed), "plugin");

    let engine = root.join("UE_5.6");
    let target = || InstallTarget::Engine(engine.clone());
    let error = plan_install(&item, None, target(), &control).unwrap_err();
    assert_eq!(error.code, Code::EngineMissing);
    write(engine.join("Engine/Binaries/Win64/UnrealEditor.exe"), "");
    let plan = plan_install(&item, None, target(), &control).unwrap();
    install(&plan, OnConflict::Skip, &control).unwrap();
    assert_eq!(text(engine.join("Engine/Plugins").join(plugin)), "plugin");

    write(vault.join("game/data/Sample.uproject"), "{}");
    write(vault.join("game/data/Content/A.uasset"), "a");
    let item = vault_item(&vault, "game").unwrap();
    let target = |name: &str| InstallTarget::NewProject {
        folder: root.join("projects"),
        name: name.into(),
    };
    let error = plan_install(&item, None, InstallTarget::Project(file), &control).unwrap_err();
    assert_eq!(error.code, Code::PackageUnsupported);
    let plan = plan_install(&item, None, target("New Game"), &control).unwrap();
    let done = install(&plan, OnConflict::Skip, &control).unwrap();
    assert_eq!(
        done.path,
        root.join("projects")
            .join("New Game")
            .join("New Game.uproject")
    );
    assert_eq!(text(root.join("projects/New Game/Content/A.uasset")), "a");
    let error = plan_install(&item, None, target("New Game"), &control).unwrap_err();
    assert_eq!(error.code, Code::AlreadyExists);
    let plan = plan_install(&item, None, target("../x"), &control).unwrap();
    let error = install(&plan, OnConflict::Skip, &control).unwrap_err();
    assert_eq!(error.code, Code::InvalidName);
}

#[test]
#[ignore = "reads manifests installed on this computer"]
fn reads_local_manifests() {
    let locations = Locations::system();
    let scan = scan_engines(&locations, &[], &Reporter::silent());
    let mut folders: Vec<_> = scan
        .engines
        .iter()
        .map(|engine| engine.path.join(".egstore"))
        .collect();
    folders.push(
        r"C:\ProgramData\Epic\EpicOnlineServices\InstallHelper\InstalledItems\ManifestCache".into(),
    );
    let mut count = 0;
    for folder in folders {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "manifest") {
                continue;
            }
            let bytes = fs::read(&path).unwrap();
            let manifest = Manifest::parse(&bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let windows = manifest.chunks.iter().filter_map(|chunk| chunk.window);
            println!(
                "{}: raw sha1 {}, version {}, {} files, {} chunks, {} bytes, largest chunk {}",
                path.display(),
                hex(&sha1(&bytes)),
                manifest.version,
                manifest.files.len(),
                manifest.chunks.len(),
                manifest.size,
                windows.max().unwrap_or_default(),
            );
            count += 1;
        }
    }
    assert!(count > 0);
}
