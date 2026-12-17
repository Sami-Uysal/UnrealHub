#![allow(dead_code)]

use flate2::{Compression, write::ZlibEncoder};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
};

pub const LOGIN_CODE: &str = "0123456789abcdef0123456789abcdef";
const WINDOW: usize = 4096;

#[derive(Clone, Debug)]
pub struct Call {
    pub method: String,
    pub path: String,
    pub query: String,
    pub authorization: String,
    pub agent: String,
    pub body: String,
}

pub struct Answer(pub u16, pub Vec<u8>, pub Vec<(&'static str, String)>);

impl Answer {
    pub fn json(value: Value) -> Self {
        Self(200, value.to_string().into_bytes(), Vec::new())
    }

    pub fn status(status: u16) -> Self {
        let body = json!({
            "errorCode": "errors.com.epicgames.test.refused",
            "errorMessage": "contains secret-echo",
        });
        Self(status, body.to_string().into_bytes(), Vec::new())
    }
}

pub struct Server {
    pub port: u16,
    pub calls: Arc<Mutex<Vec<Call>>>,
}

impl Server {
    pub fn start(handler: impl Fn(&Call) -> Answer + Send + Sync + 'static) -> Self {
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

    pub fn count(&self, part: &str) -> usize {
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

pub fn sha1(bytes: &[u8]) -> [u8; 20] {
    Sha1::digest(bytes).into()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[derive(Clone)]
pub struct Piece {
    guid: [u32; 4],
    hash: u64,
    group: u8,
    data: Vec<u8>,
}

impl Piece {
    pub fn name(&self) -> String {
        let [a, b, c, d] = self.guid;
        format!("{a:08X}{b:08X}{c:08X}{d:08X}")
    }

    pub fn path(&self, folder: &str) -> String {
        format!(
            "{folder}/{:02}/{:016X}_{}.chunk",
            self.group,
            self.hash,
            self.name()
        )
    }

    pub fn encode(&self) -> Vec<u8> {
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
pub struct Package {
    pub files: Vec<(String, Vec<u8>)>,
    pub pieces: Vec<Piece>,
}

impl Package {
    pub fn new(files: &[(&str, Vec<u8>)]) -> Self {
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

    pub fn binary(&self, compressed: bool) -> Vec<u8> {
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

    pub fn json(&self) -> Vec<u8> {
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

pub fn noise(seed: u32, size: usize) -> Vec<u8> {
    let mut state = seed | 1;
    (0..size)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) as u8
        })
        .collect()
}

pub fn pack() -> Package {
    Package::new(&[
        ("Content/Pack/A.uasset", noise(1, 10_000)),
        ("Content/Pack/Çöl/B.umap", noise(2, 30_000)),
        ("Content/Pack/Empty.txt", Vec::new()),
        ("Content/Pack/small.txt", b"small".to_vec()),
    ])
}

pub fn token(number: usize, expires: u32) -> Answer {
    Answer::json(json!({
        "access_token": format!("secret-access-{number}"),
        "refresh_token": format!("secret-refresh-{number}"),
        "account_id": "acc1",
        "displayName": "Ada",
        "expires_in": expires,
        "refresh_expires_in": 100_000,
    }))
}

pub fn common(call: &Call) -> Option<Answer> {
    match &*call.path {
        "/account/api/oauth/token" => Some(token(1, 7200)),
        _ => None,
    }
}

pub fn info(port: u16, manifest: &[u8], urls: &[&str]) -> Answer {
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

pub fn package_server(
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
        if call.path.starts_with("/e/accounts/") || call.path.starts_with("/library/") {
            return special(call, &[]).unwrap_or(Answer::status(404));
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
