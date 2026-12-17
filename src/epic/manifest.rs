use crate::{Code, Error, files::plain_relative, paths};
use flate2::read::ZlibDecoder;
use serde_json::{Map, Value};
use sha1::{Digest, Sha1};
use std::{
    collections::{HashMap, HashSet},
    fmt::{self, Write},
    io::Read,
    path::PathBuf,
};

const MAGIC: u32 = 0x44BE_C00C;
const CHUNK_MAGIC: u32 = 0xB1FE_3AA2;
const COMPRESSED: u8 = 1;
const ENCRYPTED: u8 = 2;
const SHA1_PRESENT: u8 = 2;
const HEADER: u32 = 41;
const BODY_LIMIT: u64 = 256 << 20;
const MAX_WINDOW: u32 = 16 << 20;
pub(super) const CHUNK_LIMIT: u64 = MAX_WINDOW as u64 + (64 << 10);

type Parsed<T> = Result<T, String>;
pub type Hash = [u8; 20];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Guid(pub [u32; 4]);

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|part| write!(f, "{part:08X}"))
    }
}

impl Guid {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.len() != 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let mut parts = [0; 4];
        for (index, part) in parts.iter_mut().enumerate() {
            *part = u32::from_str_radix(&text[index * 8..index * 8 + 8], 16).ok()?;
        }
        Some(Self(parts))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chunk {
    pub guid: Guid,
    pub hash: u64,
    pub sha: Option<Hash>,
    pub group: u8,
    pub window: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub chunk: usize,
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: PathBuf,
    pub sha: Hash,
    pub size: u64,
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub version: u32,
    pub app_name: String,
    pub build_version: String,
    pub chunks: Vec<Chunk>,
    pub files: Vec<File>,
    pub size: u64,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        let parsed = if bytes.starts_with(&MAGIC.to_le_bytes()) {
            binary(bytes)
        } else {
            json(bytes)
        };
        parsed
            .and_then(Self::check)
            .map_err(|detail| Error::new(Code::ManifestCorrupt, "", detail))
    }

    pub(super) fn chunk_path(&self, chunk: &Chunk) -> String {
        let folder = match self.version {
            15.. => "ChunksV4",
            6.. => "ChunksV3",
            3.. => "ChunksV2",
            _ => "Chunks",
        };
        let Chunk {
            guid, hash, group, ..
        } = chunk;
        format!("{folder}/{group:02}/{hash:016X}_{guid}.chunk")
    }

    fn check(mut self) -> Parsed<Self> {
        let mut seen = HashSet::new();
        for file in &mut self.files {
            if !seen.insert(paths::absolute_key(&file.path)) {
                return Err("two files have the same name".into());
            }
            for part in &file.parts {
                let window = self.chunks[part.chunk].window.unwrap_or(MAX_WINDOW);
                let end = part.offset.checked_add(part.size);
                if end.is_none_or(|end| end > window) {
                    return Err("a file part is outside its chunk".into());
                }
                file.size += u64::from(part.size);
            }
            self.size = self
                .size
                .checked_add(file.size)
                .ok_or("package size overflow")?;
        }
        Ok(self)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Parsed<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or("unexpected end")?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Parsed<[u8; N]> {
        self.take(N)?
            .try_into()
            .map_err(|_| "unexpected end".to_string())
    }

    fn byte(&mut self) -> Parsed<u8> {
        Ok(self.array::<1>()?[0])
    }

    fn u32(&mut self) -> Parsed<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Parsed<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn guid(&mut self) -> Parsed<Guid> {
        Ok(Guid([self.u32()?, self.u32()?, self.u32()?, self.u32()?]))
    }

    fn count(&mut self, smallest: usize) -> Parsed<usize> {
        let count = self.u32()? as usize;
        if count > self.0.len() / smallest {
            return Err("a count is larger than the data".into());
        }
        Ok(count)
    }

    fn text(&mut self) -> Parsed<String> {
        let length = i32::from_le_bytes(self.array()?);
        let count = length.unsigned_abs() as usize;
        let invalid = || "invalid text".to_string();
        let text = if length < 0 {
            let bytes = self.take(count.checked_mul(2).ok_or_else(invalid)?)?;
            let units: Vec<_> = bytes
                .as_chunks()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16(&units).map_err(|_| invalid())?
        } else {
            String::from_utf8(self.take(count)?.to_vec()).map_err(|_| invalid())?
        };
        match text.strip_suffix('\0') {
            Some(text) if !text.contains('\0') => Ok(text.to_string()),
            None if count == 0 => Ok(text),
            _ => Err(invalid()),
        }
    }

    fn section(&mut self) -> Parsed<Reader<'a>> {
        let size = self.u32()? as usize;
        Ok(Reader(self.take(
            size.checked_sub(4).ok_or("invalid section size")?,
        )?))
    }

    fn column<T>(&mut self, count: usize, read: impl Fn(&mut Self) -> Parsed<T>) -> Parsed<Vec<T>> {
        (0..count).map(|_| read(self)).collect()
    }
}

fn inflate(bytes: &[u8], limit: u64) -> Parsed<Vec<u8>> {
    let mut output = Vec::new();
    ZlibDecoder::new(bytes)
        .take(limit + 1)
        .read_to_end(&mut output)
        .map_err(|_| "invalid compressed data")?;
    if output.len() as u64 > limit {
        return Err("decompressed data is too large".into());
    }
    Ok(output)
}

pub(super) fn sha1(bytes: &[u8]) -> Hash {
    Sha1::digest(bytes).into()
}

pub(super) fn hex(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

pub(super) fn parse_hex(text: &str) -> Option<Hash> {
    let mut hash = Hash::default();
    if text.len() != 40 || !text.is_ascii() {
        return None;
    }
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(hash)
}

fn present(hash: Hash) -> Option<Hash> {
    (hash != Hash::default()).then_some(hash)
}

fn binary(bytes: &[u8]) -> Parsed<Manifest> {
    let mut reader = Reader(bytes);
    reader.u32()?;
    let header = reader.u32()?;
    let size = reader.u32()?;
    let stored = reader.u32()? as usize;
    let hash: Hash = reader.array()?;
    let flags = reader.byte()?;
    let version = reader.u32()?;
    let extra = header
        .checked_sub(HEADER)
        .ok_or("the header is cut short")?;
    reader.take(extra as usize)?;
    if flags & ENCRYPTED != 0 {
        return Err("the manifest is encrypted".into());
    }
    if u64::from(size) > BODY_LIMIT {
        return Err("the manifest is too large".into());
    }
    let body = if flags & COMPRESSED != 0 {
        inflate(reader.take(stored)?, size.into())?
    } else {
        reader.take(size as usize)?.to_vec()
    };
    if body.len() != size as usize || sha1(&body) != hash {
        return Err("the manifest hash does not match".into());
    }

    let mut body = Reader(&body);
    let mut meta = body.section()?;
    meta.byte()?;
    meta.u32()?;
    if meta.byte()? != 0 {
        return Err("file based manifests are not supported".into());
    }
    meta.u32()?;
    let app_name = meta.text()?;
    let build_version = meta.text()?;
    let chunks = binary_chunks(body.section()?)?;
    let files = binary_files(body.section()?, &chunks)?;
    Ok(Manifest {
        version,
        app_name,
        build_version,
        chunks,
        files,
        size: 0,
    })
}

fn binary_chunks(mut list: Reader) -> Parsed<Vec<Chunk>> {
    list.byte()?;
    let count = list.count(16 + 8 + 20 + 1 + 4 + 8)?;
    let guids = list.column(count, Reader::guid)?;
    let hashes = list.column(count, Reader::u64)?;
    let shas = list.column(count, Reader::array)?;
    let groups = list.column(count, Reader::byte)?;
    let windows = list.column(count, Reader::u32)?;
    if windows.iter().any(|window| *window > MAX_WINDOW) {
        return Err("a chunk is too large".into());
    }
    Ok((0..count)
        .map(|index| Chunk {
            guid: guids[index],
            hash: hashes[index],
            sha: present(shas[index]),
            group: groups[index],
            window: Some(windows[index]),
        })
        .collect())
}

fn index(chunks: &[Chunk]) -> Parsed<HashMap<Guid, usize>> {
    let known: HashMap<_, _> = chunks
        .iter()
        .enumerate()
        .map(|(index, chunk)| (chunk.guid, index))
        .collect();
    if known.len() != chunks.len() {
        return Err("a chunk is listed twice".into());
    }
    Ok(known)
}

fn binary_files(mut list: Reader, chunks: &[Chunk]) -> Parsed<Vec<File>> {
    const PART: usize = 28;
    let known = index(chunks)?;
    list.byte()?;
    let count = list.count(4 + 4 + 20 + 1 + 4 + 4)?;
    let names = list.column(count, Reader::text)?;
    let links = list.column(count, Reader::text)?;
    if links.iter().any(|link| !link.is_empty()) {
        return Err("the package contains a link".into());
    }
    let hashes = list.column(count, Reader::array)?;
    list.take(count)?;
    for _ in 0..count {
        let tags = list.count(4)?;
        for _ in 0..tags {
            list.text()?;
        }
    }
    let mut files = Vec::with_capacity(count);
    for (name, sha) in names.iter().zip(hashes) {
        let parts = list.count(PART)?;
        let parts = list.column(parts, |list| {
            let size = list.u32()? as usize;
            let extra = size.checked_sub(PART).ok_or("invalid file part")?;
            let guid = list.guid()?;
            let part = Part {
                chunk: *known.get(&guid).ok_or("a chunk is missing")?,
                offset: list.u32()?,
                size: list.u32()?,
            };
            list.take(extra)?;
            Ok(part)
        })?;
        files.push(File {
            path: file_path(name)?,
            sha,
            size: 0,
            parts,
        });
    }
    Ok(files)
}

fn file_path(name: &str) -> Parsed<PathBuf> {
    plain_relative(name).ok_or_else(|| "a file name is not safe".into())
}

fn blob<const N: usize>(value: &Value) -> Parsed<[u8; N]> {
    let invalid = || "invalid number".to_string();
    let text = value.as_str().ok_or_else(invalid)?;
    if !text.len().is_multiple_of(3) || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    let mut output = [0; N];
    for index in 0..text.len() / 3 {
        let byte = text[index * 3..index * 3 + 3]
            .parse()
            .map_err(|_| invalid())?;
        match output.get_mut(index) {
            Some(slot) => *slot = byte,
            None if byte == 0 => {}
            None => return Err(invalid()),
        }
    }
    Ok(output)
}

fn json(bytes: &[u8]) -> Parsed<Manifest> {
    let root: Value = serde_json::from_slice(bytes).map_err(|_| "unknown manifest format")?;
    if root["bIsFileData"] == true {
        return Err("file based manifests are not supported".into());
    }
    let table = |name: &str| root[name].as_object().ok_or(format!("{name} is missing"));
    let none = Map::new();
    let shas = root["ChunkShaList"].as_object().unwrap_or(&none);
    let groups = table("DataGroupList")?;
    let mut chunks = Vec::new();
    for (name, hash) in table("ChunkHashList")? {
        let sha = match shas.get(name) {
            Some(sha) => sha
                .as_str()
                .and_then(parse_hex)
                .map(present)
                .ok_or("invalid chunk hash")?,
            None => None,
        };
        chunks.push(Chunk {
            guid: Guid::parse(name).ok_or("invalid chunk name")?,
            hash: u64::from_le_bytes(blob(hash)?),
            sha,
            group: blob::<1>(groups.get(name).ok_or("a chunk group is missing")?)?[0],
            window: None,
        });
    }
    let known = index(&chunks)?;
    let mut files = Vec::new();
    let list = root["FileManifestList"].as_array();
    for item in list.ok_or("FileManifestList is missing")? {
        if item["SymlinkTarget"]
            .as_str()
            .is_some_and(|link| !link.is_empty())
        {
            return Err("the package contains a link".into());
        }
        let mut parts = Vec::new();
        for part in item["FileChunkParts"]
            .as_array()
            .ok_or("FileChunkParts is missing")?
        {
            let guid = part["Guid"].as_str().and_then(Guid::parse);
            parts.push(Part {
                chunk: *guid
                    .and_then(|guid| known.get(&guid))
                    .ok_or("a chunk is missing")?,
                offset: u32::from_le_bytes(blob(&part["Offset"])?),
                size: u32::from_le_bytes(blob(&part["Size"])?),
            });
        }
        files.push(File {
            path: file_path(item["Filename"].as_str().unwrap_or_default())?,
            sha: blob(&item["FileHash"])?,
            size: 0,
            parts,
        });
    }
    let text = |name: &str| root[name].as_str().unwrap_or_default().to_string();
    Ok(Manifest {
        version: u32::from_le_bytes(blob(&root["ManifestFileVersion"])?),
        app_name: text("AppNameString"),
        build_version: text("BuildVersionString"),
        chunks,
        files,
        size: 0,
    })
}

pub(super) fn decode_chunk(raw: &[u8], chunk: &Chunk) -> Parsed<Vec<u8>> {
    let mut reader = Reader(raw);
    if reader.u32()? != CHUNK_MAGIC {
        return Err("not a chunk".into());
    }
    let version = reader.u32()?;
    let header = reader.u32()? as usize;
    let stored = reader.u32()? as usize;
    if reader.guid()? != chunk.guid {
        return Err("another chunk was returned".into());
    }
    reader.u64()?;
    let flags = reader.byte()?;
    let mut expected = chunk.sha;
    if version >= 2 {
        let sha = reader.array()?;
        if reader.byte()? & SHA1_PRESENT != 0 {
            expected = expected.or(present(sha));
        }
    }
    let data = header
        .checked_add(stored)
        .and_then(|end| raw.get(header..end))
        .filter(|_| header >= HEADER as usize)
        .ok_or("the chunk is cut short")?;
    if flags & ENCRYPTED != 0 {
        return Err("the chunk is encrypted".into());
    }
    let window = chunk.window.unwrap_or(MAX_WINDOW);
    let data = if flags & COMPRESSED != 0 {
        inflate(data, window.into())?
    } else {
        data.to_vec()
    };
    let size = data.len() as u64;
    if chunk.window.is_some_and(|window| size != u64::from(window)) || size > window.into() {
        return Err("the chunk size does not match".into());
    }
    if expected.is_some_and(|expected| sha1(&data) != expected) {
        return Err("the chunk hash does not match".into());
    }
    Ok(data)
}
