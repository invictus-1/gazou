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
mod dragout;
mod folderhost;
mod metadata;
mod ratings;
mod rawpreview;
mod shellorder;
mod update;
mod wic;
mod winstate;

/// Everything Gazou lists in a folder. The webview draws most of these itself; TIFF, HEIC and
/// camera RAW are converted once (see `viewable`).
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

const RAW: &[&str] = &["cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf"];
fn is_raw(ext: &str) -> bool {
    RAW.contains(&ext)
}
fn is_heif(ext: &str) -> bool {
    matches!(ext, "heic" | "heif")
}

/// Commands that change or remove files only touch images, whatever the webview asks for.
pub(crate) fn require_image(p: &Path) -> Result<(), String> {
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

#[derive(Serialize, Clone)]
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

/// Just the image Gazou was launched with, as a one-file folder: enough to start showing it at
/// once, while the whole folder is listed (which can wait on a busy File Explorer).
#[tauri::command]
fn launch_entry(app: AppHandle) -> Option<Folder> {
    let p = PathBuf::from(launch_path()?);
    if !is_image(&p) {
        return None;
    }
    let meta = fs::metadata(&p).ok().filter(|m| m.is_file())?;
    let folder = p.parent()?.to_string_lossy().into_owned();
    let base = folderhost::base_for(&app, &folder);
    let entry = Entry {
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
    tauri::async_runtime::spawn_blocking(move || {
        let mut f = read_folder(&path, &sort.unwrap_or_default())?;
        f.base = folderhost::base_for(&app, &f.folder);
        Ok(f)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn read_folder(path: &str, sort: &Sort) -> Result<Folder, String> {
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
    sort_files(&mut files, &dir, sort);
    let index = target
        .and_then(|t| {
            // By name: every entry is in `dir`, and the full path may be spelt differently (/ or \).
            let t = t.file_name()?.to_string_lossy().to_lowercase();
            files.iter().position(|f| f.name.to_lowercase() == t)
        })
        .unwrap_or(0);
    Ok(Folder { folder: dir.to_string_lossy().into_owned(), files, index, base: None })
}

fn sort_files(files: &mut [Entry], dir: &Path, sort: &Sort) {
    let by_name = |a: &Entry, b: &Entry| natord::compare_ignore_case(&a.name, &b.name);
    match sort.by.as_str() {
        "windows" => {
            files.sort_by(|a, b| shellorder::explorer_cmp(&a.name, &b.name));
            if let Some(order) = shellorder::explorer_order(&dir.to_string_lossy()) {
                let pos: std::collections::HashMap<String, usize> = order.into_iter().enumerate().map(|(i, n)| (n.to_lowercase(), i)).collect();
                // Files Explorer hasn't listed yet (just added) go last, by name.
                files.sort_by_key(|f| pos.get(&f.name.to_lowercase()).copied().unwrap_or(usize::MAX));
            }
            return; // already in the order Explorer shows, whichever way that is
        }
        "modified" => files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| by_name(a, b))),
        "size" => files.sort_by(|a, b| a.size.cmp(&b.size).then_with(|| by_name(a, b))),
        "type" => files.sort_by(|a, b| ext_of(Path::new(&a.name)).cmp(&ext_of(Path::new(&b.name))).then_with(|| by_name(a, b))),
        "taken" => {
            use rayon::prelude::*;
            let keys: Vec<String> = files.par_iter().map(|f| date_taken(Path::new(&f.path)).unwrap_or_else(|| exif_date(f.modified))).collect();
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

/// "Date taken" as EXIF writes it ("2024:07:01 18:30:05"), which sorts as text.
fn date_taken(p: &Path) -> Option<String> {
    use std::io::Read;
    // The EXIF block is near the start; reading a little avoids loading whole RAW files.
    let mut head = Vec::with_capacity(512 * 1024);
    fs::File::open(p).ok()?.take(512 * 1024).read_to_end(&mut head).ok()?;
    let ex = exif::Reader::new().read_from_container(&mut Cursor::new(&head)).ok()?;
    let f = ex.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY).or_else(|| ex.get_field(exif::Tag::DateTime, exif::In::PRIMARY))?;
    match &f.value {
        exif::Value::Ascii(v) => v.first().map(|s| String::from_utf8_lossy(s).trim().to_string()).filter(|s| s.len() >= 10),
        _ => None,
    }
}

/// A modified time (ms since 1970, UTC) in the same form as an EXIF date.
fn exif_date(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86400) as i64;
    let (h, m, s) = ((secs % 86400) / 3600, (secs % 3600) / 60, secs % 60);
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
fn file_info(path: String) -> Result<Info, String> {
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    let created = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    let mut exif_rows = Vec::new();
    if let Ok(file) = fs::File::open(&path) {
        if let Ok(ex) = exif::Reader::new().read_from_container(&mut BufReader::new(file)) {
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
        // HEIC and RAW: from the converted copy (made once, and wanted anyway to view them).
        let source = if is_heif(&ext) || is_raw(&ext) { viewable_path(&app, Path::new(&path))? } else { PathBuf::from(&path) };
        let bytes = read_image(&source)?;
        let is_jpeg = matches!(ext_of(&source).as_str(), "jpg" | "jpeg" | "jfif" | "jpe");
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

/// For formats the webview can't draw, a copy it can, made once and cached: TIFF as PNG, HEIC as
/// JPEG (through Windows' own codecs), RAW as the JPEG preview the camera embedded. Other
/// formats return their own path.
#[tauri::command]
async fn viewable(app: AppHandle, path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || viewable_path(&app, Path::new(&path)).map(|p| p.to_string_lossy().into_owned()))
        .await
        .map_err(|e| e.to_string())?
}

fn viewable_path(app: &AppHandle, path: &Path) -> Result<PathBuf, String> {
    let ext = ext_of(path);
    let kind = match ext.as_str() {
        "tif" | "tiff" => "png",
        e if is_heif(e) || is_raw(e) => "jpg",
        _ => return Ok(path.to_path_buf()),
    };
    let meta = fs::metadata(path).map_err(|e| friendly(e, path))?;
    let out = cache_dir(app, "converted")?.join(format!("{}.{kind}", cache_key(&path.to_string_lossy(), &meta, "v2")));
    if out.exists() {
        return Ok(out);
    }
    let bytes: Vec<u8> = if kind == "png" {
        let img = decode_oriented(&read_image(path)?)?;
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, ImageFormat::Png).map_err(|e| e.to_string())?;
        png.into_inner()
    } else if is_raw(&ext) {
        raw_preview(path)?
    } else {
        jpeg_of(&wic::decode(path).map_err(|e| codec_error(&ext, e))?)?
    };
    write_cache(&out, &bytes)?;
    Ok(out)
}

fn jpeg_of(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The largest JPEG preview in a RAW file, turned the way the camera says. Falls back to Windows'
/// Raw Image Extension when the file has no usable preview.
fn raw_preview(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = read_image(path)?;
    let found = rawpreview::largest_jpeg(&bytes).filter(|(w, h, _)| (*w).max(*h) >= 1000);
    let Some((_, _, range)) = found else {
        return jpeg_of(&wic::decode(path).map_err(|e| codec_error(&ext_of(path), e))?);
    };
    let jpeg = &bytes[range];
    // The preview's own EXIF (if any) may not say how the camera was held; the RAW does.
    match rawpreview::orientation(&bytes) {
        Some(o) => Ok(orient::with_orientation(jpeg, o).map_or_else(
            || {
                let mut img = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).map_err(|e| e.to_string())?;
                if let Some(o) = image::metadata::Orientation::from_exif(o as u8) {
                    img.apply_orientation(o);
                }
                jpeg_of(&img)
            },
            Ok,
        )?),
        None => Ok(jpeg.to_vec()),
    }
}

/// Explains a codec Windows doesn't have.
fn codec_error(ext: &str, e: String) -> String {
    if is_heif(ext) {
        // Often the HEIF extension is there but not HEVC, and decoding fails with some other error.
        let why = if e == "missing" { String::new() } else { format!(" (Windows said: {e})") };
        return format!("To show HEIC photos, Windows needs the HEIF Image Extensions and HEVC Video Extensions from the Microsoft Store.{why}");
    }
    if e != "missing" {
        return format!("Can't open this file. {e}");
    }
    "This RAW file has no preview Gazou can show. Windows' Raw Image Extension (Microsoft Store) can open it.".into()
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
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", &format!("ms-windows-store://pdp/?ProductId={id}")])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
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
async fn save_image(app: AppHandle, request: Request<'_>) -> Result<Saved, String> {
    let path = header_path(&request)?;
    let header = |k: &str| request.headers().get(k).and_then(|v| v.to_str().ok()).map(percent_decode);
    // The file the edit started from, whose photo information (EXIF) the saved JPEG keeps.
    let source = header("source").map(PathBuf::from);
    let keep = metadata::Keep::parse(&header("meta").unwrap_or_default());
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
            "jpg" | "jpeg" | "jfif" | "jpe" => match source.as_deref().map(|s| source_exif(&app, s)) {
                Some(exif) => {
                    let (w, h) = jpeg_size(&data).unwrap_or((0, 0));
                    metadata::carry(exif.as_deref(), data, keep, w, h)
                }
                None => data,
            },
            _ => data,
        };
        write_atomic(&path, &bytes)?;
        saved(&path, false)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The EXIF block of the image at `p` (JPEG, HEIC, PNG, WebP or a RAW), if it has one.
fn source_exif(app: &AppHandle, p: &Path) -> Option<Vec<u8>> {
    let _ = app;
    let ext = ext_of(p);
    if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif" | "jpe") {
        let bytes = read_image(p).ok()?;
        return metadata::jpeg_exif(&bytes).map(<[u8]>::to_vec);
    }
    use std::io::Read;
    let mut head = Vec::new();
    fs::File::open(p).ok()?.take(4 << 20).read_to_end(&mut head).ok()?;
    let ex = exif::Reader::new().read_from_container(&mut Cursor::new(&head)).ok()?;
    // A TIFF-based RAW's "EXIF" is the whole file: rebuild nothing from it, keep only small blocks.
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

#[tauri::command]
fn delete_to_trash(path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    trash::delete(&path).map_err(|e| e.to_string())
}

/// Moves an image into `folder` (made if needed) and returns its new path. Never replaces a file:
/// a name that's taken gets " (2)", " (3)"… Moves between drives copy, then remove the original.
#[tauri::command]
async fn move_to_folder(path: String, folder: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let from = PathBuf::from(&path);
        require_image(&from)?;
        let dir = PathBuf::from(&folder);
        if !dir.is_absolute() {
            return Err("Choose a full folder path.".into());
        }
        fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make the folder {}: {e}", dir.display()))?;
        let to = free_name(&dir, &from)?;
        if from.parent().map(|d| same_dir(d, &dir)).unwrap_or(false) && from.file_name() == to.file_name() {
            return Ok(path);
        }
        match fs::rename(&from, &to) {
            Ok(()) => {}
            // ERROR_NOT_SAME_DEVICE: another drive.
            Err(e) if e.raw_os_error() == Some(17) => {
                fs::copy(&from, &to).map_err(|e| move_error(e, &from))?;
                if let Err(e) = fs::remove_file(&from) {
                    let _ = fs::remove_file(&to);
                    return Err(move_error(e, &from));
                }
            }
            Err(e) => return Err(move_error(e, &from)),
        }
        Ok(to.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn move_error(e: std::io::Error, path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match e.raw_os_error() {
        Some(32) | Some(33) => format!("Can't move {name}: another app is using it."),
        Some(5) => format!("Can't move {name}: Windows didn't allow it (read-only or protected)."),
        _ => format!("Can't move {name}: {e}"),
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
    real(a) == real(b)
}

/// `from`'s name in `dir`, or the first free "name (n).ext" if it's taken.
fn free_name(dir: &Path, from: &Path) -> Result<PathBuf, String> {
    let name = from.file_name().ok_or("No file name")?;
    let first = dir.join(name);
    if !first.exists() || from.parent().map(|d| same_dir(d, dir)).unwrap_or(false) {
        return Ok(first);
    }
    let stem = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = from.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).ok_or_else(|| "Too many files with that name".into())
}

/// Puts the most recently deleted copy of `path` back from the Recycle Bin.
#[tauri::command]
fn restore_from_trash(path: String) -> Result<(), String> {
    require_image(Path::new(&path))?;
    #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
    {
        // Compare full, real paths: Gazou may have been given a short (8.3) or differently cased
        // path, while the Recycle Bin records the long one.
        let target = PathBuf::from(&path);
        let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().to_lowercase();
        let name = target.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let folder = real(target.parent().unwrap_or(Path::new("")));
        let items = trash::os_limited::list().map_err(|e| e.to_string())?;
        let item = items
            .into_iter()
            .filter(|i| i.name.to_string_lossy().to_lowercase() == name && real(&i.original_parent) == folder)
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
async fn copy_image(app: AppHandle, path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = viewable_path(&app, Path::new(&path))?;
        clipboard_image(decode_oriented(&read_image(&source)?)?)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn clipboard_image(img: DynamicImage) -> Result<(), String> {
    let img = img.to_rgba8();
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_image(arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: img.into_raw().into() })
        .map_err(|e| e.to_string())
}

/// Copies an image the editor rendered (PNG bytes): what you see, edits and markup included.
#[tauri::command]
async fn copy_png(request: Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else { return Err("Expected image bytes".into()) };
    let data = data.clone();
    tauri::async_runtime::spawn_blocking(move || clipboard_image(image::load_from_memory_with_format(&data, ImageFormat::Png).map_err(|e| e.to_string())?))
        .await
        .map_err(|e| e.to_string())?
}

/// What Ctrl+V opens: an image file copied in File Explorer, or a copied picture (a screenshot,
/// an image from a web page), saved as a PNG in Gazou's "Pasted" folder. None if neither.
#[tauri::command]
async fn paste_clipboard(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        if let Ok(files) = cb.get().file_list() {
            if let Some(f) = files.into_iter().find(|f| is_image(f) && f.is_file()) {
                return Ok(Some(f.to_string_lossy().into_owned()));
            }
        }
        let Ok(img) = cb.get_image() else { return Ok(None) };
        let rgba = image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()).ok_or("Couldn't read the copied image.")?;
        let dir = pasted_dir(&app)?;
        clean_pasted(&dir);
        let out = dir.join(format!("Pasted {}.png", local_stamp()));
        let mut png = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba).write_to(&mut png, ImageFormat::Png).map_err(|e| e.to_string())?;
        write_atomic(&out, png.get_ref())?;
        Ok(Some(out.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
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
fn set_wallpaper(app: AppHandle, path: String) -> Result<(), String> {
    // Windows draws JPEG, PNG, BMP and the like itself; others go through the converted copy.
    let path = viewable_path(&app, Path::new(&path))?.to_string_lossy().into_owned();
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
        .manage(ratings::Ratings::default())
        // The webview can read every local drive (folderhost.rs), so it may only ever show Gazou.
        .plugin(tauri::plugin::Builder::<tauri::Wry, ()>::new("navigation-guard").on_navigation(|_, url| folderhost::allowed_navigation(url)).build())
        .setup(|app| {
            // The window is made here rather than from the config, so the tests can ask for
            // WebView2's DevTools port: tests/e2e/run.mjs sets GAZOU_E2E_DEBUG_PORT. WebView2's own
            // WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS isn't honoured everywhere (not on GitHub's
            // Windows runners). The port only listens on this PC, and anything able to set this
            // variable for Gazou could already set WebView2's.
            let config = app.config().app.windows.iter().find(|w| w.label == "main").cloned().expect("main window config");
            let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
            let port = std::env::var("GAZOU_E2E_DEBUG_PORT").ok().filter(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
            if let Some(port) = port {
                builder = builder.additional_browser_args(&format!(
                    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"
                ));
            }
            let win = builder.build()?;
            winstate::restore(&win);
            folderhost::start(&win);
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
            launch_entry,
            list_folder,
            file_info,
            thumbnail,
            viewable,
            rotate_file,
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
            open_store,
            copy_png,
            paste_clipboard,
            app_paths,
            ratings::ratings,
            ratings::set_rating,
            dragout::drag_out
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
