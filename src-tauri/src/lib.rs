mod orient;

use image::codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder};
use image::{DynamicImage, ImageFormat};
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{ipc::Request, AppHandle, Manager};

mod defaults;
mod dragout;
mod folderhost;
mod kept;
mod language;
mod metadata;
mod pixels;
mod problem_list;
mod problem_share;
mod problems;
mod ratings;
mod rawpreview;
mod shellorder;
mod titlebar;
mod trouble;
mod update;
mod wic;
mod winstate;
mod words;
#[cfg(test)]
mod words_list;

use pixels::Picture;
use problem_list::Problem;
use problems::Detail;
use trouble::note;
use words::{fill, key, tr};

/// Everything Gazou lists in a folder. The webview draws most of these itself; TIFF, HEIC and
/// camera RAW are converted once (see `viewable`).
const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "gif", "webp", "avif", "bmp", "dib", "ico", "svg", "tif", "tiff",
    "heic", "heif", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf",
];

const DAMAGED: &str = key("Can't open this file. It may be damaged.");

/// Runs slow work off the main thread. If a decoder crashes on a damaged file, that's an error like
/// any other. All that looks into a picture goes through here: a crash is then noted without its place.
async fn slow<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(|| trouble::inside(f).unwrap_or_else(|| Err(tr(DAMAGED).into()))).await.unwrap_or_else(|_| Err(tr(DAMAGED).into()))
}

/// The same for the Recycle Bin, which needs a thread nothing else has used (its COM mode differs
/// from the decoders').
async fn alone<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    slow(move || std::thread::spawn(|| trouble::inside(f)).join().ok().flatten().unwrap_or_else(|| Err(bin_failed(Detail::None, tr("The Recycle Bin didn't answer.").into())))).await
}

fn bin_failed(number: Detail, why: String) -> String {
    note(Problem::Bin, number);
    why
}

/// A picture that should be changed, saved or copied can't be read or made. Noted from here alone: the
/// place would tell what kind of picture it is.
fn unworkable(why: String) -> String {
    if !trouble::was_told() {
        note(Problem::Change, Detail::None);
    }
    why
}

/// The same for the picture's own file. One that was moved or deleted meanwhile is no problem.
fn unreadable(p: &Path) -> impl Fn(String) -> String + '_ {
    move |why| if p.exists() { unworkable(why) } else { why }
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_image(p: &Path) -> bool {
    EXTENSIONS.contains(&ext_of(p).as_str())
}

const RAW: &[&str] = &["cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf"];
fn is_raw(ext: &str) -> bool {
    RAW.contains(&ext)
}
fn is_jpeg(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "jfif" | "jpe")
}
fn is_heif(ext: &str) -> bool {
    matches!(ext, "heic" | "heif")
}

/// Commands that change or remove files only touch images, whatever the webview asks for.
pub(crate) fn require_image(p: &Path) -> Result<(), String> {
    if is_image(p) { Ok(()) } else { Err(tr("Gazou only changes image files.").into()) }
}

/// Formats Gazou can write (the edit page's Save and Save as).
const SAVEABLE: &[&str] = &["jpg", "jpeg", "jfif", "jpe", "png", "webp", "bmp", "dib", "tif", "tiff", "ico"];

/// Larger files are refused rather than read whole into memory.
const MAX_FILE: u64 = 1 << 30;

fn read_image(p: &Path) -> Result<Vec<u8>, String> {
    let len = fs::metadata(p).map_err(|e| cant("open", e, p))?.len();
    if len > MAX_FILE {
        return Err(tr("This file is too large for Gazou to open (over 1 GB).").into());
    }
    fs::read(p).map_err(|e| cant("open", e, p))
}

/// Is this file only in the cloud (OneDrive and the like)? Reading it would download it.
fn online_only(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_OFFLINE
        meta.file_attributes() & (0x40_0000 | 0x1000) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// Keep the file system's precision. The display time in milliseconds can be rounded
// or advanced by the viewer to refresh a cached image.
fn stamp(meta: &fs::Metadata) -> String {
    let ticks = |t: std::io::Result<SystemTime>| t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos());
    format!("{}-{}-{}", meta.len(), ticks(meta.created()).unwrap_or_default(), ticks(meta.modified()).unwrap_or_default())
}

/// `expected`: the stamp, and after a space the file's own number, if the page knows it.
fn still_original(path: &Path, expected: &str) -> bool {
    let (expected, id) = expected.split_once(' ').unwrap_or((expected, ""));
    !expected.is_empty() && fs::metadata(path).is_ok_and(|m| m.is_file() && stamp(&m) == expected) && (id.is_empty() || number_of(path).is_none_or(|n| n == id))
}

/// The number Windows gives a file for as long as it exists: another one under the same name has another, even with
/// the same size and times. None on drives that don't keep one, and over the network.
#[cfg(windows)]
fn number_of(path: &Path) -> Option<String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, GetVolumeInformationByHandleW, BY_HANDLE_FILE_INFORMATION};
    const KEEPS_NUMBERS: u32 = 0x0100_0000; // FILE_SUPPORTS_OPEN_BY_FILE_ID
    if fs::canonicalize(path).ok()?.to_string_lossy().starts_with(r"\\?\UNC\") {
        return None;
    }
    // Without reading it, so a file that is only online isn't downloaded.
    let file = fs::File::options().access_mode(0).open(path).ok()?;
    let (handle, mut flags) = (file.as_raw_handle(), 0);
    unsafe {
        let mut info: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        let (none, no_text) = (std::ptr::null_mut(), std::ptr::null_mut());
        if GetVolumeInformationByHandleW(handle, no_text, 0, none, none, &mut flags, no_text, 0) == 0 || flags & KEEPS_NUMBERS == 0 || GetFileInformationByHandle(handle, &mut info) == 0 {
            return None;
        }
        Some(format!("{:x}-{:x}-{:x}", info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow))
    }
}
#[cfg(not(windows))]
fn number_of(_path: &Path) -> Option<String> {
    None
}

/// Asked for the picture on screen only: one more look at every file would slow large folders down.
#[tauri::command]
async fn file_id(path: String) -> Result<String, String> {
    slow(move || Ok(number_of(Path::new(&path)).unwrap_or_default())).await
}

#[test]
fn a_replacement_is_not_the_original_photo() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    let one = here.join("01-photo.jpg");
    let token = stamp(&fs::metadata(&one).unwrap());
    assert!(still_original(&one, &token));
    assert!(!still_original(&here.join("02-photo.jpg"), &token));
    assert!(!still_original(&here.join("missing.jpg"), &token));
    assert!(!still_original(&one, ""));
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Entry {
    stamp: String,
    path: String,
    name: String,
    size: u64,
    modified: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Folder {
    folder: String,
    files: Vec<Entry>,
    index: usize,
    /// Where the webview can load this folder's files fastest (see folderhost.rs), if available.
    base: Option<String>,
}

/// What Gazou was started with. Worked out once: after that, Gazou leaves the folder it started in.
struct Launch {
    /// File association, "Open with", drag onto the exe.
    path: Option<String>,
    /// `--settings`: the Seikatsu hub's Settings button.
    settings: bool,
}

fn launch() -> &'static Launch {
    static LAUNCH: OnceLock<Launch> = OnceLock::new();
    LAUNCH.get_or_init(|| {
        let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let settings = args.iter().any(|a| a.as_os_str() == "--settings");
        // Made absolute: a relative path (from a command line) has no folder to list or to serve.
        // Not looked at on disk here, before the window exists: a photo on a network computer that
        // doesn't answer would keep Gazou invisible for half a minute. The page opens it, shown.
        let path = args.into_iter().find(|p| !p.as_os_str().is_empty() && !p.to_string_lossy().starts_with("--")).map(|p| std::path::absolute(&p).unwrap_or(p).to_string_lossy().into_owned());
        Launch { path, settings }
    })
}

#[tauri::command]
fn launch_path() -> Option<String> {
    launch().path.clone()
}

#[tauri::command]
fn wants_settings() -> bool {
    launch().settings
}

/// A program of Windows' own, by its whole path, so nothing else with its name is started.
#[cfg(windows)]
pub fn windows_exe(name: &str) -> PathBuf {
    std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| r"C:\Windows".into()).join(name)
}

/// Windows starts Gazou in the photo's folder. Staying there would keep that folder from being
/// renamed or deleted, and Windows would look in it for program files (DLLs).
fn leave_folder() {
    launch();
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW([0u16].as_ptr());
    }
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        let _ = std::env::set_current_dir(dir);
    }
}

/// Just the image Gazou was launched with, as a one-file folder: enough to start showing it at
/// once, while the whole folder is listed (which can wait on a busy File Explorer).
#[tauri::command]
async fn launch_entry(app: AppHandle) -> Result<Option<Folder>, String> {
    // Off the main thread: the picture may be on a network computer that takes its time.
    slow(move || Ok(launch_file(&app))).await
}

fn launch_file(app: &AppHandle) -> Option<Folder> {
    let p = PathBuf::from(launch_path()?);
    if !is_image(&p) {
        return None;
    }
    let meta = fs::metadata(&p).ok().filter(|m| m.is_file())?;
    let folder = p.parent()?.to_string_lossy().into_owned();
    let base = folderhost::base_for(app, &folder);
    let entry = Entry {
        stamp: stamp(&meta),
        name: p.file_name()?.to_string_lossy().into_owned(),
        path: p.to_string_lossy().into_owned(),
        size: meta.len(),
        modified: mtime_ms(&meta),
    };
    Some(Folder { folder, files: vec![entry], index: 0, base })
}

/// How the folder is ordered: "windows" (as File Explorer shows it), "name", "modified",
/// "taken" (date taken, else modified), "size" or "type".
#[derive(serde::Deserialize, Default, Clone)]
struct Sort {
    #[serde(default)]
    by: String,
    #[serde(default)]
    desc: bool,
}

/// Lists the images next to `path` (or inside it, if it is a folder), sorted.
#[tauri::command]
async fn list_folder(app: AppHandle, path: String, sort: Option<Sort>) -> Result<Folder, String> {
    slow(move || {
        let dates = cache_dir(&app, "dates").ok();
        let mut f = read_folder(&path, &sort.unwrap_or_default(), dates.as_deref())?;
        f.base = folderhost::base_for(&app, &f.folder);
        Ok(f)
    })
    .await
}

fn read_folder(path: &str, sort: &Sort, dates: Option<&Path>) -> Result<Folder, String> {
    let p = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    let (dir, target) = if p.is_dir() { (p.clone(), None) } else { (p.parent().map(Path::to_path_buf).ok_or("No folder")?, Some(p.clone())) };
    let mut files: Vec<Entry> = fs::read_dir(&dir)
        .map_err(|e| {
            // A folder that was deleted or renamed meanwhile is no problem.
            if e.kind() != std::io::ErrorKind::NotFound {
                note(Problem::Folder, &e);
            }
            e.to_string()
        })?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            if !is_image(&path) {
                return None;
            }
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            Some(Entry {
                stamp: stamp(&meta),
                name: e.file_name().to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                size: meta.len(),
                modified: mtime_ms(&meta),
            })
        })
        .collect();
    sort_files(&mut files, &dir, sort, dates);
    let index = target
        .and_then(|t| {
            // By name: every entry is in `dir`, and the full path may be spelt differently (/ or \).
            // A folder can hold a.jpg and A.jpg.
            let t = t.file_name()?.to_string_lossy();
            files.iter().position(|f| f.name == t).or_else(|| files.iter().position(|f| f.name.to_lowercase() == t.to_lowercase()))
        })
        .unwrap_or(0);
    Ok(Folder { folder: dir.to_string_lossy().into_owned(), files, index, base: None })
}

/// The files in this order of names. Those it hasn't got (just added) go last, by name.
fn as_listed(files: &mut [Entry], order: Vec<String>) {
    let pos: std::collections::HashMap<String, usize> = order.into_iter().enumerate().map(|(i, n)| (n.to_lowercase(), i)).collect();
    let mut placed: Vec<(usize, Entry)> = files.iter().map(|f| (pos.get(&f.name.to_lowercase()).copied().unwrap_or(usize::MAX), f.clone())).collect();
    placed.sort_by(|(i, a), (j, b)| i.cmp(j).then_with(|| shellorder::explorer_cmp(&a.name, &b.name)));
    for (f, (_, p)) in files.iter_mut().zip(placed) {
        *f = p;
    }
}

fn sort_files(files: &mut [Entry], dir: &Path, sort: &Sort, dates: Option<&Path>) {
    let by_name = |a: &Entry, b: &Entry| natord::compare_ignore_case(&a.name, &b.name);
    match sort.by.as_str() {
        "windows" => {
            as_listed(files, shellorder::explorer_order(&dir.to_string_lossy()).unwrap_or_default());
            return; // already in the order Explorer shows, whichever way that is
        }
        "modified" => files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| by_name(a, b))),
        "size" => files.sort_by(|a, b| a.size.cmp(&b.size).then_with(|| by_name(a, b))),
        "type" => files.sort_by(|a, b| ext_of(Path::new(&a.name)).cmp(&ext_of(Path::new(&b.name))).then_with(|| by_name(a, b))),
        "taken" => {
            let taken = dates_taken(files, dir, dates);
            let keys: Vec<String> = files.iter().zip(taken).map(|(f, t)| t.unwrap_or_else(|| exif_date(f.modified))).collect();
            let mut order: Vec<usize> = (0..files.len()).collect();
            order.sort_by(|&a, &b| keys[a].cmp(&keys[b]).then_with(|| by_name(&files[a], &files[b])));
            let sorted: Vec<Entry> = order.iter().map(|&i| Entry { ..files[i].clone() }).collect();
            files.clone_from_slice(&sorted);
        }
        _ => files.sort_by(by_name),
    }
    if sort.desc {
        files.reverse();
    }
}

/// Each file's date taken, read once: they're kept in a file for each folder in `dates`, as long as the picture's
/// path, time and size stay the same.
fn dates_taken(files: &[Entry], dir: &Path, dates: Option<&Path>) -> Vec<Option<String>> {
    use rayon::prelude::*;
    let keys: Vec<String> = files.iter().map(|f| key_of(&f.path, f.modified, f.size, "")).collect();
    let list = dates.map(|d| d.join(format!("{}.txt", key_of(&dir.to_string_lossy(), 0, 0, ""))));
    let text = list.as_deref().and_then(|l| fs::read_to_string(l).ok()).unwrap_or_default();
    let known: std::collections::HashMap<&str, &str> = text.lines().filter_map(|l| l.split_once(' ')).collect();
    let read = |f: &Entry| match trouble::inside(|| date_taken(Path::new(&f.path))) {
        Some(Ok(date)) => (date, true),
        _ => (None, false), // not now, but maybe next time
    };
    let all: Vec<(Option<String>, bool)> = files.par_iter().zip(&keys).map(|(f, k)| match known.get(k.as_str()) {
        Some(date) => (Some(date.to_string()).filter(|d| !d.is_empty()), true),
        None => read(f),
    }).collect();
    if let Some(list) = list {
        let new: String = keys.iter().zip(&all).filter(|(_, (_, sure))| *sure).map(|(k, (date, _))| format!("{k} {}\n", date.as_deref().unwrap_or(""))).collect();
        if new == text {
            used(&list, DAY * 30);
        } else {
            let _ = write_cache(&list, new.as_bytes());
        }
    }
    all.into_iter().map(|(date, _)| date).collect()
}

/// "Date taken" as EXIF writes it ("2024:07:01 18:30:05"), which sorts as text.
/// An error if the file can't be read now.
fn date_taken(p: &Path) -> std::io::Result<Option<String>> {
    use std::io::Read;
    let mut file = fs::File::open(p)?;
    if online_only(&file.metadata()?) {
        return Err(std::io::ErrorKind::Other.into());
    }
    // The EXIF block is near the start; reading a little avoids loading whole RAW files. In a JPEG it nearly
    // always comes first.
    let mut head = Vec::with_capacity(72 * 1024);
    file.by_ref().take(72 * 1024).read_to_end(&mut head)?;
    let jpeg = head.starts_with(&[0xFF, 0xD8]);
    if !jpeg || metadata::exif_in_start(&head).is_err() {
        file.take(440 * 1024).read_to_end(&mut head)?;
    }
    let ex = match jpeg {
        true => metadata::jpeg_exif(&head).and_then(|b| exif::Reader::new().read_raw(b.to_vec()).ok()),
        false => exif::Reader::new().read_from_container(&mut Cursor::new(&head)).ok(),
    };
    let find = |ex: exif::Exif| {
        let f = ex.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).or_else(|| ex.get_field(exif::Tag::DateTime, exif::In::PRIMARY))?;
        match &f.value {
            // Nothing but the date: 19 letters and digits at most.
            exif::Value::Ascii(v) => v.first().map(|s| String::from_utf8_lossy(s).trim().chars().filter(|c| !c.is_control()).take(19).collect::<String>()).filter(|s| s.len() >= 10),
            _ => None,
        }
    };
    Ok(ex.and_then(find))
}

/// How far the clock here is ahead of UTC at that time (seconds since 1970), summer time included.
#[cfg(windows)]
fn clock_ahead(secs: i64) -> i64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
    let utc = ((secs + 11_644_473_600) * 10_000_000) as u64;
    let file = FILETIME { dwLowDateTime: utc as u32, dwHighDateTime: (utc >> 32) as u32 };
    unsafe {
        let (mut there, mut here, mut back): (SYSTEMTIME, SYSTEMTIME, FILETIME) = std::mem::zeroed();
        if FileTimeToSystemTime(&file, &mut there) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &there, &mut here) == 0 || SystemTimeToFileTime(&here, &mut back) == 0 {
            return 0;
        }
        let local = u64::from(back.dwHighDateTime) << 32 | u64::from(back.dwLowDateTime);
        (local / 10_000_000) as i64 - (utc / 10_000_000) as i64
    }
}
#[cfg(not(windows))]
fn clock_ahead(_secs: i64) -> i64 {
    0
}

/// A modified time (ms since 1970, UTC) in the same form as an EXIF date, which is in the time of the place.
fn exif_date(ms: u64) -> String {
    let utc = (ms / 1000) as i64;
    let secs = utc + clock_ahead(utc);
    let days = secs.div_euclid(86400);
    let secs = secs.rem_euclid(86400);
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if mo <= 2 { 1 } else { 0 };
    format!("{y:04}:{mo:02}:{d:02} {h:02}:{m:02}:{s:02}")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    size: u64,
    modified: u64,
    created: u64,
    exif: Vec<(String, String)>,
}

/// File details plus the handful of EXIF fields people actually look at.
#[tauri::command]
async fn file_info(path: String) -> Result<Info, String> {
    slow(move || read_info(path)).await
}

fn read_info(path: String) -> Result<Info, String> {
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    let created = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut exif_rows = Vec::new();
    // Some formats are read whole.
    if let Some(file) = (meta.len() <= MAX_FILE).then(|| fs::File::open(&path).ok()).flatten() {
        let ex = exif::Reader::new().read_from_container(&mut BufReader::new(file)).ok();
        if let Some(ex) = ex.filter(|ex| !kept::huge_text(ex.buf())) {
            if let Some(v) = gps_text(&ex) {
                exif_rows.push(("Location".into(), v));
            }
            use exif::{In, Tag};
            let get = |t: Tag| ex.get_field(t, In::PRIMARY).map(|f| f.display_value().with_unit(&ex).to_string().trim_matches('"').trim().to_string());
            let make = get(Tag::Make).unwrap_or_default();
            let model = get(Tag::Model).unwrap_or_default();
            let camera = if model.to_lowercase().starts_with(&make.to_lowercase()) || make.is_empty() { model } else { format!("{make} {model}") };
            if !camera.trim().is_empty() {
                exif_rows.push(("Camera".into(), camera.trim().to_string()));
            }
            if let Some(v) = get(Tag::LensModel) {
                exif_rows.push(("Lens".into(), v));
            }
            let parts: Vec<String> = [get(Tag::FNumber), get(Tag::ExposureTime), get(Tag::PhotographicSensitivity).map(|v| format!("ISO {v}"))]
                .into_iter()
                .flatten()
                .collect();
            if !parts.is_empty() {
                exif_rows.push(("Exposure".into(), parts.join("  ")));
            }
            if let Some(v) = get(Tag::FocalLength) {
                exif_rows.push(("Focal length".into(), v));
            }
            if let Some(v) = get(Tag::DateTimeOriginal) {
                exif_rows.push(("Taken".into(), v));
            }
        }
    }
    Ok(Info { size: meta.len(), modified: mtime_ms(&meta), created, exif: exif_rows })
}

/// "51.50722, -0.12750" from the GPS fields, if the photo has them.
fn gps_text(ex: &exif::Exif) -> Option<String> {
    use exif::{In, Tag, Value};
    let coord = |t: Tag, r: Tag| -> Option<f64> {
        let Value::Rational(v) = &ex.get_field(t, In::PRIMARY)?.value else { return None };
        if v.len() < 3 {
            return None;
        }
        let deg = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
        let neg = matches!(&ex.get_field(r, In::PRIMARY)?.value, Value::Ascii(s) if s.first().map_or(false, |s| s.starts_with(b"S") || s.starts_with(b"W")));
        deg.is_finite().then_some(if neg { -deg } else { deg })
    };
    let lat = coord(Tag::GPSLatitude, Tag::GPSLatitudeRef)?;
    let lon = coord(Tag::GPSLongitude, Tag::GPSLongitudeRef)?;
    Some(format!("{lat:.5}, {lon:.5}"))
}

fn cache_home(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_cache_dir().map_err(|e| e.to_string())
}

fn cache_dir(app: &AppHandle, sub: &str) -> Result<PathBuf, String> {
    let d = cache_home(app)?.join(sub);
    fs::create_dir_all(&d).map_err(cache_failed)?;
    Ok(d)
}

fn cache_failed(e: std::io::Error) -> String {
    trouble::is_told();
    note(Problem::Cache, &e);
    e.to_string()
}

fn cache_key(path: &str, meta: &fs::Metadata, extra: &str) -> String {
    key_of(path, mtime_ms(meta), meta.len(), extra)
}

fn key_of(path: &str, modified: u64, size: u64, extra: &str) -> String {
    let mut h = DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    modified.hash(&mut h);
    size.hash(&mut h);
    extra.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Marks a cached file as used, so `tidy` keeps it. Only now and then: it costs a write.
fn used(p: &Path, every: Duration) {
    let old = fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > every);
    if old {
        let _ = fs::File::options().write(true).open(p).and_then(|f| f.set_modified(SystemTime::now()));
    }
}

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

/// Removes cached files not used for `days`, then the longest unused until the rest fit in `most`
/// bytes. Anything used today stays: it may be on screen.
fn tidy(dir: &Path, most: u64, days: u32) {
    let mut files: Vec<(Duration, u64, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().ok()?.elapsed().unwrap_or_default(), m.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut total = 0;
    for (age, size, path) in files {
        total += size;
        // A .tmp is a write that never finished.
        if age > DAY && (total > most || age > DAY * days || ext_of(&path) == "tmp") && fs::remove_file(&path).is_ok() {
            total -= size;
        }
    }
}

/// The small JPEG most cameras and phones embed in EXIF; far faster than decoding the full image.
fn embedded_thumbnail(bytes: &[u8]) -> Option<DynamicImage> {
    // Only from a real JPEG, whatever the file is called: there it's 64 KB at most.
    let ex = exif::Reader::new().read_raw(metadata::jpeg_exif(bytes)?.to_vec()).ok()?;
    use exif::{In, Tag};
    let off = ex.get_field(Tag::JPEGInterchangeFormat, In::THUMBNAIL)?.value.get_uint(0)? as usize;
    let len = ex.get_field(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)?.value.get_uint(0)? as usize;
    let data = ex.buf().get(off..off.checked_add(len)?)?;
    // A thumbnail is small. One that claims otherwise isn't worth the memory.
    let mut thumb = pixels::decode(data, 64 << 20).ok()?.img;
    // Reject letterboxed thumbnails (a 4:3 thumb for a 3:2 photo has black bars).
    let w = ex.get_field(Tag::PixelXDimension, In::PRIMARY).and_then(|f| f.value.get_uint(0));
    let h = ex.get_field(Tag::PixelYDimension, In::PRIMARY).and_then(|f| f.value.get_uint(0));
    if let (Some(w), Some(h)) = (w, h) {
        let main = w as f32 / h.max(1) as f32;
        let t = thumb.width() as f32 / thumb.height().max(1) as f32;
        if (main - t).abs() / main > 0.03 {
            return None;
        }
    } else {
        return None;
    }
    let o = ex.get_field(Tag::Orientation, In::PRIMARY).and_then(|f| f.value.get_uint(0)).unwrap_or(1) as u8;
    if let Some(o) = image::metadata::Orientation::from_exif(o) {
        thumb.apply_orientation(o);
    }
    Some(thumb)
}

/// Returns a path to a small JPEG for the filmstrip, cached by path + modified time + size.
/// Formats the webview draws but we can't decode (SVG, AVIF) return the original path.
#[tauri::command]
async fn thumbnail(app: AppHandle, path: String) -> Result<String, String> {
    slow(move || {
        let ext = ext_of(Path::new(&path));
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        // Scrolling along a folder shouldn't download it.
        if online_only(&meta) {
            return Err(tr("This file is only online.").into());
        }
        if matches!(ext.as_str(), "svg" | "avif") {
            return Ok(path);
        }
        let out = cache_dir(&app, "thumbs")?.join(thumb_name(&path, &meta));
        if out.exists() {
            used(&out, DAY * 30);
            return Ok(out.to_string_lossy().into_owned());
        }
        let Picture { img, icc, .. } = glance(&app, Path::new(&path), &meta)?;
        // Never made larger: a small icon stays sharp.
        let t = if img.width() > 240 || img.height() > 168 { img.thumbnail(240, 168) } else { img };
        let mut jpg = Vec::new();
        pixels::encode(&DynamicImage::ImageRgb8(flatten(&t)), JpegEncoder::new_with_quality(&mut jpg, 82), icc.filter(|i| i.len() < 10_000), None)?;
        write_cache(&out, &jpg)?;
        Ok(out.to_string_lossy().into_owned())
    })
    .await
}

/// The picture for a thumbnail, from whatever is quickest to read.
fn glance(app: &AppHandle, path: &Path, meta: &fs::Metadata) -> Result<Picture, String> {
    let ext = ext_of(path);
    let mut source = path.to_path_buf();
    if is_heif(&ext) || is_raw(&ext) {
        let made = converted(app, path, meta, "jpg")?;
        if made.exists() {
            source = made;
        } else if is_heif(&ext) {
            return wic::decode(path).map_err(|e| codec_error(&ext, e));
        } else {
            let bytes = read_image(path)?;
            let jpeg = match rawpreview::small_jpeg(&bytes) {
                Some(small) => turned(&bytes[small], rawpreview::orientation(&bytes))?,
                None => raw_preview(path, &bytes)?,
            };
            return pixels::decode(&jpeg, pixels::GLANCED);
        }
    }
    if is_jpeg(&ext_of(&source)) {
        // The small picture is near the start. Only without one is the whole photo read.
        if let Some(img) = file_start(&source, 128 << 10).ok().and_then(|b| embedded_thumbnail(&b)) {
            return Ok(Picture { img, icc: None, exif: None, room: pixels::Room::take(0) });
        }
    }
    pixels::decode(&read_image(&source)?, pixels::GLANCED)
}

fn file_start(p: &Path, most: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut b = Vec::new();
    fs::File::open(p)?.take(most).read_to_end(&mut b)?;
    Ok(b)
}

/// Composites transparent pixels over the filmstrip's thumbnail grey so they don't turn black.
fn flatten(img: &DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    let (bg_r, bg_g, bg_b) = (0x2a_u32, 0x2d_u32, 0x32_u32);
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as u32;
        let mix = |c: u8, bg: u32| ((c as u32 * a + bg * (255 - a)) / 255) as u8;
        image::Rgb([mix(p[0], bg_r), mix(p[1], bg_g), mix(p[2], bg_b)])
    })
}

/// For formats the webview can't draw, a copy it can, made once and cached: TIFF as PNG, HEIC as
/// JPEG (through Windows' own codecs), RAW as the JPEG preview the camera embedded. Other
/// formats return their own path.
#[tauri::command]
async fn viewable(app: AppHandle, path: String) -> Result<String, String> {
    slow(move || viewable_path(&app, Path::new(&path)).map(|p| p.to_string_lossy().into_owned()))
        .await
}

/// Where the copy of `path` the webview can draw is kept.
fn converted(app: &AppHandle, path: &Path, meta: &fs::Metadata, kind: &str) -> Result<PathBuf, String> {
    Ok(cache_dir(app, "converted")?.join(converted_name(&path.to_string_lossy(), meta, kind)))
}

fn thumb_name(path: &str, meta: &fs::Metadata) -> String {
    format!("{}.jpg", cache_key(path, meta, "t2"))
}
fn converted_name(path: &str, meta: &fs::Metadata, kind: &str) -> String {
    format!("{}.{kind}", cache_key(path, meta, "v4"))
}

/// Removes the copies of this picture that Gazou made to show it.
fn forget_copies(cache: &Path, path: &str, meta: &fs::Metadata) {
    let _ = fs::remove_file(cache.join("thumbs").join(thumb_name(path, meta)));
    for kind in ["png", "jpg"] {
        let _ = fs::remove_file(cache.join("converted").join(converted_name(path, meta, kind)));
    }
}

/// After a change: where times are kept coarsely (FAT32: 2 s), the changed file can look like the one before it,
/// and would be shown with that one's copies.
fn changed(cache: &Path, path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        forget_copies(cache, &path.to_string_lossy(), &meta);
    }
}

/// Deletes a picture with `gone`, and the copies of it too.
fn deleting(cache: &Path, path: &str, gone: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let meta = fs::metadata(path);
    gone()?;
    if let Ok(meta) = meta {
        forget_copies(cache, path, &meta);
    }
    Ok(())
}

fn viewable_path(app: &AppHandle, path: &Path) -> Result<PathBuf, String> {
    let ext = ext_of(path);
    let kind = match ext.as_str() {
        "tif" | "tiff" => "png",
        e if is_heif(e) || is_raw(e) => "jpg",
        _ => return Ok(path.to_path_buf()),
    };
    let meta = fs::metadata(path).map_err(|e| cant("open", e, path))?;
    let out = converted(app, path, &meta, kind)?;
    if out.exists() {
        used(&out, HOUR);
        return Ok(out);
    }
    let bytes: Vec<u8> = if kind == "png" {
        let Picture { img, icc, room: _room, .. } = pixels::decode(&read_image(path)?, pixels::OPENED)?;
        let mut png = Vec::new();
        pixels::encode(&img, PngEncoder::new(&mut png), icc, None)?;
        png
    } else if is_raw(&ext) {
        raw_preview(path, &read_image(path)?)?
    } else {
        jpeg_of(wic::decode(path).map_err(|e| codec_error(&ext, e))?)?
    };
    write_cache(&out, &bytes)?;
    Ok(out)
}

fn jpeg_of(p: Picture) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    pixels::encode(&DynamicImage::ImageRgb8(p.img.to_rgb8()), JpegEncoder::new_with_quality(&mut out, 92), p.icc, None)?;
    Ok(out)
}

/// The largest JPEG preview in a RAW file, turned the way the camera says. Falls back to Windows'
/// Raw Image Extension when the file has no usable preview.
fn raw_preview(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, String> {
    match rawpreview::largest_jpeg(bytes).filter(|(w, h, _)| (*w).max(*h) >= 1000) {
        Some((_, _, range)) => turned(&bytes[range], rawpreview::orientation(bytes)),
        None => jpeg_of(wic::decode(path).map_err(|e| codec_error(&ext_of(path), e))?),
    }
}

/// A RAW file's preview, turned as the RAW says. The preview's own EXIF (if any) may not say how
/// the camera was held.
fn turned(jpeg: &[u8], o: Option<u16>) -> Result<Vec<u8>, String> {
    let Some(o) = o else { return Ok(jpeg.to_vec()) };
    if let Some(out) = orient::with_orientation(jpeg, o) {
        return Ok(out);
    }
    let mut p = pixels::decode(jpeg, pixels::GLANCED)?;
    if let Some(o) = image::metadata::Orientation::from_exif(o as u8) {
        p.img.apply_orientation(o);
    }
    jpeg_of(p)
}

/// Explains a codec Windows doesn't have.
fn codec_error(ext: &str, e: String) -> String {
    if is_heif(ext) {
        // Often the HEIF extension is there but not HEVC, and decoding fails with some other error.
        return match e == "missing" {
            true => tr("To show HEIC photos, Windows needs the HEIF Image Extensions and HEVC Video Extensions from the Microsoft Store.").into(),
            false => fill("To show HEIC photos, Windows needs the HEIF Image Extensions and HEVC Video Extensions from the Microsoft Store. (Windows said: {e})", &[("e", &e)]),
        };
    }
    if e != "missing" {
        return fill("Can't open this file. {e}", &[("e", &e)]);
    }
    tr("This RAW file has no preview Gazou can show. Windows' Raw Image Extension (Microsoft Store) can open it.").into()
}

/// Opens the Microsoft Store page for a codec Windows is missing.
#[tauri::command]
fn open_store(codec: String) -> Result<(), String> {
    let id = match codec.as_str() {
        "heif" => "9PMMSR1CGPWG",
        "hevc" => "9N4WGH0Z6VHQ",
        "raw" => "9NCTDW2W1BH8",
        _ => return Err("Unknown codec".into()),
    };
    trouble::open(std::process::Command::new(windows_exe(r"System32\rundll32.exe")).args(["url.dll,FileProtocolHandler", &format!("ms-windows-store://pdp/?ProductId={id}")]))
}

/// Writes a cache file whole or not at all (a half-written one would be served as if it were
/// done), under a temporary name of its own so two requests for the same file can't collide.
fn write_cache(path: &Path, bytes: &[u8]) -> Result<(), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{n}.tmp", std::process::id()));
    let full = |e| {
        let _ = fs::remove_file(&tmp);
        cache_failed(e)
    };
    fs::write(&tmp, bytes).map_err(full)?;
    if let Err(e) = fs::rename(&tmp, path) {
        // Another request wrote it first: that copy is just as good.
        match path.exists() {
            true => drop(fs::remove_file(&tmp)),
            false => return Err(full(e)),
        }
    }
    Ok(())
}

/// Writes next to the target, then puts the new file in its place, so a crash never leaves half a
/// file. The file's created date, permissions and "from the internet" mark stay. With `replace`,
/// a file that has gone meanwhile (moved or deleted) isn't made again.
fn write_atomic(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    write_checked(path, bytes, replace, None)
}

fn write_checked(path: &Path, bytes: &[u8], replace: bool, expected: Option<&str>) -> Result<(), String> {
    write_with(path, bytes, replace, expected, swap)
}

fn write_with(path: &Path, bytes: &[u8], replace: bool, expected: Option<&str>, swap: impl Fn(&Path, &Path, &Path) -> std::io::Result<()>) -> Result<(), String> {
    use std::io::Write;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // Through a link, the real file is changed and the link stays.
    let linked = fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    let real = if linked { fs::canonicalize(path).map_err(|e| cant("save", e, path))? } else { path.to_path_buf() };
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = real.with_file_name(format!("~{}-{n}.gazou-tmp", std::process::id()));
    let old = tmp.with_extension("gazou-old");
    // Don't clean up someone else's file on a name collision.
    let mut f = fs::File::create_new(&tmp).map_err(|e| cant("save", e, path))?;
    let write = || {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if expected.is_some_and(|s| !still_original(&real, s)) {
            return Err(std::io::Error::other(tr(CHANGED)));
        }
        if !real.try_exists()? {
            return if replace { Err(std::io::ErrorKind::NotFound.into()) } else { fs::rename(&tmp, &real) };
        }
        let Err(e) = swap(&real, &tmp, &old) else { return Ok(()) };
        if real.try_exists()? {
            return match expected.is_some_and(|s| !still_original(&real, s)) {
                true => Err(std::io::Error::other(tr("The picture changed. Use Save as."))),
                false => fs::rename(&tmp, &real),
            };
        }
        // Windows stopped halfway: the name is empty. The original goes back, or else the new one takes its place.
        if old.exists() {
            fs::rename(&old, &real)?;
            return Err(e);
        }
        // Not Windows, someone deleted it.
        if e.kind() == std::io::ErrorKind::NotFound { Err(e) } else { fs::rename(&tmp, &real) }
    };
    write().map_err(|e| {
        // With nothing under the name, these may be all that's left of the picture.
        let lost = !matches!(real.try_exists(), Ok(true)) && e.kind() != std::io::ErrorKind::NotFound;
        if lost && (old.exists() || tmp.exists()) {
            note(Problem::Save, &e);
            let left = if old.exists() { &old } else { &tmp };
            return fill("Can't save {name}. Windows stopped halfway. The picture is now called {new}, in the same folder.", &[("name", &name_of(path)), ("new", &name_of(left))]);
        }
        let _ = fs::remove_file(&tmp);
        // Without Windows' number the file was moved or deleted meanwhile, which is no problem.
        if e.raw_os_error().is_some() {
            note(Problem::Save, &e);
        }
        cant("save", e, path)
    })
}

/// Puts `new` in `old`'s place, keeping what Windows knows about `old`. Not every drive can. If it stops halfway,
/// the old one is at `aside`.
#[cfg(windows)]
fn swap(old: &Path, new: &Path, aside: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_ACL_ERRORS, REPLACEFILE_IGNORE_MERGE_ERRORS};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let flags = REPLACEFILE_IGNORE_MERGE_ERRORS | REPLACEFILE_IGNORE_ACL_ERRORS;
    if unsafe { ReplaceFileW(wide(old).as_ptr(), wide(new).as_ptr(), wide(aside).as_ptr(), flags, std::ptr::null(), std::ptr::null()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    // An antivirus may be looking at it just now.
    for wait in [0, 20, 100, 400] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        if fs::remove_file(aside).is_ok() {
            break;
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn swap(_old: &Path, _new: &Path, _aside: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// "Can't open fox.png. …": what went wrong, in plain words. `what` is "open" or "save".
fn cant(what: &str, e: std::io::Error, path: &Path) -> String {
    let name = name_of(path);
    match e.kind() {
        std::io::ErrorKind::PermissionDenied if what == "save" => fill("Can't save {name}. The file is read-only or in use.", &[("name", &name)]),
        std::io::ErrorKind::PermissionDenied => fill("Can't open {name}. Windows didn't allow it, or another app is using it.", &[("name", &name)]),
        std::io::ErrorKind::NotFound => fill("{name} is no longer there.", &[("name", &name)]),
        _ if what == "save" => fill("Can't save {name}. {e}", &[("name", &name), ("e", &e)]),
        _ => fill("Can't open {name}. {e}", &[("name", &name), ("e", &e)]),
    }
}

fn format_for(ext: &str) -> Option<ImageFormat> {
    Some(match ext {
        "jpg" | "jpeg" | "jfif" | "jpe" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "webp" => ImageFormat::WebP,
        "bmp" | "dib" => ImageFormat::Bmp,
        "tif" | "tiff" => ImageFormat::Tiff,
        "ico" => ImageFormat::Ico,
        _ => return None,
    })
}

/// "a JPEG": only English needs the little word.
fn a_kind(kind: &str) -> String {
    match words::lang() {
        words::Lang::En if kind == "AVIF" => format!("an {kind}"),
        words::Lang::En => format!("a {kind}"),
        _ => kind.into(),
    }
}

/// Is the file what its name says? If not, writing it by its name would lose what the name doesn't tell, the
/// frames of a GIF called .png for example. One that can't be recognized is left to the decoder.
fn as_named(ext: &str, bytes: &[u8]) -> Result<(), String> {
    match image::guess_format(bytes) {
        Ok(f) if Some(f) != format_for(ext) => {
            let kind = match f {
                ImageFormat::Jpeg => "JPEG",
                ImageFormat::Png => "PNG",
                ImageFormat::Gif => "GIF",
                ImageFormat::WebP => "WebP",
                ImageFormat::Tiff => "TIFF",
                ImageFormat::Bmp => "BMP",
                ImageFormat::Avif => "AVIF",
                _ => return Err(tr("This file is really another kind of picture. Use Save as.").into()),
            };
            Err(fill("This file is really {kind}. Use Save as.||{kind}: JPEG, PNG, WebP…", &[("kind", &a_kind(kind))]))
        }
        _ => Ok(()),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    stamp: String,
    size: u64,
    modified: u64,
    lossless: bool,
}

fn saved(path: &Path, lossless: bool) -> Result<Saved, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    Ok(Saved { stamp: stamp(&meta), size: meta.len(), modified: mtime_ms(&meta), lossless })
}

/// Rotates the file on disk by quarter turns (positive = clockwise).
/// JPEG and TIFF: only the orientation tag changes, so nothing in the file is lost. PNG/BMP/WebP:
/// pixels are rotated and re-encoded losslessly. GIF/SVG/AVIF/ICO: refused.
#[tauri::command]
async fn rotate_file(app: AppHandle, path: String, turns: i32) -> Result<Saved, String> {
    slow(move || {
        let done = turn_file(&path, turns)?;
        changed(&cache_home(&app)?, Path::new(&path));
        Ok(done)
    })
    .await
}

fn turn_file(path: &str, turns: i32) -> Result<Saved, String> {
    let p = PathBuf::from(path);
    require_image(&p)?;
    let ext = ext_of(&p);
    let bytes = read_image(&p).map_err(unreadable(&p))?;
    let turns = turns.rem_euclid(4);
    let tagged = match ext.as_str() {
        e if is_jpeg(e) => Some(orient::rotate(&bytes, turns)),
        "tif" | "tiff" => Some(orient::turn_tiff(&bytes, |o| orient::compose(o, turns))),
        _ => None,
    };
    let out = match tagged {
        Some(Some(out)) => out,
        Some(None) => return Err(tr("This file can't be rotated without losing part of it, so it wasn't changed.").into()),
        None => {
            match ext.as_str() {
                "png" | "bmp" | "dib" | "webp" => {}
                "gif" => return Err(tr("Rotating GIFs isn't supported yet.").into()),
                _ => return Err(fill("Rotating .{ext} files isn't supported.", &[("ext", &ext)])),
            }
            as_named(&ext, &bytes)?;
            if pixels::holds_more(&ext, &bytes) {
                return Err(tr("Rotating animated images isn't supported yet.").into());
            }
            let Picture { img, icc, exif, room: _room } = pixels::decode(&bytes, pixels::OPENED).map_err(unworkable)?;
            let img = rotate_pixels(img, turns);
            let (w, h) = (img.width(), img.height());
            let mut out = Vec::new();
            match ext.as_str() {
                "png" => {
                    pixels::encode(&img, PngEncoder::new(&mut out), None, None).map_err(unworkable)?;
                    pixels::keep_png_info(&bytes, out, turns % 2 == 1)
                }
                "webp" => {
                    let exif = exif.and_then(|mut e| metadata::upright(&mut e).map(|_| e));
                    pixels::encode(&img, WebPEncoder::new_lossless(&mut out), icc, exif).map_err(unworkable)?;
                    kept::keep(&ext, &bytes, out, w, h)
                }
                _ => {
                    img.write_to(&mut Cursor::new(&mut out), ImageFormat::Bmp).map_err(|e| unworkable(e.to_string()))?;
                    kept::keep(&ext, &bytes, out, w, h)
                }
            }
        }
    };
    write_atomic(&p, &out, true)?;
    saved(&p, true)
}

fn rotate_pixels(img: DynamicImage, turns: i32) -> DynamicImage {
    match turns {
        1 => img.rotate90(),
        2 => img.rotate180(),
        3 => img.rotate270(),
        _ => img,
    }
}

fn header_path(req: &Request) -> Result<PathBuf, String> {
    let raw = req.headers().get("path").and_then(|v| v.to_str().ok()).ok_or("Missing path")?;
    Ok(PathBuf::from(percent_decode(raw)))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Serialize)]
struct Loss {
    lost: Vec<&'static str>,
    /// The page sends a PNG then, so that this stays exact too.
    lossless: bool,
}

/// What saving an edited picture over this file would lose (see `kept`). The page asks before it does that.
#[tauri::command]
async fn would_lose(path: String, stamp: String) -> Result<Loss, String> {
    slow(move || {
        let p = Path::new(&path);
        if !still_original(p, &stamp) {
            return Err(tr(CHANGED).into());
        }
        let (ext, old) = (ext_of(p), read_image(p)?);
        may_replace(&ext, &old)?;
        Ok(Loss { lost: kept::lost(&ext, &old), lossless: ext == "webp" && kept::webp_lossless(&old) })
    })
    .await
}

const CHANGED: &str = key("The picture changed or moved. Use Save as to keep your edits.");

fn may_replace(ext: &str, old: &[u8]) -> Result<(), String> {
    as_named(ext, old)?;
    // Saving over an animation or a TIFF with pages would keep only the one picture.
    match pixels::holds_more(ext, old) {
        true => Err(tr("This file holds more than one picture, and saving would keep only this one. Use Save as instead.").into()),
        false => Ok(()),
    }
}

/// Saves encoded bytes from the editor (the canvas does the encoding, so what you see is what is saved).
/// Formats the canvas can't encode (BMP, TIFF, ICO) arrive as PNG and are converted here.
#[tauri::command]
async fn save_image(app: AppHandle, request: Request<'_>) -> Result<Saved, String> {
    let path = header_path(&request)?;
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    // The file the edit started from, whose photo information (EXIF) the saved JPEG keeps.
    let source = header("source").map(PathBuf::from);
    let expected = header("stamp").unwrap_or_default();
    let keep = metadata::Keep::parse(&header("meta").unwrap_or_default());
    let agreed = header("agreed").is_some();
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("Expected image bytes".into()) };
    let data = data.clone();
    slow(move || {
        let done = save_to(&path, source, &expected, keep, agreed, data)?;
        changed(&cache_home(&app)?, &path);
        Ok(done)
    })
    .await
}

fn save_to(path: &Path, source: Option<PathBuf>, expected: &str, keep: metadata::Keep, agreed: bool, data: Vec<u8>) -> Result<Saved, String> {
    let ext = ext_of(path);
    if !SAVEABLE.contains(&ext.as_str()) {
        return Err(tr("Gazou can't save that file type.").into());
    }
    let replacing = source.as_deref().is_some_and(|s| same_place(s, path));
    let source = source.filter(|s| still_original(s, expected));
    if replacing && source.is_none() {
        return Err(tr(CHANGED).into());
    }
    let old = if replacing {
        let old = read_image(path)?;
        may_replace(&ext, &old)?;
        // The page has asked before this.
        if !agreed && !kept::lost(&ext, &old).is_empty() {
            return Err(tr("Saving over this file would lose part of what is in it. Use Save as instead.").into());
        }
        Some(old)
    } else {
        None
    };
    let size = |b: &[u8]| image::ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok();
    let made = size(&data);
    let mut bytes = match ext.as_str() {
        "bmp" | "dib" | "tif" | "tiff" | "ico" => {
            let Picture { img, room: _room, .. } = pixels::decode(&data, pixels::OPENED).map_err(unworkable)?;
            let img = if ext == "ico" && img.width().max(img.height()) > 256 { img.thumbnail(256, 256) } else { img };
            let mut out = Cursor::new(Vec::new());
            img.write_to(&mut out, format_for(&ext).unwrap()).map_err(|e| unworkable(e.to_string()))?;
            out.into_inner()
        }
        "jpg" | "jpeg" | "jfif" | "jpe" => match source.as_deref().map(source_exif) {
            Some(exif) => {
                let (w, h) = jpeg_size(&data).unwrap_or((0, 0));
                metadata::carry(exif.as_deref(), data, keep, w, h)
            }
            None => data,
        },
        "webp" if image::guess_format(&data).ok() == Some(ImageFormat::Png) => {
            let Picture { img, room: _room, .. } = pixels::decode(&data, pixels::OPENED).map_err(unworkable)?;
            let mut out = Vec::new();
            pixels::encode(&img, WebPEncoder::new_lossless(&mut out), None, None).map_err(unworkable)?;
            out
        }
        _ => data,
    };
    if let (Some(old), Some((w, h)), metadata::Keep::All) = (old, made, keep) {
        bytes = kept::keep(&ext, &old, bytes, w, h);
        if size(&bytes) != made {
            return Err(unworkable(tr("The picture couldn't be put together, so the file wasn't changed. Use Save as instead.").into()));
        }
    }
    write_checked(path, &bytes, replacing, replacing.then_some(expected))?;
    saved(path, false)
}

/// The EXIF block of the image at `p` (JPEG, HEIC, PNG or WebP), if it has one. Not from a TIFF or
/// a RAW: there the "EXIF" is the file itself, with the picture as it was before editing.
fn source_exif(p: &Path) -> Option<Vec<u8>> {
    let ext = ext_of(p);
    if matches!(ext.as_str(), "tif" | "tiff") || is_raw(&ext) {
        return None;
    }
    if is_jpeg(&ext) {
        let bytes = read_image(p).ok()?;
        return metadata::jpeg_exif(&bytes).map(<[u8]>::to_vec);
    }
    use std::io::Read;
    let mut head = Vec::new();
    fs::File::open(p).ok()?.take(4 << 20).read_to_end(&mut head).ok()?;
    let ex = exif::Reader::new().read_from_container(&mut Cursor::new(&head)).ok()?;
    (ex.buf().len() < 60_000).then(|| ex.buf().to_vec())
}

/// Width and height from a JPEG's frame header.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut pos = 2;
    while pos + 9 < b.len() && b[pos] == 0xFF {
        let m = b[pos + 1];
        let len = u16::from_be_bytes([b[pos + 2], b[pos + 3]]) as usize;
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let h = u16::from_be_bytes([b[pos + 5], b[pos + 6]]) as u32;
            let w = u16::from_be_bytes([b[pos + 7], b[pos + 8]]) as u32;
            return Some((w, h));
        }
        pos += 2 + len;
    }
    None
}

/// "no-bin" when the drive has no Recycle Bin: nothing is deleted, and the page asks what to do.
#[tauri::command]
async fn delete_to_trash(app: AppHandle, path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    let cache = cache_home(&app)?;
    alone(move || deleting(&cache, &path, || {
        trash::delete(&path).map_err(|e| {
            let why = e.to_string();
            match why.contains("Recycle Bin is not available") {
                true => "no-bin".into(),
                // It may be gone already.
                false if fs::symlink_metadata(&path).is_err() => why,
                false => bin_failed(bin_number(&e), why),
            }
        })
    }))
    .await
}

/// Windows' own number for what the Recycle Bin said. Its text can hold a file's name.
fn bin_number(e: &trash::Error) -> Detail {
    match e {
        trash::Error::Os { code, .. } => Detail::System(*code),
        _ => Detail::None,
    }
}

/// Moves an image into `folder` (made if needed) and returns its new path. Never replaces a file:
/// a name that's taken gets " (2)", " (3)"… Moves between drives copy, then remove the original.
#[tauri::command]
async fn move_to_folder(path: String, folder: String) -> Result<String, String> {
    slow(move || {
        let from = PathBuf::from(&path);
        require_image(&from)?;
        let dir = PathBuf::from(&folder);
        if !dir.is_absolute() {
            return Err(tr("Choose a full folder path.").into());
        }
        fs::create_dir_all(&dir).map_err(|e| {
            note(Problem::Move, &e);
            fill("Couldn't make the folder {folder}: {e}", &[("folder", &dir.display()), ("e", &e)])
        })?;
        let to = free_name(&dir, &from)?;
        if from.parent().map(|d| same_place(d, &dir)).unwrap_or(false) && from.file_name() == to.file_name() {
            return Ok(path);
        }
        move_new(&from, &to).map_err(|e| move_error(e, &from))?;
        // Windows can finish a cross-drive copy but leave the original in place.
        if !matches!(from.try_exists(), Ok(false)) {
            return Err(tr("The copy was made, but the original may still be there. Check both folders.").into());
        }
        Ok(to.to_string_lossy().into_owned())
    })
    .await
}

// Another Gazou may have picked the same free name. Never replace its picture.
fn move_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_COPY_ALLOWED, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (src, dst) = (wide(from), wide(to));
    if unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[test]
fn two_windows_picking_the_same_name_keep_both_pictures() {
    let dir = std::env::temp_dir().join(format!("gazou-move-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let (a, b) = (dir.join("one.jpg"), dir.join("two.jpg"));
    fs::write(&a, b"first").unwrap();
    fs::write(&b, b"second").unwrap();
    assert!(move_new(&a, &b).is_err());
    assert_eq!(fs::read(a).unwrap(), b"first");
    assert_eq!(fs::read(b).unwrap(), b"second");
    let _ = fs::remove_dir_all(&dir); // kept only when the test fails, to look at
}

fn move_error(e: std::io::Error, path: &Path) -> String {
    if e.kind() != std::io::ErrorKind::NotFound {
        note(Problem::Move, &e);
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match e.raw_os_error() {
        Some(32) | Some(33) => fill("Can't move {name}: another app is using it.", &[("name", &name)]),
        Some(5) => fill("Can't move {name}: Windows didn't allow it (read-only or protected).", &[("name", &name)]),
        _ => fill("Can't move {name}: {e}", &[("name", &name), ("e", &e)]),
    }
}

fn same_place(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
    real(a) == real(b)
}

/// `from`'s name in `dir`, or the first free "name (n).ext" if it's taken.
fn free_name(dir: &Path, from: &Path) -> Result<PathBuf, String> {
    let name = from.file_name().ok_or("No file name")?;
    let first = dir.join(name);
    if !first.exists() || from.parent().map(|d| same_place(d, dir)).unwrap_or(false) {
        return Ok(first);
    }
    let stem = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).ok_or_else(|| tr("Too many files with that name").into())
}

/// Puts the most recently deleted copy of `path` back from the Recycle Bin.
#[tauri::command]
async fn restore_from_trash(path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    alone(move || restore(path)).await
}

fn restore(path: String) -> Result<(), String> {
    #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
    {
        // Compare full, real paths: Gazou may have been given a short (8.3) or differently cased
        // path, while the Recycle Bin records the long one.
        let target = PathBuf::from(&path);
        let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
        let name = target.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let folder = real(target.parent().unwrap_or(Path::new("")));
        let failed = |e: trash::Error| bin_failed(bin_number(&e), format!("{e:?}"));
        let items = trash::os_limited::list().map_err(failed)?;
        let item = items
            .into_iter()
            .filter(|i| i.name.to_string_lossy().to_lowercase() == name && real(&i.original_parent) == folder)
            .max_by_key(|i| i.time_deleted)
            .ok_or_else(|| tr("Couldn't find it in the Recycle Bin."))?;
        trash::os_limited::restore_all([item]).map_err(failed)?;
        Ok(())
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = path;
        Err(tr("Undo isn't available here.").into())
    }
}

#[tauri::command(async)]
fn delete_permanently(app: AppHandle, path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    deleting(&cache_home(&app)?, &path, || {
        fs::remove_file(&path).map_err(|e| {
            if e.kind() != std::io::ErrorKind::NotFound {
                note(Problem::Delete, &e);
            }
            e.to_string()
        })
    })
}

#[tauri::command]
async fn copy_image(app: AppHandle, path: String) -> Result<(), String> {
    slow(move || {
        let read = || pixels::decode(&read_image(&viewable_path(&app, Path::new(&path))?)?, pixels::OPENED);
        clipboard_image(read().map_err(unreadable(Path::new(&path)))?.img)
    })
    .await
}

fn clipboard_failed(e: arboard::Error) -> String {
    note(Problem::Clipboard, Detail::None);
    e.to_string()
}

fn clipboard_image(img: DynamicImage) -> Result<(), String> {
    let img = img.to_rgba8();
    let mut cb = arboard::Clipboard::new().map_err(clipboard_failed)?;
    cb.set_image(arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: img.into_raw().into() })
        .map_err(clipboard_failed)
}

/// Copies an image the editor rendered (PNG bytes): what you see, edits and markup included.
#[tauri::command]
async fn copy_png(request: Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("Expected image bytes".into()) };
    let data = data.clone();
    slow(move || clipboard_image(pixels::decode(&data, pixels::OPENED).map_err(unworkable)?.img))
        .await
}

/// What Ctrl+V opens: an image file copied in File Explorer, or a copied picture (a screenshot,
/// an image from a web page), saved as a PNG in Gazou's "Pasted" folder. None if neither.
#[tauri::command]
async fn paste_clipboard(app: AppHandle) -> Result<Option<String>, String> {
    slow(move || {
        let mut cb = arboard::Clipboard::new().map_err(clipboard_failed)?;
        if let Ok(files) = cb.get().file_list() {
            if let Some(f) = files.into_iter().find(|f| is_image(f) && f.is_file()) {
                return Ok(Some(f.to_string_lossy().into_owned()));
            }
        }
        let Ok(img) = cb.get_image() else { return Ok(None) };
        let rgba = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()).ok_or_else(|| tr("Couldn't read the copied image."))?;
        let dir = pasted_dir(&app)?;
        clean_pasted(&dir);
        let out = dir.join(format!("Pasted {}.png", local_stamp()));
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba).write_to(&mut png, ImageFormat::Png).map_err(|e| unworkable(e.to_string()))?;
        write_atomic(&out, png.get_ref(), false)?;
        Ok(Some(out.to_string_lossy().into_owned()))
    })
    .await
}

fn pasted_dir(app: &AppHandle) -> Result<PathBuf, String> {
    cache_dir(app, "pasted")
}

/// Pasted images are working copies: those over a week old are removed.
fn clean_pasted(dir: &Path) {
    let week = std::time::Duration::from_secs(7 * 24 * 3600);
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map_or(false, |a| a > week);
        if old && is_image(&e.path()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

fn local_stamp() -> String {
    #[cfg(windows)]
    {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        exif_date(std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)).replace(':', ".")
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppPaths {
    /// Where pasted images are kept: Save on one of them asks where to save it instead.
    pasted: String,
    pictures: Option<String>,
}

#[tauri::command]
fn app_paths(app: AppHandle) -> Result<AppPaths, String> {
    Ok(AppPaths {
        pasted: pasted_dir(&app)?.to_string_lossy().into_owned(),
        pictures: app.path().picture_dir().ok().map(|p| p.to_string_lossy().into_owned()),
    })
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(clipboard_failed)
}

#[tauri::command]
fn show_in_folder(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if path.contains('"') {
            return Err("Not a valid path".into());
        }
        trouble::open(std::process::Command::new(windows_exe("explorer.exe")).raw_arg(format!("/select,\"{}\"", path)))?;
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    Ok(())
}

#[tauri::command]
fn open_with(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        trouble::open(std::process::Command::new(windows_exe(r"System32\rundll32.exe")).raw_arg(format!("shell32.dll,OpenAs_RunDLL {}", path)))?;
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    Ok(())
}

#[tauri::command]
async fn set_wallpaper(app: AppHandle, path: String) -> Result<(), String> {
    slow(move || {
        // Windows draws JPEG, PNG, BMP and the like itself; others go through the converted copy.
        let shown = viewable_path(&app, Path::new(&path)).map_err(unreadable(Path::new(&path)))?;
        if shown == Path::new(&path) {
            return wallpaper(&path);
        }
        keep_wallpaper(&app, &ext_of(&shown), &fs::read(&shown).map_err(|e| unworkable(e.to_string()))?)
    })
    .await
}

/// For what neither Windows nor Gazou can read (SVG, AVIF): the picture as the page drew it.
#[tauri::command]
async fn set_wallpaper_png(app: AppHandle, request: Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("Expected image bytes".into()) };
    let data = data.clone();
    slow(move || keep_wallpaper(&app, "png", &data)).await
}

/// Windows goes back to the file later, so it gets one that stays: the last one, until the next.
fn keep_wallpaper(app: &AppHandle, ext: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = cache_dir(app, "wallpaper")?;
    let before: Vec<PathBuf> = fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let out = dir.join(format!("{stamp}.{ext}"));
    write_cache(&out, bytes)?;
    wallpaper(&out.to_string_lossy())?;
    for old in before.iter().filter(|p| **p != out) {
        let _ = fs::remove_file(old);
    }
    Ok(())
}

fn wallpaper(path: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER};
        let wide: Vec<u16> = std::ffi::OsStr::new(&path).encode_wide().chain(std::iter::once(0)).collect();
        let ok = unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, wide.as_ptr() as *mut _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
        if ok == 0 {
            // Without Windows' number: the kind of picture can decide which one it is.
            note(Problem::Wallpaper, Detail::None);
            return Err(tr("Windows didn't accept this image as a background.").into());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    Ok(())
}

/// The same words as in Seikatsu and in Gazou's setup.
fn normal_start() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let text = wide(tr("Close this window and open Gazou normally, without Run as administrator. This also applies to setup and removal."));
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), wide("Gazou").as_ptr(), MB_ICONINFORMATION) };
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Gazou works with this user's own files. With an administrator's rights, any program of theirs could use it to
    // reach further than it may itself.
    words::set(words::system());
    if trouble::raised() {
        normal_start();
        return;
    }
    leave_folder();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(folderhost::Mapped::default())
        // The webview can read every local drive (folderhost.rs), so it may only ever show Gazou.
        .plugin(tauri::plugin::Builder::<tauri::Wry, ()>::new("navigation-guard").on_navigation(|_, url| folderhost::allowed_navigation(url)).build())
        .setup(|app| {
            trouble::start(app.handle());
            language::start(app.handle());
            // The window is made here rather than from the config, so the tests can ask for
            // WebView2's DevTools port: tests/e2e/run.mjs sets GAZOU_E2E_DEBUG_PORT. WebView2's own
            // WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS isn't honoured everywhere (not on GitHub's
            // Windows runners). The port only listens on this PC, and anything able to set this
            // variable for Gazou could already set WebView2's.
            let config = app.config().app.windows.iter().find(|w| w.label == "main").cloned().expect("main window config");
            let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
            builder = builder.initialization_script(language::script());
            let port = std::env::var("GAZOU_E2E_DEBUG_PORT").ok().filter(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
            if let Some(port) = port {
                builder = builder.additional_browser_args(&format!(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"
                ));
            }
            let win = builder.build()?;
            winstate::restore(&win);
            titlebar::start(&win);
            folderhost::start(&win);
            let app = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(20)); // the photo comes first
                update::clear_old_downloads();
                for (sub, most, days) in [("converted", 1 << 30, 60), ("thumbs", 300 << 20, 180), ("dates", 20 << 20, 180)] {
                    if let Ok(dir) = cache_dir(&app, sub) {
                        tidy(&dir, most, days);
                    }
                }
                if let Ok(dir) = pasted_dir(&app) {
                    clean_pasted(&dir);
                }
            });
            Ok(())
        })
        .on_window_event(|win, event| match event {
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => winstate::track(win),
            tauri::WindowEvent::Destroyed | tauri::WindowEvent::Focused(false) => winstate::save(win.app_handle()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            winstate::show_main,
            winstate::window_mode,
            winstate::set_window_mode,
            titlebar::set_title_bar,
            defaults::default_status,
            defaults::open_default_apps,
            update::check_update,
            update::download_update,
            update::install_update,
            update::open_repo_page,
            language::language,
            language::set_language,
            launch_path,
            wants_settings,
            launch_entry,
            list_folder,
            file_info,
            thumbnail,
            viewable,
            rotate_file,
            file_id,
            would_lose,
            save_image,
            delete_to_trash,
            restore_from_trash,
            move_to_folder,
            delete_permanently,
            copy_image,
            copy_text,
            show_in_folder,
            open_with,
            set_wallpaper,
            set_wallpaper_png,
            open_store,
            copy_png,
            paste_clipboard,
            app_paths,
            ratings::ratings,
            ratings::change_rating,
            ratings::take_rating,
            ratings::move_rating,
            dragout::drag_out,
            trouble::problem_log,
            trouble::clear_problems,
            trouble::record_problems,
            trouble::ended_badly,
            trouble::page_problem,
            trouble::not_shown
        ])
        .build(tauri::generate_context!())
        .expect("error while running Gazou")
        .run(|app, event| {
            // Covers app.exit() too (the updater), which closes without a Destroyed event first.
            if let tauri::RunEvent::Exit = event {
                winstate::save(app);
                trouble::finish();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("gazou-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saving_keeps_the_created_date_and_never_brings_a_file_back() {
        let d = folder("save");
        let f = d.join("a.png");
        fs::write(&f, b"old").unwrap();
        let made = fs::metadata(&f).unwrap().created().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        write_atomic(&f, b"new one", true).unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"new one");
        assert_eq!(fs::metadata(&f).unwrap().created().unwrap(), made);
        let gone = d.join("gone.png");
        assert!(write_atomic(&gone, b"x", true).is_err());
        assert!(!gone.exists());
        write_atomic(&gone, b"x", false).unwrap();
        // Read-only files are refused, and nothing is left behind.
        let mut p = fs::metadata(&f).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&f, p.clone()).unwrap();
        assert!(write_atomic(&f, b"no", true).is_err());
        assert_eq!(fs::read(&f).unwrap(), b"new one");
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
        fs::set_permissions(&f, p).unwrap();
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_replacement_that_stops_halfway_leaves_a_picture() {
        let d = folder("halfway");
        let f = d.join("fox.png");
        let names = || fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect::<Vec<_>>();
        let failed = || std::io::Error::from_raw_os_error(1176);
        // The old one is gone, the new one still under its own name.
        fs::write(&f, b"old").unwrap();
        let _ = write_with(&f, b"new", true, Some(&stamp(&fs::metadata(&f).unwrap())), |old, _, _| { fs::remove_file(old)?; Err(failed()) });
        assert_eq!(fs::read(&f).unwrap(), b"new");
        // The old one is under the name it was put aside with.
        fs::write(&f, b"old").unwrap();
        assert!(write_with(&f, b"new", true, None, |old, _, aside| { fs::rename(old, aside)?; Err(failed()) }).is_err());
        assert_eq!((fs::read(&f).unwrap(), names()), (b"old".to_vec(), vec!["fox.png".to_string()]));
        // Someone deleted it meanwhile: it isn't made again.
        assert!(write_with(&f, b"new", true, None, |old, _, _| { fs::remove_file(old)?; Err(std::io::ErrorKind::NotFound.into()) }).is_err());
        assert!(!f.exists() && names().is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    /// A JPEG taken at `date`, with `before` bytes of other notes in front of that.
    fn taken(date: &str, before: usize) -> Vec<u8> {
        let tiff = [&b"II*\0\x08\0\0\0\x01\0\x32\x01\x02\0\x14\0\0\0\x1a\0\0\0\0\0\0\0"[..], date.as_bytes(), &[0]].concat();
        let part = |kind: u8, data: &[u8]| [&[0xFF, kind][..], &(data.len() as u16 + 2).to_be_bytes(), data].concat();
        let mut b = vec![0xFF, 0xD8];
        for _ in 0..before / 60_000 {
            b.extend(part(0xE5, &vec![0; 60_000]));
        }
        b.extend(part(0xE1, &[b"Exif\0\0", &tiff[..]].concat()));
        b.extend([0xFF, 0xD9]);
        b
    }

    #[test]
    fn pictures_are_in_order_of_the_clock_on_the_wall() {
        let d = folder("clock");
        let now = std::time::SystemTime::now();
        let here = unsafe {
            let t = windows::Win32::System::SystemInformation::GetLocalTime();
            format!("{:04}:{:02}:{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
        };
        fs::write(d.join("photo.jpg"), taken(&here, 0)).unwrap();
        for (name, at) in [("before.png", now - Duration::from_secs(1800)), ("after.png", now + Duration::from_secs(1800))] {
            fs::write(d.join(name), png_of(2, 2)).unwrap();
            fs::File::options().write(true).open(d.join(name)).unwrap().set_modified(at).unwrap();
        }
        let f = read_folder(&d.to_string_lossy(), &Sort { by: "taken".into(), desc: false }, None).unwrap();
        assert_eq!(f.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["before.png", "photo.jpg", "after.png"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn dates_are_read_once_and_again_after_a_change() {
        let (d, kept) = (folder("dates"), folder("dates-kept"));
        let names = || read_folder(&d.to_string_lossy(), &Sort { by: "taken".into(), desc: false }, Some(&kept)).unwrap().files.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
        fs::write(d.join("a.jpg"), taken("2020:01:01 10:00:00", 0)).unwrap();
        fs::write(d.join("b.jpg"), taken("2010:01:01 10:00:00", 200_000)).unwrap(); // notes in front
        assert_eq!(names(), ["b.jpg", "a.jpg"]);
        let list = fs::read_dir(&kept).unwrap().next().unwrap().unwrap().path();
        // What is kept is used.
        fs::write(&list, fs::read_to_string(&list).unwrap().replace("2010", "2030")).unwrap();
        assert_eq!(names(), ["a.jpg", "b.jpg"]);
        fs::write(d.join("b.jpg"), taken("2011:01:01 10:00:00", 0)).unwrap();
        assert_eq!(names(), ["b.jpg", "a.jpg"]);
        assert!(fs::read_to_string(&list).unwrap().lines().count() == 2);
        // A damaged list is only a slow one.
        fs::write(&list, [0xFF, 0, 1]).unwrap();
        assert_eq!(names(), ["b.jpg", "a.jpg"]);
        let _ = (fs::remove_dir_all(&d), fs::remove_dir_all(&kept));
    }

    #[test]
    fn copies_never_outlive_or_outdate_their_picture() {
        let (d, cache) = (folder("copies"), folder("copies-kept"));
        let f = d.join("scan.tif");
        let path = f.to_string_lossy().into_owned();
        let fill = || {
            let meta = fs::metadata(&f).unwrap();
            let all = [cache.join("thumbs").join(thumb_name(&path, &meta)), cache.join("converted").join(converted_name(&path, &meta, "png"))];
            for c in &all {
                fs::create_dir_all(c.parent().unwrap()).unwrap();
                fs::write(c, b"copy").unwrap();
            }
            all
        };
        fs::write(&f, b"one").unwrap();
        // Changed within the same two seconds, on a drive that can't tell.
        let (time, copies) = (fs::metadata(&f).unwrap().modified().unwrap(), fill());
        fs::write(&f, b"two").unwrap();
        fs::File::options().write(true).open(&f).unwrap().set_modified(time).unwrap();
        changed(&cache, &f);
        assert!(copies.iter().all(|c| !c.exists()));
        let copies = fill();
        assert!(deleting(&cache, &path, || Err("no-bin".into())).is_err() && copies.iter().all(|c| c.exists()));
        deleting(&cache, &path, || fs::remove_file(&f).map_err(|e| e.to_string())).unwrap();
        assert!(copies.iter().all(|c| !c.exists()));
        let _ = (fs::remove_dir_all(&d), fs::remove_dir_all(&cache));
    }

    #[test]
    fn another_photo_with_the_same_size_and_times_is_noticed() {
        let d = folder("same-times");
        let (a, b) = (d.join("a.jpg"), d.join("b.jpg"));
        fs::write(&a, b"one").unwrap();
        let expected = format!("{} {}", stamp(&fs::metadata(&a).unwrap()), number_of(&a).unwrap());
        assert!(still_original(&a, &expected));
        fs::write(&b, b"two").unwrap();
        let m = fs::metadata(&a).unwrap();
        use std::os::windows::fs::FileTimesExt;
        let times = fs::FileTimes::new().set_modified(m.modified().unwrap()).set_created(m.created().unwrap());
        fs::File::options().write(true).open(&b).unwrap().set_times(times).unwrap();
        fs::rename(&a, d.join("old.jpg")).unwrap();
        fs::rename(&b, &a).unwrap();
        fs::File::options().write(true).open(&a).unwrap().set_times(times).unwrap();
        assert_eq!(Some(stamp(&fs::metadata(&a).unwrap()).as_str()), expected.split(' ').next());
        assert!(!still_original(&a, &expected));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn files_explorer_has_not_listed_go_last_by_name() {
        let d = folder("listed");
        for n in ["a10.png", "a2.png", "B.png", "c.png"] {
            fs::write(d.join(n), b"").unwrap();
        }
        let mut files = read_folder(&d.to_string_lossy(), &Sort { by: "name".into(), desc: false }, None).unwrap().files;
        let names = |files: &[Entry]| files.iter().map(|f| f.name.clone()).collect::<Vec<_>>().join(" ");
        as_listed(&mut files, vec!["c.png".into(), "gone.png".into(), "b.png".into()]);
        assert_eq!(names(&files), "c.png B.png a2.png a10.png");
        as_listed(&mut files, vec![]);
        assert_eq!(names(&files), "a2.png a10.png B.png c.png");
        let _ = fs::remove_dir_all(&d);
    }

    /// A TIFF whose first list is empty but for a text of 1 MB, and whose second has one as its small picture's place.
    fn with_long_text() -> Vec<u8> {
        let entry = |tag: u16, kind: u16, many: u32, at: u32| [&tag.to_le_bytes()[..], &kind.to_le_bytes(), &many.to_le_bytes(), &at.to_le_bytes()].concat();
        let mut b = [&b"II*\0\x08\0\0\0"[..], &1u16.to_le_bytes(), &entry(0x0110, 2, 1 << 20, 100), &26u32.to_le_bytes(), &1u16.to_le_bytes(), &entry(0x0201, 2, 1 << 20, 100), &[0; 4]].concat();
        b.resize(100 + (1 << 20), 0);
        b
    }

    #[test]
    fn a_text_of_a_megabyte_is_not_read() {
        let d = folder("long-text");
        let bytes = with_long_text();
        assert!(kept::huge_text(&bytes));
        assert!(metadata::jpeg_exif(&bytes).is_none() && embedded_thumbnail(&bytes).is_none());
        let f = d.join("a.tif");
        fs::write(&f, &bytes).unwrap();
        assert!(read_info(f.to_string_lossy().into_owned()).unwrap().exif.is_empty());
        let photo = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/01-photo.jpg")).unwrap();
        assert!(metadata::jpeg_exif(&photo).is_none_or(|e| !kept::huge_text(e)));
        let _ = fs::remove_dir_all(&d);
    }

    /// Two frames, red and blue.
    fn animation() -> Vec<u8> {
        let mut out = Vec::new();
        let mut gif = image::codecs::gif::GifEncoder::new(&mut out);
        for c in [[255, 0, 0, 255], [0, 0, 255, 255]] {
            gif.encode_frame(image::Frame::new(image::RgbaImage::from_pixel(4, 2, image::Rgba(c)))).unwrap();
        }
        drop(gif);
        out
    }
    fn png_of(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        pixels::encode(&DynamicImage::new_rgb8(w, h), PngEncoder::new(&mut out), None, None).unwrap();
        out
    }
    /// Saves `new` over the picture at `f`, as the page does.
    fn save_over(f: &Path, new: Vec<u8>) -> Result<Saved, String> {
        let stamp = stamp(&fs::metadata(f).unwrap());
        save_to(f, Some(f.to_path_buf()), &stamp, metadata::Keep::All, false, new)
    }

    #[test]
    fn saving_over_a_picture_loses_nothing_unasked() {
        let d = folder("loses-nothing");
        let f = d.join("a.png");
        let with = |kind: &[u8; 4], data: &[u8]| pixels::with_chunks(png_of(4, 2), [(*kind, data.to_vec())].into_iter());
        fs::write(&f, with(b"tEXt", b"parameters\0a fox")).unwrap();
        save_over(&f, png_of(3, 2)).unwrap();
        assert_eq!(fs::read(&f).unwrap(), pixels::with_chunks(png_of(3, 2), [(*b"tEXt", b"parameters\0a fox".to_vec())].into_iter()));

        let old = with(b"caBX", b"where it comes from");
        fs::write(&f, &old).unwrap();
        assert!(save_over(&f, png_of(3, 2)).is_err());
        assert_eq!(fs::read(&f).unwrap(), old);
        let stamp = stamp(&fs::metadata(&f).unwrap());
        save_to(&f, Some(f.clone()), &stamp, metadata::Keep::All, true, png_of(3, 2)).unwrap();
        assert_eq!(fs::read(&f).unwrap(), png_of(3, 2));

        // A WebP that keeps its pixels exactly still does.
        let f = d.join("b.webp");
        let mut webp = Vec::new();
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(9, 7, |x, y| image::Rgb([x as u8 * 20, y as u8 * 30, 77])));
        pixels::encode(&img, WebPEncoder::new_lossless(&mut webp), None, None).unwrap();
        fs::write(&f, webp).unwrap();
        let mut png = Vec::new();
        pixels::encode(&img, PngEncoder::new(&mut png), None, None).unwrap();
        save_over(&f, png).unwrap();
        let now = fs::read(&f).unwrap();
        assert!(kept::webp_lossless(&now));
        assert_eq!(pixels::decode(&now, pixels::OPENED).unwrap().img.into_rgb8(), img.into_rgb8());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn ordinary_pictures_are_saved_without_a_question() {
        for name in ["01-photo.jpg", "02-photo.jpg", "03-photo.jpg", "04-still.png"] {
            let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures").join(name);
            assert_eq!(kept::lost(&ext_of(&f), &fs::read(&f).unwrap()), [""; 0], "{name}");
        }
    }

    #[test]
    fn a_picture_with_the_wrong_ending_is_not_written_over() {
        let d = folder("wrong-ending");
        let jpeg = fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/02-photo.jpg")).unwrap();
        for (name, holds, kind) in [("a.png", animation(), "a GIF"), ("b.webp", animation(), "a GIF"), ("c.bmp", animation(), "a GIF"), ("d.png", jpeg, "a JPEG")] {
            let f = d.join(name);
            fs::write(&f, &holds).unwrap();
            for tried in [turn_file(&f.to_string_lossy(), 1), save_over(&f, png_of(4, 2))] {
                assert_eq!(tried.err(), Some(format!("This file is really {kind}. Use Save as.")), "{name}");
            }
            assert_eq!(fs::read(&f).unwrap(), holds, "{name}");
        }
        let f = d.join("e.jpg");
        fs::write(&f, animation()).unwrap();
        assert!(save_over(&f, png_of(4, 2)).is_err());
        assert_eq!(fs::read(&f).unwrap(), animation());
        // With the right one it's turned as before.
        let f = d.join("f.png");
        fs::write(&f, png_of(4, 2)).unwrap();
        turn_file(&f.to_string_lossy(), 1).unwrap();
        assert_eq!(pixels::decode(&fs::read(&f).unwrap(), pixels::OPENED).unwrap().img.width(), 2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn tidy_removes_the_longest_unused() {
        let d = folder("tidy");
        for (name, days) in [("today", 0), ("week", 7), ("month", 30), ("year", 365)] {
            let f = fs::File::create(d.join(name)).unwrap();
            f.set_len(100).unwrap();
            f.set_modified(SystemTime::now() - DAY * days).unwrap();
        }
        let left = || {
            let mut v: Vec<_> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            v.sort();
            v
        };
        tidy(&d, 1000, 60);
        assert_eq!(left(), ["month", "today", "week"]);
        tidy(&d, 200, 60);
        assert_eq!(left(), ["today", "week"]);
        tidy(&d, 0, 60);
        assert_eq!(left(), ["today"]);
        let _ = fs::remove_dir_all(&d);
    }
}
