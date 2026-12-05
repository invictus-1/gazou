//! Updates from GitHub Releases.
//!
//! `check_update` asks GitHub for the latest release of the public Gazou repo and compares
//! versions. `download_update` fetches that release's setup exe into a temp folder (only from
//! this repo's release downloads), and `install_update` runs it with `--update`, which waits for
//! Gazou to close, installs over it and reopens it.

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
        Ok(r) => r.into_json().map_err(|_| "GitHub sent something unexpected. Try again later.".to_string())?,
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
        Err(ureq::Error::Status(403 | 429, _)) => return Err("GitHub is limiting update checks right now. Try again in a little while.".into()),
        Err(ureq::Error::Status(code, _)) => return Err(format!("GitHub answered with an error ({code}). Try again later.")),
        Err(_) => return Err("Couldn't reach GitHub. Check your internet connection.".into()),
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

fn download(app: &AppHandle, url: &str, name: &str) -> Result<String, String> {
    // Only ever fetch this repo's release files.
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err("That download isn't from Gazou's GitHub releases.".into());
    }
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).collect();
    if !safe.to_ascii_lowercase().ends_with(".exe") {
        return Err("The update isn't a Windows installer.".into());
    }
    let dir = download_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't save the update: {e}"))?;
    let path = dir.join(&safe);
    let part = dir.join(format!("{safe}.part"));

    let resp = agent()
        .get(url)
        .set("User-Agent", UA)
        .call()
        .map_err(|_| "Couldn't download the update. Check your internet connection.".to_string())?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = fs::File::create(&part).map_err(|e| format!("Couldn't save the update: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    let mut last = Instant::now();
    loop {
        let n = reader.read(&mut buf).map_err(|_| "The download stopped. Check your connection and try again.".to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the update: {e}"))?;
        done += n as u64;
        if last.elapsed() > Duration::from_millis(80) {
            let _ = app.emit("update-progress", DownloadProgress { done, total });
            last = Instant::now();
        }
    }
    file.sync_all().map_err(|e| format!("Couldn't save the update: {e}"))?;
    drop(file);
    let _ = app.emit("update-progress", DownloadProgress { done, total: total.max(done) });

    let ok = (total == 0 || done == total) && fs::read(&part).map(|b| b.starts_with(b"MZ")).unwrap_or(false);
    if !ok {
        let _ = fs::remove_file(&part);
        return Err("The download didn't finish properly. Try again.".into());
    }
    let _ = fs::remove_file(&path);
    fs::rename(&part, &path).map_err(|e| format!("Couldn't save the update: {e}"))?;
    Ok(path.display().to_string())
}

/// Starts the downloaded setup in update mode and closes Gazou so it can be replaced.
#[tauri::command]
pub fn install_update(app: AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if p.parent() != Some(download_dir().as_path()) || !p.is_file() {
        return Err("The update file is missing. Download it again.".into());
    }
    Command::new(&p)
        .arg("--update")
        .creation_flags(DETACHED_PROCESS)
        .spawn()
        .map_err(|e| format!("Couldn't start the update: {e}"))?;
    app.exit(0);
    Ok(())
}

/// Opens a page of the Gazou repo in the default browser.
#[tauri::command]
pub fn open_repo_page(url: String) -> Result<(), String> {
    if !url.starts_with(&format!("https://github.com/{REPO}")) {
        return Err("Not a Gazou page.".into());
    }
    Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &url])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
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
