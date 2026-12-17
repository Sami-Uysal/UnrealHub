use crate::{
    Code, Error,
    epic::http::{Allowed, Http, Request, detached},
    jobs::Control,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const RUNNING: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = "Sami-Uysal/UnrealHub";
const LIMIT: u64 = 200 << 20;
const GITHUB: Allowed = Allowed {
    domains: &[],
    hosts: &[
        "api.github.com",
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ],
};

#[derive(Clone)]
pub struct Updates {
    http: Http,
    api: String,
    running: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Installer {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub installer: Option<Installer>,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            http: Http::new(&GITHUB, None),
            api: "https://api.github.com".into(),
            running: RUNNING.into(),
        }
    }
}

impl Updates {
    pub fn local(port: u16, running: &str) -> Self {
        let api = format!("http://127.0.0.1:{port}");
        Self {
            http: Http::new(&GITHUB, Some(api.clone())),
            api,
            running: running.into(),
        }
    }

    pub fn check(&self, control: &Control) -> Result<Option<Release>, Error> {
        let url = format!("{}/repos/{REPOSITORY}/releases?per_page=30", self.api);
        let reply = self.http.call(&Request::get("releases", url), control);
        let reply = reply.map_err(refused)?;
        let releases = reply.json().map_err(refused)?;
        let releases = releases
            .as_array()
            .ok_or_else(|| refused(reply.unexpected("not a list")))?;
        let running = Version::parse(&self.running);
        let newest = releases
            .iter()
            .filter(|release| release["draft"] != true)
            .filter_map(|release| {
                let text = release["tag_name"].as_str()?.strip_prefix('v')?;
                let version = Version::parse(text)?;
                let running = running.as_ref()?;
                let wanted = !running.stable || version.stable && release["prerelease"] != true;
                (wanted && version > *running).then_some((version, text, release))
            })
            .max_by(|(a, ..), (b, ..)| a.cmp(b));
        Ok(newest.map(|(_, version, release)| Release {
            version: version.into(),
            notes: release["body"].as_str().unwrap_or_default().into(),
            installer: installer(release, version),
        }))
    }

    pub fn download(
        &self,
        version: &str,
        installer: &Installer,
        data: &Path,
        control: &Control,
    ) -> Result<PathBuf, Error> {
        discard(data);
        let (http, url, size) = (self.http.clone(), installer.url.clone(), installer.size);
        let bytes = detached(control, move || {
            let result = http.download("installer", &url, size);
            result.map_err(|(_, error)| error)
        })
        .map_err(refused)?;
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if bytes.len() as u64 != installer.size || hash != installer.sha256 {
            let detail = "size or SHA-256 differs from the release";
            return Err(Error::new(Code::DownloadCorrupt, &installer.url, detail));
        }
        let file = folder(data).join(file_name(version));
        let failed = |error| Error::new(Code::FileWrite, &file, error);
        fs::create_dir_all(folder(data)).map_err(failed)?;
        fs::write(&file, bytes).map_err(failed)?;
        Ok(file)
    }
}

pub fn page(version: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/tag/v{version}")
}

pub fn installed() -> bool {
    cfg!(windows)
        && env::current_exe()
            .is_ok_and(|exe| exe.with_file_name("Uninstall UnrealHub.exe").is_file())
}

pub fn discard(data: &Path) {
    let _ = fs::remove_dir_all(folder(data));
}

pub fn install(file: &Path) -> Result<(), Error> {
    Command::new(file)
        .args(["--updated", "/S", "--force-run"])
        .current_dir(file.parent().unwrap_or(file))
        .spawn()
        .map(drop)
        .map_err(|error| Error::new(Code::LaunchFailed, file, error))
}

fn folder(data: &Path) -> PathBuf {
    data.join("updates")
}

fn file_name(version: &str) -> String {
    format!("UnrealHub-Setup-{version}.exe")
}

fn refused(error: Error) -> Error {
    match error.code {
        Code::EpicRefused | Code::HostRefused => Error {
            code: Code::UpdateRefused,
            ..error
        },
        _ => error,
    }
}

fn installer(release: &Value, version: &str) -> Option<Installer> {
    let name = file_name(version);
    let assets = release["assets"].as_array()?;
    let asset = assets.iter().find(|asset| asset["name"] == *name)?;
    let size = asset["size"].as_u64().filter(|size| *size <= LIMIT)?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    let valid = sha256.len() == 64 && sha256.bytes().all(|byte| byte.is_ascii_hexdigit());
    let url = asset["browser_download_url"].as_str()?;
    valid.then(|| Installer {
        url: url.into(),
        size,
        sha256: sha256.to_ascii_lowercase(),
    })
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Text(String),
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    numbers: [u64; 3],
    stable: bool,
    parts: Vec<Part>,
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let number = |text: &str| -> Option<u64> {
            let digits = text.bytes().all(|byte| byte.is_ascii_digit());
            digits.then(|| text.parse().ok())?
        };
        let (numbers, rest) = match text.split_once('-') {
            Some((numbers, rest)) => (numbers, Some(rest)),
            None => (text, None),
        };
        let numbers: Option<Vec<_>> = numbers.split('.').map(number).collect();
        let parts: Option<Vec<_>> = rest
            .into_iter()
            .flat_map(|rest| rest.split('.'))
            .map(|part| {
                let valid = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-';
                let valid = !part.is_empty() && part.bytes().all(valid);
                valid.then(|| number(part).map_or_else(|| Part::Text(part.into()), Part::Number))
            })
            .collect();
        Some(Self {
            numbers: numbers?.try_into().ok()?,
            stable: rest.is_none(),
            parts: parts?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        let ordered = [
            "1.6.1",
            "1.10.0",
            "2.0.0-alpha.1",
            "2.0.0-beta",
            "2.0.0-beta.2",
            "2.0.0-beta.10",
            "2.0.0-beta.x",
            "2.0.0-rc.1",
            "2.0.0",
            "2.0.1",
        ]
        .map(|text| Version::parse(text).unwrap());
        assert!(ordered.is_sorted_by(|a, b| a < b));
        for text in [
            "",
            "2",
            "2.0",
            "2.0.0.0",
            "2.0.x",
            "2.0.0-",
            "2.0.0-a..b",
            "2.0.0-a/b",
            "+2.0.0",
            "2.0.0+1",
            "v2.0.0",
            "2.0.99999999999999999999",
        ] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }

    #[test]
    fn only_github_addresses_are_allowed() {
        let http = Http::new(&GITHUB, None);
        assert!(http.allowed("https://github.com/a/b").is_ok());
        for url in [
            "http://github.com/a",
            "https://evil.github.com/a",
            "https://raw.githubusercontent.com/a",
            "https://www.fab.com/a",
        ] {
            assert!(http.allowed(url).is_err(), "{url}");
        }
    }

    #[test]
    #[ignore = "contacts GitHub without an account"]
    fn public_releases_answer() {
        let updates = Updates {
            running: "1.0.0".into(),
            ..Updates::default()
        };
        let release = updates.check(&Control::default()).unwrap().unwrap();
        assert!(Version::parse(&release.version) >= Version::parse("1.6.1"));
        assert!(release.installer.is_some());
    }
}
