mod orient;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use serde::Serialize;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{ipc::Request, AppHandle, Manager};

mod defaults;
mod folderhost;
mod update;
mod winstate;

/// Everything Gazou lists in a folder. The webview draws most of these itself;
/// TIFF is converted once to PNG; HEIC and RAW are listed but not yet decoded.
const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "jpe", "png", "gif", "webp", "avif", "bmp", "dib", "ico", "svg", "tif", "tiff",
    "heic", "heif", "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf",
];

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_image(p: &Path) -> bool {
    EXTENSIONS.contains(&ext_of(p).as_str())
}

/// Commands that change or remove files only touch images, whatever the webview asks for.
fn require_image(p: &Path) -> Result<(), String> {
    if is_image(p) { Ok(()) } else { Err("Gazou only changes image files.".into()) }
}

/// Formats Gazou can write (the edit page's Save and Save as).
const SAVEABLE: &[&str] = &["jpg", "jpeg", "jfif", "jpe", "png", "webp", "bmp", "dib", "tif", "tiff", "ico"];

/// Larger files are refused rather than read whole into memory.
const MAX_FILE: u64 = 1 << 30;

fn read_image(p: &Path) -> Result<Vec<u8>, String> {
    let len = fs::metadata(p).map_err(|e| friendly(e, p))?.len();
    if len > MAX_FILE {
        return Err("This file is too large for Gazou to open (over 1 GB).".into());
    }
    fs::read(p).map_err(|e| friendly(e, p))
}

fn mtime_ms(meta: &fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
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

/// The path Gazou was launched with (file association, "Open with", drag onto the exe).
#[tauri::command]
fn launch_path() -> Option<String> {
    // Made absolute: a relative path (from a command line) has no folder to list or to serve.
    let p = std::env::args_os().skip(1).map(PathBuf::from).find(|p| p.exists())?;
    Some(std::path::absolute(&p).unwrap_or(p).to_string_lossy().into_owned())
}

/// Lists the images next to `path` (or inside it, if it is a folder), naturally sorted.
#[tauri::command]
async fn list_folder(app: AppHandle, path: String) -> Result<Folder, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut f = read_folder(&path)?;
        f.base = folderhost::base_for(&app, &f.folder);
        Ok(f)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn read_folder(path: &str) -> Result<Folder, String> {
    let p = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    let (dir, target) = if p.is_dir() { (p.clone(), None) } else { (p.parent().map(Path::to_path_buf).ok_or("No folder")?, Some(p.clone())) };
    let mut files: Vec<Entry> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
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
                name: e.file_name().to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                size: meta.len(),
                modified: mtime_ms(&meta),
            })
        })
        .collect();
    files.sort_by(|a, b| natord::compare_ignore_case(&a.name, &b.name));
    let index = target
        .and_then(|t| {
            // By name: every entry is in `dir`, and the full path may be spelt differently (/ or \).
            let t = t.file_name()?.to_string_lossy().to_lowercase();
            files.iter().position(|f| f.name.to_lowercase() == t)
        })
        .unwrap_or(0);
    Ok(Folder { folder: dir.to_string_lossy().into_owned(), files, index, base: None })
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
fn file_info(path: String) -> Result<Info, String> {
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    let created = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut exif_rows = Vec::new();
    if let Ok(file) = fs::File::open(&path) {
        if let Ok(ex) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) {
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

fn cache_dir(app: &AppHandle, sub: &str) -> Result<PathBuf, String> {
    let d = app.path().app_cache_dir().map_err(|e| e.to_string())?.join(sub);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn cache_key(path: &str, meta: &fs::Metadata, extra: &str) -> String {
    let mut h = DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    mtime_ms(meta).hash(&mut h);
    meta.len().hash(&mut h);
    extra.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Decodes with EXIF orientation applied.
fn decode_oriented(bytes: &[u8]) -> Result<DynamicImage, String> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// The small JPEG most cameras and phones embed in EXIF; far faster than decoding the full image.
fn embedded_thumbnail(bytes: &[u8]) -> Option<DynamicImage> {
    let ex = exif::Reader::new().read_from_container(&mut Cursor::new(bytes)).ok()?;
    use exif::{In, Tag};
    let off = ex.get_field(Tag::JPEGInterchangeFormat, In::THUMBNAIL)?.value.get_uint(0)? as usize;
    let len = ex.get_field(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)?.value.get_uint(0)? as usize;
    let data = ex.buf().get(off..off + len)?;
    let mut thumb = image::load_from_memory_with_format(data, ImageFormat::Jpeg).ok()?;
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
    tauri::async_runtime::spawn_blocking(move || {
        let ext = ext_of(Path::new(&path));
        if matches!(ext.as_str(), "svg" | "avif") {
            return Ok(path);
        }
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        let out = cache_dir(&app, "thumbs")?.join(format!("{}.jpg", cache_key(&path, &meta, "t1")));
        if out.exists() {
            return Ok(out.to_string_lossy().into_owned());
        }
        let bytes = read_image(Path::new(&path))?;
        let is_jpeg = matches!(ext.as_str(), "jpg" | "jpeg" | "jfif" | "jpe");
        let img = match if is_jpeg { embedded_thumbnail(&bytes) } else { None } {
            Some(t) => t,
            None => decode_oriented(&bytes)?,
        };
        let t = img.thumbnail(240, 168);
        let rgb = DynamicImage::ImageRgb8(flatten(&t)).to_rgb8();
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 82).encode_image(&rgb).map_err(|e| e.to_string())?;
        write_cache(&out, &jpg)?;
        Ok(out.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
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

/// For formats the webview can't draw (TIFF): a PNG copy in the cache, made once.
#[tauri::command]
async fn viewable(app: AppHandle, path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ext = ext_of(Path::new(&path));
        if !matches!(ext.as_str(), "tif" | "tiff") {
            return Ok(path);
        }
        let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
        let out = cache_dir(&app, "converted")?.join(format!("{}.png", cache_key(&path, &meta, "v1")));
        if !out.exists() {
            let img = decode_oriented(&read_image(Path::new(&path))?)?;
            let mut png = Cursor::new(Vec::new());
            img.write_to(&mut png, ImageFormat::Png).map_err(|e| e.to_string())?;
            write_cache(&out, png.get_ref())?;
        }
        Ok(out.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Writes a cache file whole or not at all (a half-written one would be served as if it were
/// done), under a temporary name of its own so two requests for the same file can't collide.
fn write_cache(path: &Path, bytes: &[u8]) -> Result<(), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}.tmp", n));
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        // Another request wrote it first: that copy is just as good.
        if !path.exists() {
            return Err(e.to_string());
        }
    }
    Ok(())
}

/// True for animated PNG (APNG) and WebP: rotating would keep only the first frame.
fn is_animated(ext: &str, bytes: &[u8]) -> bool {
    match ext {
        // PNG: an acTL chunk before the image data.
        "png" => {
            let mut at = 8;
            while at + 8 <= bytes.len() {
                let len = u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
                match &bytes[at + 4..at + 8] {
                    b"acTL" => return true,
                    b"IDAT" | b"IEND" => return false,
                    _ => {}
                }
                at = match at.checked_add(12 + len) { Some(n) => n, None => return false };
            }
            false
        }
        // WebP: the extended header's animation flag.
        "webp" => bytes.len() > 20 && &bytes[0..4] == b"RIFF" && &bytes[8..16] == b"WEBPVP8X" && bytes[20] & 0x02 != 0,
        _ => false,
    }
}

/// Writes next to the target and renames over it, so a crash never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.gazou-tmp", ext_of(path)));
    fs::write(&tmp, bytes).map_err(|e| friendly(e, path))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        friendly(e, path)
    })
}

fn friendly(e: std::io::Error, path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("Can't save {name}. The file is read-only or in use."),
        std::io::ErrorKind::NotFound => format!("{name} is no longer there."),
        _ => format!("Can't save {name}. {e}"),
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    size: u64,
    modified: u64,
    lossless: bool,
}

fn saved(path: &Path, lossless: bool) -> Result<Saved, String> {
    let meta = fs::metadata(path).map_err(|e| e.to_string())?;
    Ok(Saved { size: meta.len(), modified: mtime_ms(&meta), lossless })
}

/// Rotates the file on disk by quarter turns (positive = clockwise).
/// JPEG: lossless, only the EXIF orientation changes. PNG/BMP/TIFF/WebP: pixels are
/// rotated and re-encoded losslessly. GIF/SVG/AVIF/ICO: refused.
#[tauri::command]
async fn rotate_file(path: String, turns: i32) -> Result<Saved, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(&path);
        require_image(&p)?;
        let ext = ext_of(&p);
        let bytes = read_image(&p)?;
        let turns = turns.rem_euclid(4);
        if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif" | "jpe") {
            match orient::rotate(&bytes, turns) {
                Some(orient::Outcome::Patched(out)) => {
                    write_atomic(&p, &out)?;
                    return saved(&p, true);
                }
                Some(orient::Outcome::NeedsReencode) => {
                    let img = rotate_pixels(decode_oriented(&bytes)?, turns);
                    let mut out = Vec::new();
                    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
                    write_atomic(&p, &out)?;
                    return saved(&p, false);
                }
                None => return Err("This JPEG looks damaged, so it wasn't changed.".into()),
            }
        }
        let fmt = match ext.as_str() {
            "png" | "bmp" | "dib" | "tif" | "tiff" | "webp" => format_for(&ext).unwrap(),
            "gif" => return Err("Rotating GIFs isn't supported yet.".into()),
            _ => return Err(format!("Rotating .{ext} files isn't supported.")),
        };
        if is_animated(&ext, &bytes) {
            return Err("Rotating animated images isn't supported yet.".into());
        }
        let img = rotate_pixels(decode_oriented(&bytes)?, turns);
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, fmt).map_err(|e| e.to_string())?;
        write_atomic(&p, out.get_ref())?;
        saved(&p, true)
    })
    .await
    .map_err(|e| e.to_string())?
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

/// Saves encoded bytes from the editor (the canvas does the encoding, so what you see is what is saved).
/// Formats the canvas can't encode (BMP, TIFF, ICO) arrive as PNG and are converted here.
#[tauri::command]
async fn save_image(request: Request<'_>) -> Result<Saved, String> {
    let path = header_path(&request)?;
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("Expected image bytes".into()) };
    let data = data.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let ext = ext_of(&path);
        if !SAVEABLE.contains(&ext.as_str()) {
            return Err("Gazou can't save that file type.".into());
        }
        let bytes = match ext.as_str() {
            "bmp" | "dib" | "tif" | "tiff" | "ico" => {
                let img = image::load_from_memory(&data).map_err(|e| e.to_string())?;
                let img = if ext == "ico" { img.thumbnail(256, 256) } else { img };
                let mut out = Cursor::new(Vec::new());
                img.write_to(&mut out, format_for(&ext).unwrap()).map_err(|e| e.to_string())?;
                out.into_inner()
            }
            _ => data,
        };
        write_atomic(&path, &bytes)?;
        saved(&path, false)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn delete_to_trash(path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    trash::delete(&path).map_err(|e| e.to_string())
}

/// Puts the most recently deleted copy of `path` back from the Recycle Bin.
#[tauri::command]
fn restore_from_trash(path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
    {
        let target = PathBuf::from(&path);
        let items = trash::os_limited::list().map_err(|e| e.to_string())?;
        let item = items
            .into_iter()
            .filter(|i| i.original_parent.join(&i.name) == target)
            .max_by_key(|i| i.time_deleted)
            .ok_or("Couldn't find it in the Recycle Bin.")?;
        trash::os_limited::restore_all([item]).map_err(|e| format!("{e:?}"))?;
        Ok(())
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = path;
        Err("Undo isn't available here.".into())
    }
}

#[tauri::command]
fn delete_permanently(path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    fs::remove_file(&path).map_err(|e| e.to_string())
}

#[tauri::command]
async fn copy_image(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let img = decode_oriented(&read_image(Path::new(&path))?)?.to_rgba8();
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.set_image(arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: img.into_raw().into() })
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).map_err(|e| e.to_string())
}

#[tauri::command]
fn show_in_folder(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if path.contains('"') {
            return Err("Not a valid path".into());
        }
        std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", path)).spawn().map_err(|e| e.to_string())?;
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
        std::process::Command::new("rundll32.exe").raw_arg(format!("shell32.dll,OpenAs_RunDLL {}", path)).spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    Ok(())
}

#[tauri::command]
fn set_wallpaper(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER};
        let wide: Vec<u16> = std::ffi::OsStr::new(&path).encode_wide().chain(std::iter::once(0)).collect();
        let ok = unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, wide.as_ptr() as *mut _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
        if ok == 0 {
            return Err("Windows didn't accept this image as a background.".into());
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(folderhost::Mapped::default())
        // The webview can read every local drive (folderhost.rs), so it may only ever show Gazou.
        .plugin(tauri::plugin::Builder::<tauri::Wry, ()>::new("navigation-guard").on_navigation(|_, url| folderhost::allowed_navigation(url)).build())
        .setup(|app| {
            if let Some(win) = app.get_webview_window("main") {
                winstate::restore(&win);
                folderhost::start(&win);
            }
            Ok(())
        })
        .on_window_event(|win, event| match event {
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => winstate::track(win),
            tauri::WindowEvent::Destroyed => winstate::save(win.app_handle()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            winstate::show_main,
            winstate::window_mode,
            winstate::set_window_mode,
            defaults::default_status,
            defaults::open_default_apps,
            update::check_update,
            update::download_update,
            update::install_update,
            update::open_repo_page,
            launch_path,
            list_folder,
            file_info,
            thumbnail,
            viewable,
            rotate_file,
            save_image,
            delete_to_trash,
            restore_from_trash,
            delete_permanently,
            copy_image,
            copy_text,
            show_in_folder,
            open_with,
            set_wallpaper
        ])
        .build(tauri::generate_context!())
        .expect("error while running Gazou")
        .run(|app, event| {
            // Covers app.exit() too (the updater), which closes without a Destroyed event first.
            if let tauri::RunEvent::Exit = event {
                winstate::save(app);
            }
        });
}

#[cfg(test)]
mod animated_tests {
    use super::is_animated;
    fn png(chunks: &[&[u8; 4]]) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 13, 10, 0x1a, 10];
        for c in chunks {
            v.extend_from_slice(&0u32.to_be_bytes());
            v.extend_from_slice(*c);
            v.extend_from_slice(&[0; 4]);
        }
        v
    }
    #[test]
    fn finds_animation() {
        assert!(is_animated("png", &png(&[b"IHDR", b"acTL", b"IDAT"])));
        assert!(!is_animated("png", &png(&[b"IHDR", b"IDAT", b"acTL"])));
        assert!(!is_animated("png", &png(&[b"IHDR"])));
        let mut w = b"RIFF0000WEBPVP8X0000".to_vec();
        w.extend_from_slice(&[0x02, 0, 0, 0]);
        assert!(is_animated("webp", &w));
        w[20] = 0x10;
        assert!(!is_animated("webp", &w));
    }
}
