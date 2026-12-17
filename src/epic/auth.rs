use super::{
    Epic,
    http::{Reply, Request},
    library,
};
use crate::{Code, Error, files, jobs::Control};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::{
    fmt, fs,
    io::{self, ErrorKind},
    path::Path,
    sync::{MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const CLIENT_SECRET: &str = "daafbccc737745039dffe53d94fc76cf";
const TOKEN_FILE: &str = "epic_token.dat";
const PLAIN_TOKEN_FILE: &str = "epic_token.json";
const EARLY_REFRESH_MS: f64 = 60_000.0;
const UNKNOWN: f64 = 0.0;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Token {
    access_token: String,
    refresh_token: String,
    #[serde(default)]
    account_id: String,
    #[serde(default, rename = "displayName")]
    display_name: String,
    expires_at: f64,
    #[serde(default, deserialize_with = "known_or_zero")]
    refresh_expires_at: f64,
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Token(hidden)")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Account {
    #[serde(skip)]
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TokenStorage {
    Encrypted,
    MemoryOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Status {
    pub account: Option<Account>,
    pub storage: TokenStorage,
    pub error: Option<Error>,
}

#[derive(Default)]
pub(super) struct Session {
    token: Option<Token>,
    error: Option<Error>,
}

pub fn login_url() -> String {
    format!(
        "https://www.epicgames.com/id/login?redirectUrl=https%3A%2F%2Fwww.epicgames.com%2Fid%2Fapi%2Fredirect%3FclientId%3D{CLIENT_ID}%26responseType%3Dcode"
    )
}

impl Epic {
    pub fn login(&self, pasted: &str) -> Result<Account, Error> {
        let code = login_code(pasted)
            .ok_or_else(|| Error::new(Code::EpicLoginFailed, "", "no code in the text"))?;
        let mut session = self.session();
        let request = self.token_request(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("token_type", "eg1"),
        ]);
        let reply = self.http.send(&request)?;
        if matches!(reply.status, 400 | 401) {
            let detail = reply.refused().detail;
            return Err(Error::new(Code::EpicLoginFailed, "", detail));
        }
        let token = new_token(&reply.json()?, None)
            .ok_or_else(|| reply.unexpected("token fields are missing"))?;
        library::forget(&self.store);
        let account = token.account();
        self.keep(&mut session, token);
        Ok(account)
    }

    pub fn status(&self) -> Status {
        let session = self.session();
        Status {
            account: session.token.as_ref().map(Token::account),
            storage: if cfg!(windows) && session.error.is_none() {
                TokenStorage::Encrypted
            } else {
                TokenStorage::MemoryOnly
            },
            error: session.error.clone(),
        }
    }

    pub fn verify(&self, control: &Control) -> Result<Account, Error> {
        let url = format!("{}/account/api/oauth/verify", self.endpoints.account);
        self.authorized(Request::get("verify", url), control)?
            .json()?;
        self.status().account.ok_or_else(signed_out)
    }

    pub fn logout(&self) -> Result<bool, Error> {
        let token = {
            let mut session = self.session();
            for name in [TOKEN_FILE, PLAIN_TOKEN_FILE] {
                remove(&self.store.dir().join(name))?;
            }
            session.error = None;
            session.token.take()
        };
        library::forget(&self.store);
        let Some(token) = token.filter(|token| plain_token(&token.access_token)) else {
            return Ok(false);
        };
        let url = format!(
            "{}/account/api/oauth/sessions/kill/{}",
            self.endpoints.account, token.access_token
        );
        let request = Request {
            method: "DELETE",
            authorization: Some(bearer(&token.access_token)),
            ..Request::get("logout", url)
        };
        let reply = self.http.send(&request);
        Ok(reply.is_ok_and(|reply| matches!(reply.status, 200..=299)))
    }

    pub(super) fn authorized(
        &self,
        mut request: Request,
        control: &Control,
    ) -> Result<Reply, Error> {
        control.check()?;
        let access = self.access(None)?;
        request.authorization = Some(bearer(&access));
        let reply = self.http.call(&request, control)?;
        if reply.status != 401 {
            return Ok(reply);
        }
        request.authorization = Some(bearer(&self.access(Some(&access))?));
        self.http.call(&request, control)
    }

    pub(super) fn account_id(&self) -> Result<String, Error> {
        let session = self.session();
        let token = session.token.as_ref().ok_or_else(signed_out)?;
        Ok(token.account_id.clone())
    }

    pub(super) fn load_session(&self) {
        let (token, error) = match load(self.store.dir()) {
            Ok(token) => (token, None),
            Err(failed) => (failed.0, Some(failed.1)),
        };
        *self.session() = Session { token, error };
    }

    fn access(&self, rejected: Option<&str>) -> Result<String, Error> {
        let mut session = self.session();
        let token = session.token.clone().ok_or_else(signed_out)?;
        let now = now_ms();
        let usable = token.expires_at - EARLY_REFRESH_MS > now;
        if usable && rejected != Some(&token.access_token) {
            return Ok(token.access_token);
        }
        let refresh_ends = token.refresh_expires_at;
        let renewed = if refresh_ends == UNKNOWN || refresh_ends > now {
            let reply = self.http.send(&self.token_request(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &token.refresh_token),
                ("token_type", "eg1"),
            ]))?;
            if matches!(reply.status, 400 | 401) {
                None
            } else {
                let renewed = new_token(&reply.json()?, Some(&token));
                Some(renewed.ok_or_else(|| reply.unexpected("token fields are missing"))?)
            }
        } else {
            None
        };
        match renewed {
            Some(token) => {
                let access = token.access_token.clone();
                self.keep(&mut session, token);
                Ok(access)
            }
            None => {
                session.token = None;
                let _ = remove(&self.store.dir().join(TOKEN_FILE));
                Err(signed_out())
            }
        }
    }

    fn token_request(&self, fields: &[(&str, &str)]) -> Request {
        let url = format!("{}/account/api/oauth/token", self.endpoints.account);
        let client = STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"));
        Request {
            authorization: Some(format!("Basic {client}")),
            ..Request::post("token", url, fields)
        }
    }

    fn keep(&self, session: &mut Session, token: Token) {
        session.error = save(self.store.dir(), &token).err();
        session.token = Some(token);
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Token {
    fn account(&self) -> Account {
        Account {
            id: self.account_id.clone(),
            name: self.display_name.clone(),
        }
    }
}

fn signed_out() -> Error {
    Error::new(Code::EpicSignedOut, "", "not signed in")
}

fn bearer(token: &str) -> String {
    format!("bearer {token}")
}

fn plain_token(token: &str) -> bool {
    token
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

fn login_code(pasted: &str) -> Option<String> {
    let text = pasted.trim().trim_matches('"');
    let code = if let Some((_, rest)) = text.split_once("\"authorizationCode\"") {
        rest.trim_start()
            .strip_prefix(':')?
            .trim_start()
            .strip_prefix('"')?
            .split('"')
            .next()?
    } else if let Some((_, rest)) = text.split_once("code=") {
        rest.split(['&', '"', '#']).next()?
    } else {
        text
    };
    let valid =
        (16..=256).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric());
    valid.then(|| code.to_string())
}

fn new_token(reply: &Value, old: Option<&Token>) -> Option<Token> {
    let text = |name: &str| {
        reply[name]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let now = now_ms();
    Some(Token {
        access_token: text("access_token")?,
        refresh_token: text("refresh_token")?,
        account_id: text("account_id").or_else(|| Some(old?.account_id.clone()))?,
        display_name: text("displayName")
            .or_else(|| Some(old?.display_name.clone()))
            .unwrap_or_default(),
        expires_at: now + reply["expires_in"].as_f64()? * 1000.0,
        refresh_expires_at: reply["refresh_expires"]
            .as_f64()
            .map_or(UNKNOWN, |seconds| now + seconds * 1000.0),
    })
}

fn known_or_zero<'de, D: Deserializer<'de>>(value: D) -> Result<f64, D::Error> {
    Ok(Option::deserialize(value)?.unwrap_or(UNKNOWN))
}

pub(super) fn now_ms() -> f64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.unwrap_or_default().as_millis() as f64
}

fn remove(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::new(Code::EpicToken, path, error))
        }
        _ => Ok(()),
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, Error> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::new(Code::EpicToken, path, error)),
    }
}

fn parse(path: &Path, bytes: &[u8]) -> Result<Token, Error> {
    serde_json::from_slice(bytes)
        .map_err(|_| Error::new(Code::EpicToken, path, "unexpected token file"))
}

fn load_encrypted(dir: &Path) -> Result<Option<Token>, Error> {
    let path = dir.join(TOKEN_FILE);
    let Some(bytes) = read(&path)? else {
        return Ok(None);
    };
    let plain = unprotect(&bytes).map_err(|error| Error::new(Code::EpicToken, &path, error))?;
    parse(&path, &plain).map(Some)
}

fn load(dir: &Path) -> Result<Option<Token>, Box<(Option<Token>, Error)>> {
    let encrypted = load_encrypted(dir);
    let path = dir.join(PLAIN_TOKEN_FILE);
    let plain = read(&path).and_then(|bytes| bytes.map(|bytes| parse(&path, &bytes)).transpose());
    let (token, migrate) = match (encrypted, plain) {
        (Ok(Some(kept)), Ok(Some(plain)))
            if kept.refresh_expires_at >= plain.refresh_expires_at =>
        {
            (kept, true)
        }
        (_, Ok(Some(plain))) => (plain, true),
        (Ok(Some(kept)), _) => (kept, false),
        (Ok(None), Ok(None)) => return Ok(None),
        (Err(error), _) | (_, Err(error)) => return Err(Box::new((None, error))),
    };
    if migrate && cfg!(windows) {
        let moved = save(dir, &token).and_then(|()| remove(&path));
        if let Err(error) = moved {
            return Err(Box::new((Some(token), error)));
        }
    }
    Ok(Some(token))
}

fn save(dir: &Path, token: &Token) -> Result<(), Error> {
    if !cfg!(windows) {
        return Ok(());
    }
    let path = dir.join(TOKEN_FILE);
    let failed = |error: io::Error| Error::new(Code::EpicToken, &path, error);
    let plain = serde_json::to_vec(token).map_err(|_| failed(ErrorKind::InvalidData.into()))?;
    fs::create_dir_all(dir).map_err(failed)?;
    files::overwrite(&path, &protect(&plain).map_err(failed)?).map_err(failed)?;
    if load_encrypted(dir)?.as_ref() != Some(token) {
        return Err(failed(io::Error::other(
            "stored token could not be read back",
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn protect(_: &[u8]) -> io::Result<Vec<u8>> {
    Err(ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
fn unprotect(_: &[u8]) -> io::Result<Vec<u8>> {
    Err(ErrorKind::Unsupported.into())
}

#[cfg(windows)]
fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
    data_protection(data, true)
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
    data_protection(data, false)
}

#[cfg(windows)]
fn data_protection(data: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(io::Error::other)?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    unsafe {
        if encrypt {
            let name = windows_core::PCWSTR::null();
            CryptProtectData(&input, name, None, None, None, flags, &mut output)?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, flags, &mut output)?;
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "0123456789abcdef0123456789abcdef";

    fn token(access: &str, expires: f64) -> Token {
        Token {
            access_token: access.into(),
            refresh_token: "secret-refresh".into(),
            account_id: "id".into(),
            display_name: "Ada".into(),
            expires_at: 1.0,
            refresh_expires_at: expires,
        }
    }

    #[test]
    fn finds_the_login_code() {
        let page = format!(
            r#"{{"redirectUrl":"https://localhost/launcher/authorized?code=zz","authorizationCode" : "{CODE}","sid":null}}"#
        );
        for text in [
            CODE,
            &format!("  {CODE}\r\n"),
            &format!("\"{CODE}\""),
            &page,
            &page[40..],
            &format!("https://localhost/launcher/authorized?code={CODE}&x=1"),
        ] {
            assert_eq!(login_code(text).as_deref(), Some(CODE), "{text}");
        }
        for text in [
            "",
            "short",
            r#"{"redirectUrl":"https://x/?code=0123456789abcdef0123","authorizationCode":null}"#,
            "0123456789abcdef&grant_type=x",
        ] {
            assert_eq!(login_code(text), None, "{text}");
        }
    }

    #[test]
    fn hides_tokens_in_debug_output() {
        assert!(!format!("{:?}", token("secret-access", 1.0)).contains("secret"));
    }

    #[test]
    fn reads_the_reply_epic_sends() {
        let mut reply = serde_json::json!({
            "access_token": "a",
            "expires_in": 7200,
            "expires_at": "2026-12-17T20:00:00.000Z",
            "token_type": "bearer",
            "refresh_token": "r",
            "refresh_expires": 28800,
            "refresh_expires_at": "2026-12-18T02:00:00.000Z",
            "account_id": "id",
            "displayName": "Ada",
        });
        let token = new_token(&reply, None).unwrap();
        assert_eq!(token.refresh_expires_at - token.expires_at, 21_600_000.0);
        reply.as_object_mut().unwrap().remove("refresh_expires");
        assert_eq!(new_token(&reply, None).unwrap().refresh_expires_at, UNKNOWN);
    }

    #[test]
    fn reads_the_token_file_of_the_old_app() {
        let file = r#"{"access_token":"a","refresh_token":"r","account_id":"id","displayName":"Ada","expires_at":1,"refresh_expires_at":null}"#;
        let token = parse(Path::new("x"), file.as_bytes()).unwrap();
        assert_eq!(token.refresh_expires_at, UNKNOWN);
    }

    #[cfg(windows)]
    #[test]
    fn migrates_the_plain_token_once() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join(PLAIN_TOKEN_FILE);
        let encrypted = dir.path().join(TOKEN_FILE);
        let write = |token: &Token| fs::write(&plain, serde_json::to_vec(token).unwrap()).unwrap();

        let first = token("secret-access", 10.0);
        write(&first);
        assert_eq!(load(dir.path()).unwrap().as_ref(), Some(&first));
        assert!(!plain.exists());
        let bytes = fs::read(&encrypted).unwrap();
        assert!(!bytes.windows(6).any(|part| part == b"secret"));
        assert_eq!(load(dir.path()).unwrap(), Some(first));

        let newer = token("newer", 20.0);
        write(&newer);
        assert_eq!(load(dir.path()).unwrap().as_ref(), Some(&newer));
        write(&token("older", 5.0));
        assert_eq!(load(dir.path()).unwrap(), Some(newer));
        assert!(!plain.exists());

        fs::write(&encrypted, "broken").unwrap();
        fs::write(
            &plain,
            r#"{"access_token":"secret-x","expires_at":"secret-y"}"#,
        )
        .unwrap();
        let (kept, error) = *load(dir.path()).unwrap_err();
        assert!(kept.is_none() && !error.to_string().contains("secret"));
        assert!(plain.exists());

        fs::remove_file(&encrypted).unwrap();
        fs::create_dir(&encrypted).unwrap();
        write(&token("a", 1.0));
        let (kept, error) = *load(dir.path()).unwrap_err();
        assert!(kept.is_some() && plain.exists());
        assert_eq!(error.code, Code::EpicToken);
    }
}
