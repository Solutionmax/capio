//! Mirrors CapioCore/Amfora.swift: upload, share with an end date, alias, delete. OWNER: data agent (A).
//! Every call blocks; run them on a background thread.
use crate::core::history::{CaptureKind, LINK_LIFETIME_SECS};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value, json};
use std::io::Read;
use std::path::Path;
use std::time::Duration;
use ureq::http::Uri;

/// Where uploads go: an Amfora installation and a full access API key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// "https://files.example.net" or "http://192.168.1.20:5487": scheme and host, no path.
    pub base: String,
    pub key: String,
}

impl Config {
    /// Accepts "share.example.net", "https://share.example.net/" and the like. Only https, except on a LAN address.
    pub fn new(address: &str, key: &str) -> Option<Config> {
        let trimmed = address.trim();
        let key = key.trim();
        if trimmed.is_empty() || key.is_empty() || key.contains(['\n', '\r']) {
            return None;
        }
        let with_scheme = if trimmed.contains("://") { trimmed.to_string() } else { format!("https://{trimmed}") };
        let uri: Uri = with_scheme.parse().ok()?;
        let host = uri.host().filter(|h| !h.is_empty())?;
        let scheme = uri.scheme_str()?;
        if !(scheme == "https" || (scheme == "http" && is_local(host))) {
            return None;
        }
        let port = uri.port_u16().map(|p| format!(":{p}")).unwrap_or_default();
        Some(Config { base: format!("{scheme}://{host}{port}"), key: key.to_string() })
    }

    pub fn is_local(&self) -> bool {
        url_host(&self.base).is_some_and(|h| is_local(&h))
    }
}

/// localhost, *.local, or a private IPv4 literal (10/8, 127/8, 172.16/12, 192.168/16). Names are never "local".
pub fn is_local(host: &str) -> bool {
    if host == "localhost" || host.ends_with(".local") {
        return true;
    }
    let parts: Vec<&str> = host.split('.').collect();
    let octets: Vec<u32> = parts
        .iter()
        .filter(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()))
        .filter_map(|p| p.parse().ok())
        .collect();
    if parts.len() != 4 || octets.len() != 4 || octets.iter().any(|o| *o > 255) {
        return false;
    }
    match (octets[0], octets[1]) {
        (10, _) | (127, _) | (192, 168) => true,
        (172, b) => (16..=31).contains(&b),
        _ => false,
    }
}

/// The host of an address, lower case; None when it is not a full address.
pub fn url_host(url: &str) -> Option<String> {
    let uri: Uri = url.trim().parse().ok()?;
    uri.scheme_str()?;
    uri.host().filter(|h| !h.is_empty()).map(str::to_ascii_lowercase)
}

/// "https://host:port" of an address, for the same origin check on redirects.
fn origin(url: &str) -> Option<String> {
    let uri: Uri = url.parse().ok()?;
    let port = uri.port_u16().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{}{}", uri.scheme_str()?, uri.host()?.to_ascii_lowercase(), port))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmforaError {
    pub status: u16,
    pub message: String,
}

impl AmforaError {
    fn local(message: impl Into<String>) -> Self {
        AmforaError { status: 0, message: message.into() }
    }
}

impl std::fmt::Display for AmforaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.status > 0 { write!(f, "Amfora answered {}: {}", self.status, self.message) } else { f.write_str(&self.message) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    pub file_id: String,
    pub share_id: String,
    pub link: String,
}

/// One API call, kept as plain data so the tests can check it without a server.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiRequest {
    pub method: &'static str,
    pub url: String,
    pub body: Option<Value>,
}

fn request(cfg: &Config, method: &'static str, path: &str, query: &[(&str, String)], body: Option<Value>) -> ApiRequest {
    let mut url = format!("{}/api/v1{}", cfg.base.trim_end_matches('/'), path);
    if !query.is_empty() {
        let pairs: Vec<String> = query.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect();
        url = format!("{url}?{}", pairs.join("&"));
    }
    ApiRequest { method, url, body }
}

/// Percent encoding for a query value or a path segment.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn me(cfg: &Config) -> ApiRequest {
    request(cfg, "GET", "/auth/me", &[], None)
}

/// The object key gets a random stem: file names with spaces stay out of storage URLs. The size lets
/// Amfora 2.4.1 and later reserve only what the file needs.
pub fn presign(cfg: &Config, stem: &str, ext: &str, size: u64) -> ApiRequest {
    let query = [("filename", stem.to_string()), ("extension", ext.to_string()), ("size", size.to_string())];
    request(cfg, "GET", "/files/presigned-url", &query, None)
}

pub fn register(cfg: &Config, name: &str, ext: &str, size: u64, object_name: &str) -> ApiRequest {
    let body = json!({"name": name, "extension": ext, "size": size, "objectName": object_name});
    request(cfg, "POST", "/files", &[], Some(body))
}

pub fn share(cfg: &Config, file_id: &str, name: &str, expiration: Option<DateTime<Utc>>) -> ApiRequest {
    let mut body = Map::new();
    body.insert("name".into(), json!(name));
    body.insert("files".into(), json!([file_id]));
    if let Some(end) = expiration {
        body.insert("expiration".into(), json!(end.to_rfc3339_opts(SecondsFormat::Secs, true)));
    }
    request(cfg, "POST", "/shares", &[], Some(Value::Object(body)))
}

/// Every share ends after a week, so a link dies on Amfora even when this computer is off.
pub fn share_end(now: DateTime<Utc>) -> DateTime<Utc> {
    now + chrono::Duration::seconds(LINK_LIFETIME_SECS)
}

pub fn alias(cfg: &Config, share_id: &str, alias: &str) -> ApiRequest {
    request(cfg, "POST", &format!("/shares/{}/alias", encode(share_id)), &[], Some(json!({"alias": alias})))
}

pub fn delete_share(cfg: &Config, id: &str) -> ApiRequest {
    request(cfg, "DELETE", &format!("/shares/{}", encode(id)), &[], None)
}

pub fn delete_file(cfg: &Config, id: &str) -> ApiRequest {
    request(cfg, "DELETE", &format!("/files/{}", encode(id)), &[], None)
}

/// With the viewer next to Amfora every capture opens at `/v/<alias>`. Without it, pictures link straight
/// to the file so chats show them inline, and a video links to its share page.
pub fn link(cfg: &Config, kind: CaptureKind, file_id: &str, alias: &str, viewer: bool) -> String {
    let host = cfg.base.trim_end_matches('/');
    if viewer {
        return format!("{host}/v/{alias}");
    }
    if kind == CaptureKind::Screencast { format!("{host}/s/{alias}") } else { format!("{host}/e/{file_id}") }
}

/// Random letters and digits without look alikes (no l, o, 0, 1).
pub fn token(length: usize) -> String {
    const CHARS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    random_bytes(length).iter().map(|b| CHARS[(*b as usize) % CHARS.len()] as char).collect()
}

fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf));
    if read.is_err() {
        // No /dev/urandom (never on Ubuntu): the random part of fresh UUIDs, skipping their fixed version bits.
        let pool: Vec<u8> = (0..n).map(|i| uuid::Uuid::new_v4().as_bytes()[i % 6]).collect();
        buf.copy_from_slice(&pool);
    }
    buf
}

/// The text of an error answer: Amfora sends {"error": ...} or {"message": ...}.
pub fn message(data: &[u8]) -> String {
    if let Ok(Value::Object(obj)) = serde_json::from_slice::<Value>(data) {
        for k in ["error", "message"] {
            if let Some(s) = obj.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                return s.to_string();
            }
        }
    }
    let text = String::from_utf8_lossy(&data[..data.len().min(200)]).trim().to_string();
    if text.is_empty() { "no details".into() } else { text }
}

/// The Content-Type Amfora stores with an upload.
pub fn mime(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

const API_TIMEOUT: Duration = Duration::from_secs(30);
const PUT_TIMEOUT: Duration = Duration::from_secs(600);
const MAX_ANSWER: u64 = 4_000_000;
const MAX_HOPS: usize = 5;

/// Upload, share, delete. One per upload is fine; it holds no state beyond the config.
pub struct Client {
    pub cfg: Config,
    agent: ureq::Agent,
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0) // redirects are followed by hand, only to the same origin
        .timeout_global(Some(timeout))
        .user_agent(format!("Capio/{} (Linux)", crate::VERSION))
        .build()
        .new_agent()
}

/// A long video may take more than ten minutes on a slow line: only a stall ends the upload.
fn upload_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(API_TIMEOUT))
        .timeout_per_write(Some(PUT_TIMEOUT))
        .timeout_recv_response(Some(PUT_TIMEOUT))
        .user_agent(format!("Capio/{} (Linux)", crate::VERSION))
        .build()
        .new_agent()
}

impl Client {
    pub fn new(cfg: Config) -> Self {
        Client { cfg, agent: agent(API_TIMEOUT) }
    }

    /// The account behind the key, to show in Settings.
    pub fn who_am_i(&self) -> Result<String, AmforaError> {
        let obj = self.json(&me(&self.cfg))?;
        let user = obj.get("user").filter(|u| u.is_object()).unwrap_or(&obj);
        let name = ["username", "email"].iter().find_map(|k| user.get(*k).and_then(Value::as_str));
        Ok(name.unwrap_or("your account").to_string())
    }

    pub fn upload(&self, file: &Path, kind: CaptureKind, viewer_links: bool, progress: &dyn Fn(f64)) -> Result<Upload, AmforaError> {
        let ext = file
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .unwrap_or_else(|| kind.extension().to_string());
        let size = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        let presigned = self.json(&presign(&self.cfg, &token(12), &ext, size))?;
        let (Some(put_url), Some(object_name)) =
            (presigned.get("url").and_then(Value::as_str), presigned.get("objectName").and_then(Value::as_str))
        else {
            return Err(AmforaError::local("Amfora gave no upload address."));
        };
        if !self.upload_address_allowed(put_url) {
            return Err(AmforaError::local("Amfora gave an upload address without https; nothing was sent."));
        }
        self.put(put_url, file, &ext, size, progress)?;

        let reg = register(&self.cfg, &file_name(file), &ext, size, object_name);
        let registered = self.retrying(3, |e| e.status == 503, || self.json(&reg))?;
        let file_id = registered
            .pointer("/file/id")
            .and_then(Value::as_str)
            .ok_or_else(|| AmforaError::local("Amfora did not return the new file."))?
            .to_string();
        let mut share_id = None;
        let link = self.publish(file, kind, viewer_links, &file_id, &mut share_id).inspect_err(|_| {
            // Capio remembers no link that failed, so nobody would ever clean this up.
            if let Err(e) = self.delete_upload(Some(&file_id), share_id.as_deref()) {
                eprintln!("capio: what was uploaded stays on Amfora: {}", e.message);
            }
        })?;
        Ok(Upload { file_id, share_id: share_id.unwrap_or_default(), link })
    }

    /// The link of an uploaded file. `share_id` is filled as soon as there is a share, also when the link fails after it.
    fn publish(&self, file: &Path, kind: CaptureKind, viewer_links: bool, file_id: &str, share_id: &mut Option<String>) -> Result<String, AmforaError> {
        let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let shared = self.create_share(file_id, &stem)?;
        let id = shared
            .pointer("/share/id")
            .and_then(Value::as_str)
            .ok_or_else(|| AmforaError::local("Amfora did not return the new share."))?
            .to_string();
        let name = token(10);
        *share_id = Some(id.clone());
        self.json(&alias(&self.cfg, &id, &name))?;
        Ok(link(&self.cfg, kind, file_id, &name, viewer_links))
    }

    /// Removes the share first (the link dies at once), then moves the file to Amfora's trash.
    pub fn delete_upload(&self, file_id: Option<&str>, share_id: Option<&str>) -> Result<(), AmforaError> {
        if let Some(id) = share_id {
            ignoring_not_found(self.json(&delete_share(&self.cfg, id)))?;
        }
        if let Some(id) = file_id {
            ignoring_not_found(self.json(&delete_file(&self.cfg, id)))?;
        }
        Ok(())
    }

    fn upload_address_allowed(&self, url: &str) -> bool {
        let Ok(uri) = url.parse::<Uri>() else { return false };
        match uri.scheme_str() {
            Some("https") => uri.host().is_some(),
            Some("http") => self.cfg.is_local() || uri.host().is_some_and(is_local),
            _ => false,
        }
    }

    /// The file to storage, with progress. No API key goes along: the address carries its own signature.
    fn put(&self, url: &str, file: &Path, ext: &str, size: u64, progress: &dyn Fn(f64)) -> Result<(), AmforaError> {
        let f = std::fs::File::open(file).map_err(|e| AmforaError::local(format!("Could not read the capture: {e}.")))?;
        let mut reader = ProgressReader { inner: f, sent: 0, total: size, percent: -1, report: progress };
        let answer = upload_agent()
            .put(url)
            .header("Content-Type", mime(ext))
            .header("Content-Length", size.to_string())
            .send(ureq::SendBody::from_reader(&mut reader))
            .map_err(network)?;
        let status = answer.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(AmforaError { status, message: "storage refused the upload".into() });
        }
        Ok(())
    }

    /// A file still being checked by the virus scan cannot be shared yet. The share ends after a week.
    fn create_share(&self, file_id: &str, name: &str) -> Result<Value, AmforaError> {
        let req = share(&self.cfg, file_id, name, Some(share_end(Utc::now())));
        for attempt in 0..12 {
            match self.json(&req) {
                Err(e) if e.status == 400 && e.message.to_lowercase().contains("being checked") && attempt < 11 => {
                    std::thread::sleep(Duration::from_millis(1_500));
                }
                other => return other,
            }
        }
        Err(AmforaError::local("Amfora kept the file in the virus check; try sharing it later."))
    }

    fn retrying(&self, times: usize, retry: impl Fn(&AmforaError) -> bool, op: impl Fn() -> Result<Value, AmforaError>) -> Result<Value, AmforaError> {
        for _ in 1..times {
            match op() {
                Err(e) if retry(&e) => std::thread::sleep(Duration::from_secs(1)),
                other => return other,
            }
        }
        op()
    }

    /// One API call with the key, following redirects only within the same origin, so the key never leaves it.
    fn json(&self, req: &ApiRequest) -> Result<Value, AmforaError> {
        let start = origin(&req.url).ok_or_else(|| AmforaError::local("The Amfora address is not valid."))?;
        let mut url = req.url.clone();
        let mut method = req.method;
        let mut body = req.body.clone();
        for _ in 0..MAX_HOPS {
            let mut answer = self.send(method, &url, body.as_ref())?;
            let status = answer.status().as_u16();
            let location = answer.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_string);
            if let (true, Some(next)) = ((300..400).contains(&status), location.and_then(|l| resolve(&url, &l))) {
                if origin(&next).as_deref() == Some(start.as_str()) {
                    if status == 303 || ((status == 301 || status == 302) && method == "POST") {
                        method = "GET";
                        body = None;
                    }
                    url = next;
                    continue;
                }
            }
            let data = answer.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map_err(network)?;
            if !(200..300).contains(&status) {
                return Err(AmforaError { status, message: message(&data) });
            }
            if data.is_empty() {
                return Ok(Value::Object(Map::new()));
            }
            return Ok(serde_json::from_slice(&data).unwrap_or(Value::Object(Map::new())));
        }
        Err(AmforaError::local("Amfora sent Capio around in circles."))
    }

    fn send(&self, method: &str, url: &str, body: Option<&Value>) -> Result<ureq::http::Response<ureq::Body>, AmforaError> {
        let auth = format!("Bearer {}", self.cfg.key);
        let result = match (method, body) {
            ("GET", _) => self.agent.get(url).header("Authorization", &auth).header("Accept", "application/json").call(),
            ("DELETE", _) => self.agent.delete(url).header("Authorization", &auth).header("Accept", "application/json").call(),
            (_, Some(b)) => self
                .agent
                .post(url)
                .header("Authorization", &auth)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .send(b.to_string()),
            (_, None) => self.agent.post(url).header("Authorization", &auth).header("Accept", "application/json").send_empty(),
        };
        result.map_err(network)
    }
}

fn file_name(file: &Path) -> String {
    file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A redirect target as a full address.
fn resolve(current: &str, location: &str) -> Option<String> {
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    let base = origin(current)?;
    Some(if location.starts_with('/') { format!("{base}{location}") } else { format!("{base}/{location}") })
}

/// Amfora answers a share that is already gone with 400 "Share not found", a file with 404.
fn ignoring_not_found(result: Result<Value, AmforaError>) -> Result<(), AmforaError> {
    match result {
        Ok(_) => Ok(()),
        Err(e) if e.status == 404 || e.message.to_lowercase().contains("not found") => Ok(()),
        Err(e) => Err(e),
    }
}

fn network(e: ureq::Error) -> AmforaError {
    let text = match &e {
        ureq::Error::Timeout(_) => "The request timed out.".to_string(),
        ureq::Error::HostNotFound => "A server with the specified hostname could not be found.".to_string(),
        ureq::Error::ConnectionFailed => "Could not connect to the server.".to_string(),
        other => format!("Could not reach Amfora: {other}."),
    };
    AmforaError::local(text)
}

/// Counts the bytes on their way out and reports whole percents.
struct ProgressReader<'a> {
    inner: std::fs::File,
    sent: u64,
    total: u64,
    percent: i64,
    report: &'a dyn Fn(f64),
}

impl Read for ProgressReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sent += n as u64;
        if self.total > 0 {
            let fraction = (self.sent as f64 / self.total as f64).min(1.0);
            let percent = (fraction * 100.0) as i64;
            if percent != self.percent {
                self.percent = percent;
                (self.report)(fraction);
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::new("files.example.net", "amf_secret").expect("config")
    }

    #[test]
    fn addresses() {
        assert_eq!(Config::new("files.example.net", "amf_x").map(|c| c.base).as_deref(), Some("https://files.example.net"));
        assert_eq!(
            Config::new("https://files.example.net/some/page?q=1", "amf_x").map(|c| c.base).as_deref(),
            Some("https://files.example.net"),
            "path and query dropped"
        );
        assert!(Config::new("http://files.example.net", "amf_x").is_none(), "plain http refused on the internet");
        assert_eq!(
            Config::new("http://192.168.1.20:5487", "amf_x").map(|c| c.base).as_deref(),
            Some("http://192.168.1.20:5487"),
            "plain http fine on the LAN, port kept"
        );
        assert!(Config::new("http://172.20.0.5", "amf_x").is_some(), "172.16/12 is LAN");
        assert!(Config::new("http://10.evil.com", "amf_x").is_none(), "a name that starts like a LAN address is not LAN");
        assert!(Config::new("http://192.168.example.org", "amf_x").is_none());
        assert!(Config::new("http://172.32.0.1", "amf_x").is_none(), "172.32 is not private");
        assert!(Config::new("files.example.net", " ").is_none(), "empty key refused");
        assert!(Config::new("files.example.net", "amf_a\nX-Evil: 1").is_none(), "key with a line break refused");
        assert!(Config::new("http://localhost:8080", "k").is_some_and(|c| c.is_local()));
    }

    #[test]
    fn requests() {
        let c = cfg();
        let pre = presign(&c, "abc123", "png", 2048);
        assert_eq!(pre.method, "GET");
        assert_eq!(pre.url, "https://files.example.net/api/v1/files/presigned-url?filename=abc123&extension=png&size=2048");
        let reg = register(&c, "Capio a.png", "png", 12, "u/1-x.png");
        let body = reg.body.clone().expect("body");
        assert!(reg.method == "POST" && body["objectName"] == "u/1-x.png" && body["size"] == 12 && body["name"] == "Capio a.png");
        let sh = share(&c, "f1", "n", None);
        let sh_body = sh.body.expect("body");
        assert!(sh_body["files"] == json!(["f1"]) && sh_body.get("expiration").is_none(), "share body without end date");
        let t0 = DateTime::from_timestamp(1_795_000_000, 0).expect("time");
        let ended = share(&c, "f1", "n", Some(share_end(t0))).body.expect("body");
        assert_eq!(ended["expiration"], "2026-11-25T11:06:40Z", "end date seven days on, in ISO 8601");
        assert_eq!(share_end(t0) - t0, chrono::Duration::seconds(7 * 86_400));
        assert_eq!(alias(&c, "s1", "ab").url, "https://files.example.net/api/v1/shares/s1/alias");
        let del = delete_file(&c, "f1");
        assert!(del.method == "DELETE" && del.body.is_none(), "delete has no body");
        assert_eq!(delete_share(&c, "s 1").url, "https://files.example.net/api/v1/shares/s%201");
        assert_eq!(me(&c).url, "https://files.example.net/api/v1/auth/me");
    }

    #[test]
    fn links_tokens_and_messages() {
        let c = cfg();
        assert_eq!(link(&c, CaptureKind::Screenshot, "f1", "al", false), "https://files.example.net/e/f1", "picture links inline");
        assert_eq!(link(&c, CaptureKind::Screenshot, "f1", "al", true), "https://files.example.net/v/al");
        assert_eq!(link(&c, CaptureKind::Screencast, "f1", "al", true), "https://files.example.net/v/al");
        assert_eq!(link(&c, CaptureKind::Screencast, "f1", "al", false), "https://files.example.net/s/al", "video links to the share");
        let tok = token(10);
        assert!(tok.len() == 10 && tok.chars().all(|ch| ch.is_ascii_alphanumeric()), "alias token is alphanumeric");
        assert_ne!(token(12), token(12));
        assert_eq!(message(br#"{"error":"Alias already in use"}"#), "Alias already in use");
        assert_eq!(message(br#"{"message":"Share not found"}"#), "Share not found");
        assert_eq!(message(b""), "no details");
        assert_eq!(mime("JPG"), "image/jpeg");
        assert_eq!(mime("png"), "image/png");
        assert_eq!(mime("mp4"), "video/mp4");
        let e = AmforaError { status: 401, message: "Invalid API key".into() };
        assert_eq!(e.to_string(), "Amfora answered 401: Invalid API key");
    }

    #[test]
    fn already_gone_counts_as_deleted() {
        let gone = AmforaError { status: 400, message: "Share not found".into() };
        assert!(ignoring_not_found(Err(gone)).is_ok());
        assert!(ignoring_not_found(Err(AmforaError { status: 404, message: "x".into() })).is_ok());
        assert!(ignoring_not_found(Err(AmforaError { status: 500, message: "x".into() })).is_err());
    }

    #[test]
    fn redirects_and_upload_addresses() {
        assert_eq!(resolve("https://a.b/api/v1/x", "/api/v1/y").as_deref(), Some("https://a.b/api/v1/y"));
        assert_eq!(origin("https://A.b:8443/x").as_deref(), Some("https://a.b:8443"));
        assert_ne!(origin("https://a.b/x"), origin("https://evil.example/x"));
        let internet = Client::new(cfg());
        assert!(internet.upload_address_allowed("https://s3.example.net/bucket/key?sig=1"));
        assert!(!internet.upload_address_allowed("http://s3.example.net/bucket/key"));
        assert!(internet.upload_address_allowed("http://192.168.1.9:9000/bucket/key"), "a LAN storage address is fine");
        let lan = Client::new(Config::new("http://192.168.1.20:5487", "k").expect("config"));
        assert!(lan.upload_address_allowed("http://minio:9000/b/k"), "an Amfora on the LAN may hand out plain http");
    }
}
