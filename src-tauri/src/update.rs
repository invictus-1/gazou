//! Updates from GitHub Releases.
//!
//! `check_update` asks GitHub for the latest release of the public Gazou repo and compares
//! versions. `download_update` fetches that release's setup exe into a temp folder (only from
//! this repo's release downloads), and `install_update` runs it with `--update`, which waits for
//! Gazou to close, installs over it and reopens it.
//!
//! Every release's setup is signed (a minisign signature, `<file>.sig`), and Gazou runs a download only
//! if that signature matches the public key built in here, so a file swapped on the release page is
//! refused. Since 0.6.2 that is the suite's key, which never leaves the maintainer's PC. 0.6.2 itself is
//! the last one signed in CI with the old key, so that older copies accept it.

use crate::words::{fill, tr};
use crate::problem_list::Problem;
use crate::problems::Detail;
use crate::trouble::note;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const REPO: &str = "invictus-1/gazou";
const UA: &str = concat!("Gazou/", env!("CARGO_PKG_VERSION"));
const DETACHED_PROCESS: u32 = 0x0000_0008;
/// The public half of the update-signing key (made with `tauri signer generate`).
const UPDATE_PUBLIC_KEY: &str = include_str!("../update-key.pub");

/// Checks `data` against a signature file from `tauri signer sign` (base64 of a minisign
/// signature) and the built-in public key. Returns the file name that was signed along with it.
fn verify_signature(data: &[u8], sig_file: &str) -> Result<String, String> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let text = |s: &str| b64.decode(s.trim()).ok().and_then(|b| String::from_utf8(b).ok());
    let bad = || tr("This update's signature doesn't match, so it wasn't installed.").to_string();
    let key = text(UPDATE_PUBLIC_KEY).and_then(|k| minisign_verify::PublicKey::decode(&k).ok()).ok_or_else(bad)?;
    let sig = text(sig_file).and_then(|s| minisign_verify::Signature::decode(&s).ok()).ok_or_else(bad)?;
    key.verify(data, &sig, false).map_err(|_| bad())?;
    Ok(sig.trusted_comment().split('\t').find_map(|p| p.strip_prefix("file:")).unwrap_or_default().to_string())
}

/// Is this signed name Gazou's setup, and newer than this one? An old setup, or another file signed
/// with the same key, is refused even though its signature is real.
fn is_newer_setup(signed: &str) -> bool {
    signed.strip_prefix("Gazou-Setup-").and_then(|v| v.strip_suffix(".exe")).is_some_and(|v| parse(v) > parse(env!("CARGO_PKG_VERSION")))
}

/// Notes it, and gives the words for the screen back.
#[track_caller]
fn noted(problem: Problem, why: &str) -> String {
    note(problem, Detail::None);
    why.into()
}

fn not_saved(e: std::io::Error) -> String {
    note(Problem::Disk, &e);
    fill("Couldn't save the update: {e}", &[("e", &e)])
}

fn verify_setup(data: &[u8], sig_file: &str) -> Result<(), String> {
    match is_newer_setup(&verify_signature(data, sig_file)?) {
        true => Ok(()),
        false => Err(tr("This download isn't a newer Gazou, so it wasn't installed.").into()),
    }
}

/// Far more than a setup needs. A download that goes on past it is stopped.
const MAX_SETUP: u64 = 200 << 20;

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Serialize)]
pub struct UpdateInfo {
    current: String,
    /// None when the repo has no releases yet.
    latest: Option<String>,
    newer: bool,
    notes: String,
    page: String,
    published: Option<String>,
    asset: Option<Asset>,
}

#[derive(Serialize)]
pub struct Asset {
    name: String,
    url: String,
    size: u64,
}

#[derive(Serialize, Clone)]
struct DownloadProgress {
    done: u64,
    total: u64,
}

/// "v1.2.3-beta" → (1, 2, 3). Anything unparseable counts as 0.
fn parse(v: &str) -> (u64, u64, u64) {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next().unwrap_or("");
    let mut it = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .build()
}

fn download_dir() -> PathBuf {
    std::env::temp_dir().join("gazou-update")
}

// Hold the download folder and its child still while creating or launching an update.
// A junction in either position is never a download folder.
fn hold(path: &std::path::Path, directory: bool) -> std::io::Result<fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let mut options = fs::File::options();
    options.custom_flags(0x00200000 | 0x02000000); // OPEN_REPARSE_POINT | BACKUP_SEMANTICS
    if directory { options.access_mode(0).share_mode(3); } else { options.read(true).share_mode(1); }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if meta.file_attributes() & 0x400 != 0 || meta.is_dir() != directory {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Removes update folders left in `%TEMP%\gazou-update` that are over a day old: each update and each
/// failed download leaves one. Only Gazou's own folders (named by their time, holding plain files) go,
/// and never through a link: a linked root, folder or file leaves that part alone. A newer one may
/// still be in use by a running setup, so it stays.
pub fn clear_old_downloads() {
    clear_old_downloads_in(&download_dir());
}

fn clear_old_downloads_in(root: &std::path::Path) {
    let Ok(_root) = hold(root, true) else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(stamp) = name.to_str().filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse::<u128>().ok()) else { continue };
        if now.saturating_sub(stamp) < 24 * 3600 * 1_000_000_000 { continue; }
        clear_download(&entry.path());
    }
}

fn clear_download(dir: &std::path::Path) {
    use std::os::windows::fs::MetadataExt;
    let Ok(_dir) = hold(dir, true) else { return };
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { return };
        match fs::symlink_metadata(entry.path()) {
            Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => files.push(entry.path()),
            _ => return, // a folder or a link inside: not one of Gazou's
        }
    }
    for f in files { let _ = fs::remove_file(f); }
    drop(_dir);
    let _ = fs::remove_dir(dir);
}

#[test]
fn old_update_folders_are_cleared() {
    let root = std::env::temp_dir().join(format!("gazou-update-test-{}", std::process::id()));
    let old = root.join("1000"); // 1970: long over a day
    let new = root.join(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos().to_string());
    let other = root.join("not-gazou");
    for d in [&old, &new, &other] { fs::create_dir_all(d).unwrap(); fs::write(d.join("Gazou-Setup-9.9.9.exe"), b"MZ").unwrap(); }
    let nested = root.join("2000");
    fs::create_dir_all(nested.join("sub")).unwrap();
    clear_old_downloads_in(&root);
    let (gone, kept, nested_kept) = (!old.exists(), new.exists() && other.exists(), nested.join("sub").exists());
    let _ = fs::remove_dir_all(&root);
    assert!(gone, "an old update folder goes");
    assert!(kept, "a new one and a stranger stay");
    assert!(nested_kept, "a folder with a folder inside isn't Gazou's");
}

fn is_download(path: &std::path::Path, root: &std::path::Path) -> bool {
    let Some(dir) = path.parent() else { return false };
    dir.parent() == Some(root)
        && dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            n.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) && is_newer_setup(n)
        })
}

#[test]
fn launch_only_from_a_private_download() {
    let root = PathBuf::from("Demo");
    let name = "Gazou-Setup-999.0.0.exe";
    assert!(is_download(&root.join("123").join(name), &root));
    for dir in ["", "other", "123/../123", "123/sub"] {
        assert!(!is_download(&root.join(dir).join(name), &root));
    }
    assert!(!is_download(&root.join("123/other.exe"), &root));
}

#[tauri::command]
pub async fn check_update() -> Result<UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(check).await.map_err(|e| e.to_string())?
}

fn check() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let resp = agent()
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .set("User-Agent", UA)
        .set("Accept", "application/vnd.github+json")
        .call();
    let rel: GhRelease = match resp {
        Ok(r) => r.into_json().map_err(|_| noted(Problem::Answer, tr("GitHub sent something unexpected. Try again later.")))?,
        Err(ureq::Error::Status(404, _)) => {
            return Ok(UpdateInfo {
                current,
                latest: None,
                newer: false,
                notes: String::new(),
                page: format!("https://github.com/{REPO}/releases"),
                published: None,
                asset: None,
            })
        }
        Err(ureq::Error::Status(403 | 429, _)) => return Err(noted(Problem::Limit, tr("GitHub is limiting update checks right now. Try again in a little while."))),
        Err(ureq::Error::Status(code, _)) => {
            note(Problem::Web, Detail::Http(code));
            return Err(fill("GitHub answered with an error ({code}). Try again later.", &[("code", &code)]));
        }
        Err(_) => return Err(noted(Problem::Reach, tr("Couldn't reach GitHub. Check your internet connection."))),
    };
    let latest = rel.tag_name.trim_start_matches(['v', 'V']).to_string();
    let newer = parse(&latest) > parse(&current);
    let asset = rel
        .assets
        .into_iter()
        .find(|a| {
            let n = a.name.to_ascii_lowercase();
            n.ends_with(".exe") && n.contains("setup")
        })
        .map(|a| Asset { name: a.name, url: a.browser_download_url, size: a.size });
    Ok(UpdateInfo { current, latest: Some(latest), newer, notes: rel.body.unwrap_or_default(), page: rel.html_url, published: rel.published_at, asset })
}

#[tauri::command]
pub async fn download_update(app: AppHandle, url: String, name: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || download(&app, &url, &name)).await.map_err(|e| e.to_string())?
}

/// Is this exactly https://github.com/<REPO>/releases/download/<tag>/<file>? Parsed, not
/// prefix-matched, so `..` segments or another host can't slip through.
fn is_release_download(url: &str) -> bool {
    let Ok(u) = tauri::Url::parse(url) else { return false };
    let Some(segs) = u.path_segments() else { return false };
    let segs: Vec<&str> = segs.collect();
    let (owner, repo) = REPO.split_once('/').unwrap_or_default();
    u.scheme() == "https"
        && u.host_str() == Some("github.com")
        && u.port().is_none()
        && u.username().is_empty()
        && segs.len() == 6
        && segs[0] == owner
        && segs[1] == repo
        && segs[2] == "releases"
        && segs[3] == "download"
        && segs[4..].iter().all(|s| !s.is_empty() && *s != "." && *s != ".." && !s.contains("%2"))
        && !url.contains("/../")
}

/// GitHub sends release downloads on to its file servers; follow only HTTPS hops to GitHub.
fn is_github_file_host(url: &str) -> bool {
    tauri::Url::parse(url).is_ok_and(|u| {
        let host = u.host_str().unwrap_or("");
        u.scheme() == "https" && (host == "github.com" || host.ends_with(".githubusercontent.com"))
    })
}

/// GETs `url`, following up to five redirects, each of which must stay on GitHub over HTTPS. None if
/// there is no such file.
fn get_release_file(url: &str) -> Result<Option<ureq::Response>, String> {
    let offline = || noted(Problem::Cut, tr("Couldn't download the update. Check your internet connection."));
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .redirects(0)
        .build();
    let mut next = url.to_string();
    for _ in 0..6 {
        let resp = match agent.get(&next).set("User-Agent", UA).call() {
            Ok(resp) => resp,
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(ureq::Error::Status(code, _)) => {
                note(Problem::Web, Detail::Http(code));
                return Err(fill("GitHub answered with an error ({code}). Try again later.", &[("code", &code)]));
            }
            Err(_) => return Err(offline()),
        };
        if !(300..400).contains(&resp.status()) {
            return Ok(Some(resp));
        }
        let to = resp.header("Location").ok_or_else(offline)?;
        let to = tauri::Url::parse(&next).and_then(|base| base.join(to)).map_err(|_| offline())?.to_string();
        if !is_github_file_host(&to) {
            return Err(noted(Problem::Refused, tr("The update download was sent somewhere other than GitHub, so it was stopped.")));
        }
        next = to;
    }
    Err(offline())
}

fn download(app: &AppHandle, url: &str, name: &str) -> Result<String, String> {
    // Only ever fetch this repo's release files.
    if !is_release_download(url) {
        return Err(noted(Problem::Refused, tr("That download isn't from Gazou's GitHub releases.")));
    }
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).collect();
    if safe != name || !is_newer_setup(&safe) {
        return Err(noted(Problem::Refused, tr("The update isn't a Windows installer.")));
    }
    let root = download_dir();
    fs::create_dir_all(&root).map_err(not_saved)?;
    let _root = hold(&root, true).map_err(not_saved)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = root.join(stamp.to_string());
    fs::create_dir(&dir).map_err(not_saved)?;
    let _dir = hold(&dir, true).map_err(not_saved)?;
    let path = dir.join(&safe);
    let part = dir.join(format!("{safe}.part"));

    let resp = get_release_file(url)?.ok_or_else(|| {
        note(Problem::Web, Detail::Http(404));
        tr("GitHub doesn't have that download any more. Try again later.").to_string()
    })?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = fs::File::create_new(&part).map_err(not_saved)?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    let mut last = Instant::now();
    loop {
        let n = reader.read(&mut buf).map_err(|_| noted(Problem::Cut, tr("The download stopped. Check your connection and try again.")))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(not_saved)?;
        done += n as u64;
        if done > MAX_SETUP {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err(noted(Problem::Refused, tr("The download is far larger than it should be, so it was stopped.")));
        }
        if last.elapsed() > Duration::from_millis(80) {
            let _ = app.emit("update-progress", DownloadProgress { done, total });
            last = Instant::now();
        }
    }
    file.sync_all().map_err(not_saved)?;
    drop(file);
    let _ = app.emit("update-progress", DownloadProgress { done, total: total.max(done) });

    let bytes = fs::read(&part).unwrap_or_default();
    if !((total == 0 || done == total) && bytes.starts_with(b"MZ")) {
        let _ = fs::remove_file(&part);
        return Err(noted(Problem::Cut, tr("The download didn't finish properly. Try again.")));
    }

    // The signature sits next to the installer on the release page.
    let sig_url = format!("{url}.sig");
    let sig = match is_release_download(&sig_url).then(|| get_release_file(&sig_url)) {
        Some(Ok(Some(r))) if r.status() == 200 => r.into_string().map(Some).map_err(|_| noted(Problem::Cut, tr("The download stopped. Check your connection and try again."))),
        Some(Err(e)) => Err(e),
        _ => Ok(None),
    };
    let sig = sig.inspect_err(|_| drop(fs::remove_file(&part)))?;
    let Some(sig) = sig else {
        let _ = fs::remove_file(&part);
        return Err(noted(Problem::Refused, tr("This update isn't signed, so it wasn't installed. You can download it from the release page instead.")));
    };
    if let Err(e) = verify_setup(&bytes, &sig) {
        let _ = fs::remove_file(&part);
        return Err(noted(Problem::Refused, &e));
    }
    fs::rename(&part, &path).map_err(not_saved)?;
    fs::File::create_new(sig_path(&path)).and_then(|mut f| f.write_all(sig.as_bytes())).map_err(not_saved)?;
    Ok(path.display().to_string())
}

fn sig_path(exe: &std::path::Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".sig");
    PathBuf::from(s)
}

/// Starts the downloaded setup in update mode and closes Gazou so it can be replaced.
#[tauri::command]
pub fn install_update(app: AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let root = download_dir();
    if !is_download(&p, &root) {
        return Err(noted(Problem::Disk, tr("The update file is missing. Download it again.")));
    }
    // Checked again just before it runs, in case the file changed since the download.
    let _root = hold(&root, true).map_err(not_saved)?;
    let _dir = hold(p.parent().unwrap(), true).map_err(not_saved)?;
    let exe = hold(&p, false).map_err(not_saved)?;
    let mut sig = String::new();
    hold(&sig_path(&p), false).and_then(|f| f.take(8192).read_to_string(&mut sig)).map_err(not_saved)?;
    let mut setup = Vec::new();
    (&exe).take(MAX_SETUP + 1).read_to_end(&mut setup).map_err(not_saved)?;
    if setup.len() as u64 > MAX_SETUP {
        return Err(noted(Problem::Refused, tr("This update is too large.")));
    }
    verify_setup(&setup, &sig).map_err(|e| noted(Problem::Refused, &e))?;
    crate::trouble::quietly(|| Command::new(&p).arg("--update").creation_flags(DETACHED_PROCESS).spawn()).map_err(|e| {
        note(Problem::SetupStart, &e);
        fill("Couldn't start the update: {e}", &[("e", &e)])
    })?;
    app.exit(0);
    Ok(())
}

/// `url`, if it's a page of the Gazou repo.
fn repo_page(url: &str) -> Option<String> {
    let u = tauri::Url::parse(url).ok()?;
    let rest = u.path().strip_prefix(&format!("/{REPO}"))?;
    let ours = u.scheme() == "https" && u.host_str() == Some("github.com") && u.port().is_none() && u.username().is_empty() && u.password().is_none();
    (ours && (rest.is_empty() || rest.starts_with('/'))).then(|| u.to_string())
}

/// Opens a page of the Gazou repo in the default browser.
#[tauri::command]
pub fn open_repo_page(url: String) -> Result<(), String> {
    let url = repo_page(&url).ok_or_else(|| tr("Not a Gazou page."))?;
    crate::trouble::open(Command::new(crate::windows_exe(r"System32\rundll32.exe")).args(["url.dll,FileProtocolHandler", &url]))
}

#[cfg(test)]
mod release_url_tests {
    use super::*;
    #[test]
    fn only_this_repos_release_files() {
        assert!(is_release_download("https://github.com/invictus-1/gazou/releases/download/v0.2.0/Gazou-Setup-0.2.0.exe"));
        assert!(!is_release_download("https://github.com/invictus-1/gazou/releases/download/../../../../evil/x/releases/download/v1/a.exe"));
        assert!(!is_release_download("https://github.com/invictus-1/gazou/releases/download/v1/%2e%2e/a.exe"));
        assert!(!is_release_download("http://github.com/invictus-1/gazou/releases/download/v1/a.exe"));
        assert!(!is_release_download("https://github.com.evil.io/invictus-1/gazou/releases/download/v1/a.exe"));
        assert!(!is_release_download("https://github.com:8443/invictus-1/gazou/releases/download/v1/a.exe"));
        assert!(repo_page("https://github.com/invictus-1/gazou").is_some());
        assert!(repo_page("https://github.com/invictus-1/gazou/releases/tag/v0.5.1").is_some());
        assert!(repo_page("https://github.com/invictus-1/gazou-evil").is_none());
        assert!(repo_page("https://github.com/invictus-1/gazou/../../evil/x").is_none());
        assert!(repo_page("https://github.com/invictus-1/gazou@evil.io/").is_none());
        assert!(is_github_file_host("https://release-assets.githubusercontent.com/x"));
        assert!(!is_github_file_host("http://objects.githubusercontent.com/x"));
        assert!(!is_github_file_host("https://githubusercontent.com.evil.io/x"));
    }
}

#[cfg(test)]
mod tests {
    use super::parse;
    #[test]
    fn versions_compare() {
        assert!(parse("v0.2.0") > parse("0.1.9"));
        assert!(parse("1.0.0") > parse("0.99.99"));
        assert_eq!(parse("v0.1.0-beta"), parse("0.1.0"));
    }
}

#[cfg(test)]
mod signature_tests {
    use super::{is_newer_setup, verify_setup, verify_signature};
    const DATA: &[u8] = include_bytes!("../tests-data/signature-test.txt");
    const SIG: &str = include_str!("../tests-data/signature-test.txt.sig");
    #[test]
    fn accepts_only_what_the_release_key_signed() {
        assert_eq!(verify_signature(DATA, SIG).as_deref(), Ok("fixture.txt"));
        assert!(verify_setup(DATA, SIG).is_err(), "signed, but not a setup");
        assert!(is_newer_setup("Gazou-Setup-999.0.0.exe"));
        assert!(!is_newer_setup(concat!("Gazou-Setup-", env!("CARGO_PKG_VERSION"), ".exe")));
        assert!(!is_newer_setup("Gazou-Setup-0.1.0.exe"));
        assert!(!is_newer_setup("Other-Setup-999.0.0.exe"));
        let mut changed = DATA.to_vec();
        changed[0] ^= 1;
        assert!(verify_signature(&changed, SIG).is_err());
        assert!(verify_signature(DATA, "not a signature").is_err());
    }
}
