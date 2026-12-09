//! Mirrors CapioCore/Updater.swift for Ubuntu: a signed .deb from the GitHub release. OWNER: data agent (A).
//! Feed: `{"version":"0.9.1","notes":["…"],"url":"https://…/capio_0.9.1_amd64.deb","signature":"base64","size":123}`;
//! the signature is Ed25519 over the bytes of the .deb, with the same release key as the Mac build.
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The public half of the release key (the same `CapioUpdatePublicKey` as the Mac build).
const PUBLIC_KEY: &str = include_str!("update-key.txt");
pub const FEED: &str = "https://github.com/Solutionmax/capio/releases/latest/download/capio-update-linux.json";
pub const MAX_FEED: u64 = 262_144;
pub const MAX_ARCHIVE: u64 = 200_000_000;
const FOLDER_PREFIX: &str = "capio-update-";

/// The newest release as the feed describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Vec<String>,
    pub url: String,
    pub signature: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateFailure {
    NotConfigured,
    Unavailable,
    BadFeed,
    BadSignature,
    InvalidArchive,
    Stale,
    Cancelled,
    NotInstalled,
}

impl std::fmt::Display for UpdateFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            UpdateFailure::NotConfigured => "Updates are not set up for this build.",
            UpdateFailure::Unavailable => "Could not reach the update server. Try again later.",
            UpdateFailure::BadFeed => "The update feed could not be read. Try again later, or download the update from GitHub.",
            UpdateFailure::BadSignature => "The download did not pass the signature check and was thrown away.",
            UpdateFailure::InvalidArchive => "The download did not contain a valid Capio update.",
            UpdateFailure::Stale => "The downloaded update is no longer there. Check for updates again.",
            UpdateFailure::Cancelled => "The download was cancelled.",
            UpdateFailure::NotInstalled => "Ubuntu did not install the update. Capio keeps running as it was.",
        })
    }
}

/// The release key, or None when the embedded text is not one (then updates are off).
pub fn release_key() -> Option<VerifyingKey> {
    let raw = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY.trim()).ok()?;
    let bytes: [u8; 32] = raw.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

/// The feed, or `CAPIO_UPDATE_FEED` for a test feed; None when that address is not allowed.
pub fn feed_url() -> Option<String> {
    let url = std::env::var("CAPIO_UPDATE_FEED").unwrap_or_else(|_| FEED.to_string());
    allowed(&url).then_some(url)
}

/// https anywhere; plain http only inside the home network or on this computer, where the signature still protects
/// the download.
pub fn allowed(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    let Some(host) = uri.host().filter(|h| !h.is_empty()) else { return false };
    match uri.scheme_str() {
        Some("https") => true,
        Some("http") => crate::core::amfora::is_local(host),
        _ => false,
    }
}

/// Dotted comparison where a release beats its own betas, and the word of a prerelease counts before its number:
/// 0.7.0 > 0.7.0-rc.1 > 0.7.0-beta.2 > 0.7.0-beta.1 > 0.7.0-alpha.3.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (a, pre_a) = split_version(candidate);
    let (b, pre_b) = split_version(current);
    match compare(&a, &b) {
        std::cmp::Ordering::Equal => {}
        other => return other == std::cmp::Ordering::Greater,
    }
    match (pre_a, pre_b) {
        (None, None) | (Some(_), None) => false,
        (None, Some(_)) => true,
        (Some(x), Some(y)) => compare(&x, &y) == std::cmp::Ordering::Greater,
    }
}

fn split_version(value: &str) -> (Vec<i64>, Option<Vec<i64>>) {
    let trimmed = value.trim_matches(|c| c == 'v' || c == 'V');
    let mut pieces = trimmed.splitn(2, '-');
    let numbers = pieces.next().map(|p| p.split('.').map(|n| n.parse().unwrap_or(0)).collect()).unwrap_or_default();
    let Some(pre) = pieces.next() else { return (numbers, None) };
    let word: String = pre.chars().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
    let rank = match word.as_str() {
        "alpha" => 0,
        "rc" => 2,
        _ => 1,
    };
    let digits = pre.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok());
    (numbers, Some(std::iter::once(rank).chain(digits).collect()))
}

fn compare(a: &[i64], b: &[i64]) -> std::cmp::Ordering {
    (0..a.len().max(b.len()))
        .map(|i| a.get(i).copied().unwrap_or(0).cmp(&b.get(i).copied().unwrap_or(0)))
        .find(|o| *o != std::cmp::Ordering::Equal)
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// The feed's release, or `BadFeed`: too large, not JSON, a link that is not allowed, a signature that is not one.
pub fn parsed(data: &[u8]) -> Result<UpdateInfo, UpdateFailure> {
    if data.len() as u64 > MAX_FEED {
        return Err(UpdateFailure::BadFeed);
    }
    let root: Value = serde_json::from_slice(data).map_err(|_| UpdateFailure::BadFeed)?;
    let version = root.get("version").and_then(Value::as_str).filter(|v| !v.is_empty() && v.chars().count() <= 40);
    let url = root.get("url").and_then(Value::as_str).filter(|u| allowed(u));
    let signature = root.get("signature").and_then(Value::as_str).filter(|s| s.len() <= 200);
    let (Some(version), Some(url), Some(signature)) = (version, url, signature) else { return Err(UpdateFailure::BadFeed) };
    let notes = root
        .get("notes")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).take(12).map(|n| n.chars().take(200).collect()).collect())
        .unwrap_or_default();
    let size = root.get("size").and_then(Value::as_u64).unwrap_or(0);
    Ok(UpdateInfo { version: version.into(), notes, url: url.into(), signature: signature.into(), size })
}

pub fn verify(archive: &[u8], signature: &str, key: &VerifyingKey) -> bool {
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(signature.trim()) else { return false };
    let Ok(sig) = Signature::from_slice(&raw) else { return false };
    key.verify_strict(archive, &sig).is_ok()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0) // followed by hand, each hop must be an allowed address
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(600)))
        .user_agent(format!("Capio/{} (Linux)", crate::VERSION))
        .build()
        .new_agent()
}

/// A GET that follows redirects (GitHub sends release files on to its storage) only to allowed addresses.
fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, UpdateFailure> {
    let agent = agent();
    let mut current = url.to_string();
    for _ in 0..6 {
        if !allowed(&current) {
            return Err(UpdateFailure::Unavailable);
        }
        let answer = agent.get(&current).call().map_err(|_| UpdateFailure::Unavailable)?;
        let status = answer.status().as_u16();
        if !(300..400).contains(&status) {
            return if status == 200 { Ok(answer) } else { Err(UpdateFailure::Unavailable) };
        }
        let location = answer.headers().get("location").and_then(|v| v.to_str().ok()).ok_or(UpdateFailure::Unavailable)?;
        let next = absolute(&current, location).ok_or(UpdateFailure::Unavailable)?;
        // Once on https, a redirect never goes back to plain http (that would reach into the local network).
        if current.starts_with("https://") && !next.starts_with("https://") {
            return Err(UpdateFailure::Unavailable);
        }
        current = next;
    }
    Err(UpdateFailure::Unavailable)
}

fn absolute(current: &str, location: &str) -> Option<String> {
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    let uri: ureq::http::Uri = current.parse().ok()?;
    let origin = format!("{}://{}", uri.scheme_str()?, uri.authority()?);
    Some(if location.starts_with('/') { format!("{origin}{location}") } else { format!("{origin}/{location}") })
}

/// A newer version, or None when this build is current. A feed that can not be read is a failure, never
/// "you have the newest": the user would read that while the feed is broken.
pub fn check(current: &str) -> Result<Option<UpdateInfo>, UpdateFailure> {
    release_key().ok_or(UpdateFailure::NotConfigured)?;
    let url = feed_url().ok_or(UpdateFailure::NotConfigured)?;
    let mut answer = get(&url)?;
    let data = answer.body_mut().with_config().limit(MAX_FEED).read_to_vec().map_err(|e| match e {
        ureq::Error::BodyExceedsLimit(_) => UpdateFailure::BadFeed,
        _ => UpdateFailure::Unavailable,
    })?;
    let info = parsed(&data)?;
    Ok(is_newer(&info.version, current).then_some(info))
}

/// Where downloads wait: a fresh private folder in the XDG cache.
pub fn new_download_folder() -> std::io::Result<PathBuf> {
    clear_leftovers(&cache_dir(), std::time::SystemTime::now());
    let folder = cache_dir().join(format!("{FOLDER_PREFIX}{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder)?;
    set_mode(&folder, 0o700);
    Ok(folder)
}

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::prefs::home().join(".cache"))
        .join("capio")
}

/// Folders an update left behind when Capio quit or crashed halfway: gone after a day.
pub fn clear_leftovers(dir: &Path, now: std::time::SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age.as_secs() > 86_400);
        if entry.file_name().to_string_lossy().starts_with(FOLDER_PREFIX) && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

/// A downloaded update that passed the checks, with the SHA-256 of exactly the bytes that were checked: the install
/// step (as root) installs only a copy that still has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Verified {
    pub file: PathBuf,
    pub sha256: String,
    /// The feed's signature: root checks it once more on its own copy before installing.
    pub signature: String,
}

/// Downloads the .deb into `folder` with progress (never past the size limit), checks size, signature and package.
/// Returns the verified file. `cancel` stops the download.
pub fn download(info: &UpdateInfo, folder: &Path, progress: &dyn Fn(f64), cancel: &AtomicBool) -> Result<Verified, UpdateFailure> {
    let key = release_key().ok_or(UpdateFailure::NotConfigured)?;
    let file = folder.join(format!("capio_{}.deb", safe_name(&info.version)));
    let mut answer = get(&info.url)?;
    let expected = answer.body().content_length().unwrap_or(0);
    if expected > MAX_ARCHIVE {
        return Err(UpdateFailure::InvalidArchive);
    }
    let reader = answer.body_mut().with_config().limit(MAX_ARCHIVE + 1).reader();
    let received = save(reader, &file, expected.max(info.size), progress, cancel)?;
    if received > MAX_ARCHIVE || (info.size > 0 && received != info.size) {
        return Err(UpdateFailure::InvalidArchive);
    }
    progress(1.0);
    let bytes = std::fs::read(&file).map_err(|_| UpdateFailure::Stale)?;
    if !verify(&bytes, &info.signature, &key) {
        let _ = std::fs::remove_file(&file);
        return Err(UpdateFailure::BadSignature);
    }
    if !package_matches(&file, &info.version) {
        return Err(UpdateFailure::InvalidArchive);
    }
    Ok(Verified { file, sha256: sha256_hex(&bytes), signature: info.signature.trim().to_string() })
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Root's half of the install, shipped in the package: copies, compares the SHA-256, checks package and signature
/// with the release key in /usr/share/capio/update-key.pem, installs.
const INSTALLER: &str = "/usr/lib/capio/install-update";

fn save(mut reader: impl Read, file: &Path, expected: u64, progress: &dyn Fn(f64), cancel: &AtomicBool) -> Result<u64, UpdateFailure> {
    let mut out = std::fs::File::create(file).map_err(|_| UpdateFailure::Unavailable)?;
    set_mode(file, 0o600);
    let mut buf = vec![0u8; 64 * 1024];
    let (mut received, mut percent) = (0u64, -1i64);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(UpdateFailure::Cancelled);
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => return Ok(received),
            Ok(n) => n,
            Err(_) => return Err(if received > MAX_ARCHIVE { UpdateFailure::InvalidArchive } else { UpdateFailure::Unavailable }),
        };
        received += n as u64;
        if received > MAX_ARCHIVE {
            return Err(UpdateFailure::InvalidArchive);
        }
        out.write_all(&buf[..n]).map_err(|_| UpdateFailure::Unavailable)?;
        if expected > 0 {
            let fraction = (received as f64 / expected as f64).min(0.99);
            if (fraction * 100.0) as i64 != percent {
                percent = (fraction * 100.0) as i64; // not thousands of refreshes a second
                progress(fraction);
            }
        }
    }
}

fn safe_name(version: &str) -> String {
    version.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' { c } else { '_' }).collect()
}

/// The .deb is Capio's own package and the version the feed announced. A .deb writes "0.9.1~beta.1" where the feed
/// says "0.9.1-beta.1". Without dpkg-deb (never on Ubuntu) the signature alone decides.
fn package_matches(file: &Path, version: &str) -> bool {
    let Ok(out) = std::process::Command::new("dpkg-deb").arg("-f").arg(file).args(["Package", "Version"]).output() else {
        return true;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{name}: "))).map(str::trim).unwrap_or("");
    field("Package") == "capio" && deb_version_matches(field("Version"), version)
}

pub fn deb_version_matches(deb: &str, feed: &str) -> bool {
    let deb = deb.split(':').next_back().unwrap_or(deb).replace('~', "-");
    let feed = feed.trim_matches(|c| c == 'v' || c == 'V');
    deb == feed || deb.strip_suffix("-1").is_some_and(|d| d == feed)
}

/// The command that installs the verified file. Ubuntu asks for the password; a lower version is allowed too, so a
/// broken release can be replaced by the one before.
pub fn install_command(update: &Verified) -> Vec<String> {
    vec!["pkexec".into(), INSTALLER.into(), update.file.display().to_string(), update.sha256.clone(), update.signature.clone()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn random_key() -> SigningKey {
        let mut seed = [0u8; 32];
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut seed)).expect("random");
        SigningKey::from_bytes(&seed)
    }

    #[test]
    fn versions_compare() {
        assert!(is_newer("0.7.1", "0.7.0") && !is_newer("0.7.0", "0.7.0") && !is_newer("0.6.9", "0.7.0"));
        assert!(is_newer("0.10.0", "0.9.9"), "versions compare as numbers");
        assert!(is_newer("0.7.0", "0.7.0-beta.2") && is_newer("0.7.0-beta.2", "0.7.0-beta.1"));
        assert!(!is_newer("0.7.0-beta.9", "0.7.0"), "a release beats its betas");
        assert!(is_newer("0.7.0-rc.1", "0.7.0-beta.2") && is_newer("0.7.0-beta.1", "0.7.0-alpha.3"));
        assert!(is_newer("v0.9.1", "0.9.0"));
    }

    #[test]
    fn allowed_addresses() {
        assert!(allowed("https://github.com/x") && allowed("http://192.168.1.5/f"));
        assert!(!allowed("http://example.org/f") && !allowed("http://192.168.example.org/f") && !allowed("file:///tmp/f"));
        assert!(!allowed("/tmp/f"));
    }

    #[test]
    fn feeds() {
        let text = r#"{"version":"0.9.1","notes":["One","Two"],"url":"https://github.com/Solutionmax/capio/releases/download/v0.9.1/capio_0.9.1_amd64.deb","signature":"c2ln","size":2100000}"#;
        let info = parsed(text.as_bytes()).ok().expect("feed read");
        assert!(info.version == "0.9.1" && info.notes == ["One", "Two"] && info.size == 2_100_000 && info.url.ends_with("_amd64.deb"));
        assert!(parsed(text.replace("https://github.com", "http://evil.example").as_bytes()).is_err(), "plain http refused");
        assert!(parsed(text.replace("\"signature\"", "\"sig\"").as_bytes()).is_err(), "feed without a signature refused");
        assert!(parsed(b"<html>not found</html>").is_err());
        assert!(parsed(&vec![b' '; 300_000]).is_err(), "a huge answer is no feed");
        let many = format!(r#"{{"version":"1.0.0","notes":[{}],"url":"https://a.b/c.deb","signature":"x"}}"#, vec!["\"n\""; 20].join(","));
        assert_eq!(parsed(many.as_bytes()).map(|i| i.notes.len()).ok(), Some(12), "at most twelve notes");
    }

    #[test]
    fn signatures() {
        let release = random_key();
        let other = random_key();
        let archive = b"the deb".to_vec();
        let good = base64::engine::general_purpose::STANDARD.encode(release.sign(&archive).to_bytes());
        assert!(verify(&archive, &format!("{good}\n"), &release.verifying_key()), "signed with the release key passes");
        let changed = [archive.clone(), vec![0]].concat();
        assert!(!verify(&changed, &good, &release.verifying_key()), "a changed archive fails");
        assert!(!verify(&archive, &good, &other.verifying_key()), "another key fails");
        assert!(!verify(&archive, "bm9wZQ==", &release.verifying_key()) && !verify(&archive, "", &release.verifying_key()));
    }

    #[test]
    fn the_embedded_key_is_a_key() {
        assert!(release_key().is_some(), "update-key.txt holds an Ed25519 public key");
    }

    #[test]
    fn downloads_are_saved_with_a_limit_and_can_stop() {
        let dir = std::env::temp_dir().join(format!("capio-test-dl-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("x.deb");
        let seen = std::cell::Cell::new(0.0);
        let n = save(&b"0123456789"[..], &file, 10, &|p| seen.set(p), &AtomicBool::new(false)).expect("saved");
        assert!(n == 10 && std::fs::read(&file).map(|b| b.len()).unwrap_or(0) == 10 && seen.get() > 0.9);
        let stop = AtomicBool::new(true);
        assert_eq!(save(&b"0123"[..], &file, 4, &|_| {}, &stop), Err(UpdateFailure::Cancelled));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn package_versions_and_install() {
        assert!(deb_version_matches("0.9.1", "0.9.1") && deb_version_matches("0.9.1~beta.1", "0.9.1-beta.1"));
        assert!(deb_version_matches("0.9.1-1", "0.9.1") && !deb_version_matches("0.9.0", "0.9.1"));
        let update =
            Verified { file: "/home/a/.cache/capio/capio_0.9.1.deb".into(), sha256: sha256_hex(b"abc"), signature: "c2ln".into() };
        assert_eq!(update.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "SHA-256 of abc");
        let cmd = install_command(&update);
        assert_eq!(cmd, ["pkexec", INSTALLER, "/home/a/.cache/capio/capio_0.9.1.deb", update.sha256.as_str(), "c2ln"]);
        assert_eq!(safe_name("0.9.1-beta.1/.."), "0.9.1_beta.1_..");
    }

    /// The key root checks updates with (packaging/update-key.pem, in the .deb) is the app's release key.
    #[test]
    fn root_key_is_the_release_key() {
        let pem: String = include_str!("../../packaging/update-key.pem").lines().filter(|l| !l.starts_with("-----")).collect();
        let der = base64::engine::general_purpose::STANDARD.decode(pem).expect("PEM body");
        let raw = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY.trim()).expect("key");
        // Ed25519 SubjectPublicKeyInfo: a fixed 12 byte header, then the 32 byte key.
        assert_eq!(der[..12], [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00]);
        assert_eq!(der[12..], raw[..]);
    }

    #[test]
    fn leftovers_older_than_a_day_go() {
        let dir = std::env::temp_dir().join(format!("capio-test-left-{}", uuid::Uuid::new_v4()));
        let left = dir.join(format!("{FOLDER_PREFIX}old"));
        std::fs::create_dir_all(&left).expect("dir");
        clear_leftovers(&dir, std::time::SystemTime::now());
        assert!(left.exists(), "a fresh folder stays");
        clear_leftovers(&dir, std::time::SystemTime::now() + Duration::from_secs(2 * 86_400));
        assert!(!left.exists(), "a day old folder goes");
        let _ = std::fs::remove_dir_all(dir);
    }
}
