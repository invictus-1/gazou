//! Opening pictures without running out of memory, and writing them back without losing what
//! comes with the pixels (colour profile, text, resolution).

use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader};
use std::io::Cursor;
use std::sync::{Condvar, Mutex};

/// The most memory a picture may take. A tiny file can claim to be a picture of any size.
pub const OPENED: u64 = 2 << 30;
/// The same for thumbnails, which are made without anyone asking for them.
pub const GLANCED: u64 = 1 << 30;

/// A picture's share of the memory. Others wait until there's room.
pub struct Room(u64);
static OPEN: Mutex<u64> = Mutex::new(0);
static LEFT: Condvar = Condvar::new();

impl Room {
    pub fn take(n: u64) -> Room {
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        while *open > 0 && *open + n > OPENED {
            open = LEFT.wait(open).unwrap_or_else(|e| e.into_inner());
        }
        *open += n;
        Room(n)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        *OPEN.lock().unwrap_or_else(|e| e.into_inner()) -= self.0;
        LEFT.notify_all();
    }
}

pub struct Picture {
    /// The right way up.
    pub img: DynamicImage,
    /// Its colour profile, if it has one.
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
    /// Held as long as the pixels are.
    #[allow(dead_code)]
    pub room: Room,
}

/// What a PNG may unpack beside its pixels: its colour profile and texts. A small file can hold gigabytes of them.
const BESIDE: u64 = 64 << 20;

/// The PNG in an icon, if the picture that would be shown is one: the one with the most colours, then the largest.
/// The icon decoder would unpack it without any limit.
fn png_in_icon(b: &[u8]) -> Option<&[u8]> {
    let two = |at: usize| Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize);
    let side = |at: usize| b.get(at).map(|&n| if n == 0 { 256 } else { n as usize });
    let score = |e: usize| Some((two(e + 6)?, side(e)? * side(e + 1)?));
    if !b.starts_with(&[0, 0, 1, 0]) {
        return None;
    }
    // Of two alike, the last in the list comes first there.
    let mut entries = (0..two(4)?).map(|i| 6 + i * 16);
    let mut best = entries.next_back()?;
    for e in entries {
        if score(e)? > score(best)? {
            best = e;
        }
    }
    let at = u32::from_le_bytes(b.get(best + 12..best + 16)?.try_into().ok()?) as usize;
    b.get(at..).filter(|p| p.starts_with(b"\x89PNG\r\n\x1a\n"))
}

/// Decodes `bytes`, using at most `most` bytes of memory for the pixels.
pub fn decode(bytes: &[u8], most: u64) -> Result<Picture, String> {
    let damaged = |e: image::ImageError| crate::words::fill("Can't open this file. {e}", &[("e", &e)]);
    let bytes = png_in_icon(bytes).unwrap_or(bytes);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(if reader.format() == Some(image::ImageFormat::Png) { most.min(BESIDE) } else { most });
    reader.limits(limits);
    let mut d = reader.into_decoder().map_err(damaged)?;
    if d.total_bytes() > most {
        return Err(crate::words::tr("This image is too large for Gazou to open.").into());
    }
    let room = Room::take(d.total_bytes());
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let (icc, exif) = (d.icc_profile().ok().flatten(), d.exif_metadata().ok().flatten());
    let mut img = DynamicImage::from_decoder(d).map_err(damaged)?;
    img.apply_orientation(turn);
    Ok(Picture { img, icc, exif, room })
}

/// Writes with `encoder`, keeping the colour profile and photo information where the format can.
pub fn encode(img: &DynamicImage, mut encoder: impl ImageEncoder, icc: Option<Vec<u8>>, exif: Option<Vec<u8>>) -> Result<(), String> {
    if let Some(icc) = icc.filter(|i| fits(i, img)) {
        let _ = encoder.set_icc_profile(icc);
    }
    if let Some(exif) = exif {
        let _ = encoder.set_exif_metadata(exif);
    }
    img.write_with_encoder(encoder).map_err(|e| e.to_string())
}

/// Is this profile for pixels like these? A CMYK picture, say, has been turned into RGB by now.
fn fits(icc: &[u8], img: &DynamicImage) -> bool {
    icc.get(16..20) == Some(if img.color().has_color() { b"RGB " } else { b"GRAY" })
}

/// A PNG's chunks: kind and where its data is. Stops at the first one that doesn't fit the file.
pub fn chunks(png: &[u8]) -> impl Iterator<Item = ([u8; 4], std::ops::Range<usize>)> + '_ {
    let mut at = 8;
    std::iter::from_fn(move || {
        let head = png.get(at..at + 8)?;
        let len = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        let data = at + 8..(at + 8).checked_add(len)?;
        png.get(data.end..data.end + 4)?;
        at = data.end + 4;
        Some((head[4..8].try_into().ok()?, data))
    })
}

/// `new` (the same picture, rotated and encoded again) with what `old` said about its colours,
/// resolution and text.
pub fn keep_png_info(old: &[u8], new: Vec<u8>, sideways: bool) -> Vec<u8> {
    const KEEP: &[&[u8; 4]] = &[b"cICP", b"iCCP", b"sRGB", b"gAMA", b"cHRM", b"mDCV", b"cLLI", b"pHYs", b"eXIf", b"tIME", b"tEXt", b"zTXt", b"iTXt"];
    let kept = chunks(old).filter(|(k, _)| KEEP.contains(&k)).filter_map(|(kind, range)| {
        let mut data = old[range].to_vec();
        if &kind == b"pHYs" && sideways && data.len() == 9 {
            data[..8].rotate_left(4);
        }
        // The pixels are upright now.
        if &kind == b"eXIf" && crate::metadata::upright(&mut data).is_none() {
            return None;
        }
        Some((kind, data))
    });
    with_chunks(new, kept)
}

/// A PNG with these chunks added, right after its first one.
pub fn with_chunks(new: Vec<u8>, more: impl Iterator<Item = ([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let Some((_, head)) = chunks(&new).next() else { return new };
    let at = head.end + 4; // right after IHDR
    let mut extra = Vec::new();
    for (kind, data) in more {
        extra.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let from = extra.len();
        extra.extend_from_slice(&kind);
        extra.extend_from_slice(&data);
        let crc = crc32(&extra[from..]);
        extra.extend_from_slice(&crc.to_be_bytes());
    }
    let mut out = Vec::with_capacity(new.len() + extra.len());
    out.extend_from_slice(&new[..at]);
    out.extend_from_slice(&extra);
    out.extend_from_slice(&new[at..]);
    out
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, b| (0..8).fold(crc ^ *b as u32, |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }))
}

/// Does this file hold more than the one picture Gazou shows (frames, pages, Photoshop layers)?
/// Saving over it would lose them.
pub fn holds_more(ext: &str, bytes: &[u8]) -> bool {
    match ext {
        // An acTL chunk before the image data.
        "png" => chunks(bytes).take_while(|(k, _)| k != b"IDAT").any(|(k, _)| &k == b"acTL"),
        // The extended header's animation flag.
        "webp" => bytes.len() > 20 && &bytes[0..4] == b"RIFF" && &bytes[8..16] == b"WEBPVP8X" && bytes[20] & 0x02 != 0,
        "tif" | "tiff" => crate::metadata::more_than_one_page(bytes),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(list: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 13, 10, 0x1a, 10];
        for (kind, data) in list {
            v.extend_from_slice(&(data.len() as u32).to_be_bytes());
            v.extend_from_slice(*kind);
            v.extend_from_slice(data);
            v.extend_from_slice(&[0; 4]);
        }
        v
    }

    #[test]
    fn a_huge_profile_in_a_small_file_is_not_unpacked() {
        let mut png = Vec::new();
        let mut e = image::codecs::png::PngEncoder::new(&mut png);
        e.set_icc_profile(vec![0; 100 << 20]).unwrap();
        DynamicImage::new_rgba8(1, 1).write_with_encoder(e).unwrap();
        assert!(png.len() < 1 << 20);
        let ico = [&[0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 32, 0][..], &(png.len() as u32).to_le_bytes(), &22u32.to_le_bytes(), &png].concat();
        for file in [png, ico] {
            assert!(decode(&file, OPENED).map_or(true, |p| p.icc.is_none()));
        }
    }

    #[test]
    fn an_icon_shows_its_best_picture() {
        let png = |w| { let mut v = Vec::new(); encode(&DynamicImage::new_rgba8(w, w), image::codecs::png::PngEncoder::new(&mut v), None, None).unwrap(); v };
        let (a, b) = (png(16), png(32));
        let entry = |w: u8, len: usize, at: usize| [&[w, w, 0, 0, 1, 0, 32, 0][..], &(len as u32).to_le_bytes(), &(at as u32).to_le_bytes()].concat();
        let ico = [&[0, 0, 1, 0, 2, 0][..], &entry(32, b.len(), 38), &entry(16, a.len(), 38 + b.len()), &b, &a].concat();
        assert_eq!(decode(&ico, OPENED).unwrap().img.width(), 32);
        let mut old = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(20, 20).write_to(&mut old, image::ImageFormat::Ico).unwrap();
        assert_eq!(decode(old.get_ref(), OPENED).unwrap().img.width(), 20);
    }

    #[test]
    fn finds_animation() {
        assert!(holds_more("png", &png(&[(b"IHDR", b""), (b"acTL", b""), (b"IDAT", b"")])));
        assert!(!holds_more("png", &png(&[(b"IHDR", b""), (b"IDAT", b""), (b"acTL", b"")])));
        assert!(!holds_more("png", &png(&[(b"IHDR", b"")])));
        let mut w = b"RIFF0000WEBPVP8X0000".to_vec();
        w.extend_from_slice(&[0x02, 0, 0, 0]);
        assert!(holds_more("webp", &w));
        w[20] = 0x10;
        assert!(!holds_more("webp", &w));
    }

    #[test]
    fn rotated_png_keeps_its_text_and_resolution() {
        let mut plain = Vec::new();
        encode(&DynamicImage::new_rgb8(3, 2), image::codecs::png::PngEncoder::new(&mut plain), None, None).unwrap();
        let old = png(&[(b"IHDR", b""), (b"pHYs", &[0, 0, 0, 1, 0, 0, 0, 2, 1]), (b"tEXt", b"parameters\0a fox"), (b"IDAT", b""), (b"bKGD", b"x")]);
        let out = keep_png_info(&old, plain, true);
        let found: Vec<_> = chunks(&out).map(|(k, r)| (k, out[r].to_vec())).collect();
        assert_eq!(found[1], (*b"pHYs", vec![0, 0, 0, 2, 0, 0, 0, 1, 1]));
        assert_eq!(found[2], (*b"tEXt", b"parameters\0a fox".to_vec()));
        assert!(!found.iter().any(|f| &f.0 == b"bKGD"));
        // The checksums are right too: the decoder refuses the file otherwise.
        assert_eq!(decode(&out, OPENED).unwrap().img.width(), 3);
    }

    #[test]
    fn refuses_pictures_that_would_fill_the_memory() {
        // A real header that claims 60000 × 60000 pixels, then almost nothing.
        let mut small = Vec::new();
        encode(&DynamicImage::new_rgb8(1, 1), image::codecs::png::PngEncoder::new(&mut small), None, None).unwrap();
        small[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        small[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        let crc = crc32(&small[12..29]);
        small[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(decode(&small, GLANCED).is_err());
    }
}
