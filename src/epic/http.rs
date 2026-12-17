use crate::{Code, Error, jobs::Control};
use serde_json::Value;
use std::{
    fmt::Write,
    io::Read,
    sync::mpsc::{RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};
use ureq::{
    Agent,
    http::{Request as HttpRequest, Response, Uri},
};

pub struct Allowed {
    pub domains: &'static [&'static str],
    pub hosts: &'static [&'static str],
}

pub const EPIC: Allowed = Allowed {
    domains: &[
        "epicgames.com",
        "fab.com",
        "epicgamescdn.com",
        "unrealengine.com",
    ],
    hosts: &[
        "epicgames-download1.akamaized.net",
        "egdownload.fastly-edge.com",
    ],
};
const REPLY_LIMIT: u64 = 64 << 20;
const REDIRECTS: usize = 3;
const API_ATTEMPTS: u32 = 3;
pub(super) const POLL: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub struct Http {
    allowed: &'static Allowed,
    agent: Agent,
    local: Option<String>,
    delay: Duration,
}

#[derive(Clone)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub label: &'static str,
    pub authorization: Option<String>,
    pub form: Option<String>,
}

impl Request {
    pub fn get(label: &'static str, url: String) -> Self {
        Self {
            method: "GET",
            url,
            label,
            authorization: None,
            form: None,
        }
    }

    pub fn post(label: &'static str, url: String, fields: &[(&str, &str)]) -> Self {
        Self {
            method: "POST",
            form: Some(query(fields)),
            ..Self::get(label, url)
        }
    }
}

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    host: String,
    label: &'static str,
    location: Option<String>,
    retry_after: Option<u64>,
}

impl Reply {
    pub fn json(&self) -> Result<Value, Error> {
        if self.status != 200 {
            return Err(self.refused());
        }
        serde_json::from_slice(&self.body).map_err(|_| self.unexpected("not JSON"))
    }

    pub fn unexpected(&self, detail: &str) -> Error {
        let detail = format!("{}: unexpected reply, {detail}", self.label);
        Error::new(Code::EpicRefused, &self.host, detail)
    }

    pub fn refused(&self) -> Error {
        let reply: Value = serde_json::from_slice(&self.body).unwrap_or_default();
        let code = reply["errorCode"]
            .as_str()
            .filter(|code| {
                code.starts_with("errors.com.epicgames.")
                    && code.len() < 120
                    && code
                        .bytes()
                        .all(|byte| byte.is_ascii_alphabetic() || b"._-".contains(&byte))
            })
            .unwrap_or_default();
        let detail = format!("{}: HTTP {} {code}", self.label, self.status);
        Error::new(Code::EpicRefused, &self.host, detail.trim_end())
    }

    fn transient(&self) -> bool {
        self.status == 429 || self.status >= 500
    }
}

impl Http {
    pub fn new(allowed: &'static Allowed, local: Option<String>) -> Self {
        let agent = Agent::config_builder()
            .https_only(local.is_none())
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(concat!("UnrealHub/", env!("CARGO_PKG_VERSION")))
            .max_idle_connections(32)
            .max_idle_connections_per_host(16)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .new_agent();
        let delay = Duration::from_millis(if local.is_some() { 5 } else { 500 });
        Self {
            allowed,
            agent,
            local,
            delay,
        }
    }

    pub fn send(&self, request: &Request) -> Result<Reply, Error> {
        self.exchange(request, REPLY_LIMIT)
    }

    pub fn call(&self, request: &Request, control: &Control) -> Result<Reply, Error> {
        let mut attempt = 0;
        loop {
            let (http, sent) = (self.clone(), request.clone());
            let result = detached(control, move || http.send(&sent));
            attempt += 1;
            let wait = match &result {
                Ok(reply) if reply.transient() => reply.retry_after,
                Err(error) if error.code == Code::NetworkFailed => None,
                _ => return result,
            };
            if attempt == API_ATTEMPTS {
                return result;
            }
            match wait {
                Some(seconds) => pause(Duration::from_secs(seconds.min(30)), control)?,
                None => self.back_off(attempt, control)?,
            }
        }
    }

    pub fn download(
        &self,
        label: &'static str,
        url: &str,
        limit: u64,
    ) -> Result<Vec<u8>, (u16, Error)> {
        let mut request = Request::get(label, url.to_string());
        for _ in 0..=REDIRECTS {
            let reply = self.exchange(&request, limit).map_err(|error| (0, error))?;
            match (reply.status, &reply.location) {
                (200, _) => return Ok(reply.body),
                (301 | 302 | 303 | 307 | 308, Some(location)) => {
                    request.url = match location.strip_prefix('/') {
                        Some(path) if !path.starts_with('/') => {
                            format!("{}/{path}", origin(&request.url))
                        }
                        _ => location.clone(),
                    };
                }
                _ => return Err((reply.status, reply.refused())),
            }
        }
        let detail = format!("{label}: too many redirects");
        Err((0, Error::new(Code::EpicRefused, "", detail)))
    }

    pub fn back_off(&self, attempt: u32, control: &Control) -> Result<(), Error> {
        pause(self.delay * 2u32.pow(attempt.min(6)), control)
    }

    fn exchange(&self, request: &Request, limit: u64) -> Result<Reply, Error> {
        let host = self.allowed(&request.url)?;
        let failed = |error: ureq::Error| {
            let detail = format!("{}: {}", request.label, describe(&error));
            Error::new(Code::NetworkFailed, &host, detail)
        };
        let mut response = self.run(request).map_err(failed)?;
        let header = |name: &str| {
            let value = response.headers().get(name)?;
            Some(value.to_str().ok()?.to_string())
        };
        let location = header("location");
        let retry_after = header("retry-after").and_then(|value| value.parse().ok());
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(limit + 1)
            .read_to_end(&mut body)
            .map_err(|error| failed(error.into()))?;
        let reply = Reply {
            status: response.status().as_u16(),
            body,
            host: host.clone(),
            label: request.label,
            location,
            retry_after,
        };
        if reply.body.len() as u64 > limit {
            return Err(reply.unexpected("too large"));
        }
        Ok(reply)
    }

    fn run(&self, request: &Request) -> Result<Response<ureq::Body>, ureq::Error> {
        let mut builder = HttpRequest::builder()
            .method(request.method)
            .uri(&request.url);
        if let Some(value) = &request.authorization {
            builder = builder.header("authorization", value);
        }
        match &request.form {
            Some(form) => {
                let kind = "application/x-www-form-urlencoded";
                self.agent
                    .run(builder.header("content-type", kind).body(form.as_str())?)
            }
            None => self.agent.run(builder.body(())?),
        }
    }

    pub fn allowed(&self, url: &str) -> Result<String, Error> {
        let refuse = |host: &str| Error::new(Code::HostRefused, host, "address is not allowed");
        let uri: Uri = url.parse().map_err(|_| refuse(""))?;
        let host = uri.host().unwrap_or_default().to_ascii_lowercase();
        let allowed = match &self.local {
            Some(base) => origin(url) == base,
            None => {
                let authority = uri.authority().map_or("", |authority| authority.as_str());
                let inside = self.allowed.domains.iter().any(|domain| {
                    host.strip_suffix(domain)
                        .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
                });
                uri.scheme_str() == Some("https")
                    && !authority.contains('@')
                    && uri.port_u16().is_none_or(|port| port == 443)
                    && (inside || self.allowed.hosts.contains(&&*host))
            }
        };
        if allowed {
            Ok(host)
        } else {
            Err(refuse(&host))
        }
    }
}

fn origin(url: &str) -> &str {
    let start = url.find("://").map_or(0, |index| index + 3);
    let end = url[start..]
        .find(['/', '?', '#', '\\'])
        .map_or(url.len(), |index| start + index);
    &url[..end]
}

fn describe(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Io(error) => format!("connection error ({:?})", error.kind()),
        ureq::Error::Timeout(_) => "timeout".into(),
        ureq::Error::HostNotFound => "host not found".into(),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "TLS error".into(),
        _ => "request failed".into(),
    }
}

pub fn detached<T: Send + 'static>(
    control: &Control,
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let (sender, receiver) = channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    loop {
        control.check()?;
        match receiver.recv_timeout(POLL) {
            Ok(result) => return result,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(Error::new(Code::JobFailed, "", "request thread stopped"));
            }
        }
    }
}

fn pause(time: Duration, control: &Control) -> Result<(), Error> {
    let end = Instant::now() + time;
    loop {
        control.check()?;
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        thread::sleep(left.min(POLL));
    }
}

pub(super) fn query(fields: &[(&str, &str)]) -> String {
    let parts: Vec<_> = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
    parts.join("&")
}

fn encode(text: &str) -> String {
    let mut output = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            output.push(byte.into());
        } else {
            let _ = write!(output, "%{byte:02X}");
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_epic_addresses() {
        let http = Http::new(&EPIC, None);
        for url in [
            "https://www.fab.com/e/x",
            "https://fab.com/",
            "https://download.epicgames.com/a?b=c",
            "https://cloudflare.epicgamescdn.com:443/a",
            "https://epicgames-download1.akamaized.net/a",
        ] {
            assert!(http.allowed(url).is_ok(), "{url}");
        }
        for url in [
            "http://www.fab.com/",
            "https://evilfab.com/",
            "https://fab.com.evil.net/",
            "https://fab.com@evil.net/",
            "https://evil.net/?https://fab.com",
            "https://evil.net\\.fab.com/",
            "https://x.akamaized.net/",
            "https://www.fab.com:8443/",
            "https://127.0.0.1/",
            "file:///c:/x",
            "//fab.com/x",
            "",
        ] {
            let error = http.allowed(url).unwrap_err();
            assert_eq!(error.code, Code::HostRefused, "{url}");
        }
        let local = Http::new(&EPIC, Some("http://127.0.0.1:81".into()));
        assert!(local.allowed("http://127.0.0.1:81/a").is_ok());
        assert!(local.allowed("http://127.0.0.1:812/a").is_err());
        assert!(local.allowed("https://www.fab.com/").is_err());
    }

    #[test]
    fn encodes_form_values() {
        let fields = [("a", "x y&=ğ"), ("b", "1.2")];
        assert_eq!(query(&fields), "a=x%20y%26%3D%C4%9F&b=1.2");
    }

    #[test]
    #[ignore = "contacts Epic and Fab without an account"]
    fn public_addresses_answer() {
        let http = Http::new(&EPIC, None);
        let url = "https://www.fab.com/i/listings/search?count=1";
        let reply = http.send(&Request::get("search", url.into())).unwrap();
        assert!(reply.json().unwrap()["results"].is_array());
        let url = "https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/verify";
        let reply = http.send(&Request::get("verify", url.into())).unwrap();
        assert_eq!(reply.status, 401);
    }
}
