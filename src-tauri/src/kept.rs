//! What a picture's file holds beside the pixels, for saving an edited picture over it.
//!
//! The page makes a new file from what is on screen, with none of this in it. `keep` puts back what can go into the
//! new file as it is. `lost` names the rest, so that the page can ask first. Whatever may show the picture as it was
//! before (a small copy among the notes) is never put back: it could show what was cropped away or blurred.

use crate::metadata;
use std::ops::Range;

/// A short video, as phones put behind a photo.
pub const VIDEO: &str = "video";
/// A second picture, often the brightness map of an HDR photo.
pub const PICTURE: &str = "picture";
/// Written information: captions, tags, notes of the camera or of other programs.
pub const INFO: &str = "info";
/// More than 8 bits for a colour, or colours for printing.
pub const DEPTH: &str = "depth";

const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const PHOTOSHOP: &[u8] = b"Photoshop 3.0\0";

fn holds(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// What goes if a picture without any of it is saved over `old`, a file of the kind `ext`.
pub fn lost(ext: &str, old: &[u8]) -> Vec<&'static str> {
    let mut all = match ext {
        "png" => png_lost(old),
        "webp" => webp_lost(old),
        "tif" | "tiff" => tiff_lost(old),
        "bmp" | "dib" => vec![],
        _ => jpeg_lost(old),
    };
    all.sort();
    all.dedup();
    all
}

/// `new`, a picture of `width` × `height` that takes the place of `old`, with what can be kept.
pub fn keep(ext: &str, old: &[u8], new: Vec<u8>, width: u32, height: u32) -> Vec<u8> {
    match ext {
        "png" => png_keep(old, new, width, height),
        "webp" => webp_keep(old, &new, width, height).unwrap_or(new),
        "tif" | "tiff" => tiff_keep(old, new),
        "bmp" | "dib" => bmp_keep(old, new),
        _ => jpeg_keep(old, new),
    }
}

/// What lies behind the end of a picture.
fn behind(rest: &[u8]) -> Vec<&'static str> {
    if rest.iter().all(|b| matches!(b, 0 | 0xFF | b'\r' | b'\n')) {
        return vec![];
    }
    let mut all = vec![];
    if holds(rest, b"ftyp") {
        all.push(VIDEO);
    }
    if holds(rest, &[0xFF, 0xD8, 0xFF]) {
        all.push(PICTURE);
    }
    if all.is_empty() {
        all.push(INFO);
    }
    all
}

/// Captions, tags and ratings of other programs (XMP), if they can go into the new file as they are: the picture is
/// upright now, and nothing in them may speak of parts that aren't there any more.
fn xmp_kept(xmp: &[u8]) -> Option<Vec<u8>> {
    const NOT: &[&[u8]] = &[b"GImg:image", b"Thumbnails", b"HasExtendedXMP", b"MotionPhoto", b"MicroVideo", b"GCamera:", b"Container:", b"hdrgm:", b"AuxiliaryImage"];
    if !holds(xmp, b"rdf:RDF") || NOT.iter().any(|n| holds(xmp, n)) {
        return None;
    }
    let mut out = xmp.to_vec();
    for start in [&b"tiff:Orientation=\""[..], b"tiff:Orientation='", b"<tiff:Orientation>"] {
        let mut from = 0;
        while let Some(at) = out[from..].windows(start.len()).position(|w| w == start) {
            from += at + start.len();
            if let Some(n) = out.get_mut(from).filter(|n| n.is_ascii_digit()) {
                *n = b'1';
            }
        }
    }
    Some(out)
}

// ---- JPEG ------------------------------------------------------------------------------

/// A JPEG's parts before and between its pixels, and where the picture ends.
fn jpeg_parts(b: &[u8]) -> (Vec<(u8, Range<usize>)>, usize) {
    let (mut parts, mut at) = (vec![], 2);
    while let Some(&[0xFF, kind]) = b.get(at..at + 2) {
        match kind {
            0xFF => at += 1,
            0xD9 => return (parts, at + 2),
            0x01 | 0xD0..=0xD8 => at += 2,
            _ => {
                let Some(len) = b.get(at + 2..at + 4).map(|l| u16::from_be_bytes([l[0], l[1]]) as usize) else { break };
                let end = at + 2 + len;
                if len < 2 || end > b.len() {
                    break;
                }
                parts.push((kind, at + 4..end));
                at = end;
                if kind == 0xDA {
                    // The pixels, up to the next part.
                    let next = b[at..].windows(2).position(|w| w[0] == 0xFF && !matches!(w[1], 0 | 0xFF | 0xD0..=0xD7));
                    at = next.map_or(b.len(), |n| at + n);
                }
            }
        }
    }
    (parts, b.len())
}

/// The captions (IPTC) from Photoshop's part of a JPEG, as such a part. Its other blocks are for Photoshop alone.
/// None if it can't be read.
fn iptc(part: &[u8]) -> Option<Vec<u8>> {
    let mut out = PHOTOSHOP.to_vec();
    let mut rest = part.strip_prefix(PHOTOSHOP)?;
    while rest.len() >= 12 && rest.starts_with(b"8BIM") {
        let name = 6 + (1 + rest[6] as usize).next_multiple_of(2);
        let len = u32::from_be_bytes(rest.get(name..name + 4)?.try_into().ok()?) as usize;
        let end = (name + 4).checked_add(len)?;
        rest.get(..end)?;
        if rest[4..6] == [4, 4] {
            out.extend_from_slice(&rest[..end]);
            if len % 2 == 1 {
                out.push(0);
            }
        }
        rest = rest.get(end + len % 2..).unwrap_or(&[]);
    }
    Some(out)
}

fn jpeg_lost(old: &[u8]) -> Vec<&'static str> {
    let (parts, end) = jpeg_parts(old);
    let mut all = behind(&old[end..]);
    for (kind, at) in parts {
        let p = &old[at];
        match kind {
            0xE1 if p.starts_with(b"Exif\0\0") => {
                if metadata::for_new_picture(&p[6..], 1, 1).is_none() {
                    all.push(INFO);
                }
            }
            0xE1 if p.strip_prefix(XMP).is_some_and(|x| xmp_kept(x).is_some()) => {}
            0xE2 if p.starts_with(b"ICC_PROFILE\0") || p.starts_with(b"MPF\0") => {} // the page has used the first, and counted what the second points to
            0xEC if p.starts_with(b"Ducky") => {} // the quality it was saved with
            0xED if iptc(p).is_some() => {}
            0xE1..=0xED | 0xEF => all.push(INFO),
            0xC0..=0xC2 if p.get(5) == Some(&4) => all.push(DEPTH),
            _ => {}
        }
    }
    all
}

fn jpeg_keep(old: &[u8], mut new: Vec<u8>) -> Vec<u8> {
    let mut extra = Vec::new();
    let mut put = |kind: u8, data: &[&[u8]]| {
        let data = data.concat();
        if let Ok(len) = u16::try_from(data.len() + 2) {
            extra.extend_from_slice(&[0xFF, kind]);
            extra.extend_from_slice(&len.to_be_bytes());
            extra.extend_from_slice(&data);
        }
    };
    let mut dots = None;
    for (kind, at) in jpeg_parts(old).0 {
        let p = &old[at];
        match kind {
            // How many dots go on an inch.
            0xE0 if p.starts_with(b"JFIF\0") && p.len() >= 12 && p[7] != 0 => dots = Some(&p[7..12]),
            0xE1 => {
                if let Some(x) = p.strip_prefix(XMP).and_then(xmp_kept) {
                    put(kind, &[XMP, &x]);
                }
            }
            0xED => {
                if let Some(i) = iptc(p).filter(|i| i.len() > PHOTOSHOP.len()) {
                    put(kind, &[&i]);
                }
            }
            0xFE => put(kind, &[p]),
            _ => {}
        }
    }
    let parts = jpeg_parts(&new).0;
    let first = |ok: &dyn Fn(u8, &[u8]) -> bool| parts.iter().find(|(k, at)| ok(*k, &new[at.clone()])).map(|(_, at)| at.clone());
    let (jfif, exif) = (first(&|k, p| k == 0xE0 && p.starts_with(b"JFIF\0") && p.len() >= 12), first(&|k, p| k == 0xE1 && p.starts_with(b"Exif\0\0")));
    let at = exif.or(jfif.clone()).map_or(2, |r| r.end);
    if let (Some(dots), Some(jfif)) = (dots, jfif) {
        new[jfif.start + 7..jfif.start + 12].copy_from_slice(dots);
    }
    new.splice(at..at, extra);
    new
}

// ---- PNG -------------------------------------------------------------------------------

/// One of a PNG's parts as it goes into the new file. None if it can't.
fn png_part(kind: &[u8; 4], p: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    match kind {
        // A copy of the picture may have been turned, so only where both ways are the same.
        b"pHYs" => (p.len() == 9 && p[..4] == p[4..8]).then(|| p.to_vec()),
        b"eXIf" => metadata::for_new_picture(p, width, height),
        // Some programs hide a small copy of the picture in here.
        b"tEXt" | b"zTXt" => (!p.starts_with(b"Raw profile type")).then(|| p.to_vec()),
        b"iTXt" => match p.strip_prefix(b"XML:com.adobe.xmp\0") {
            // Packed or not, how, the language, the word in that language.
            Some(x) => x.starts_with(&[0]).then(|| xmp_kept(p)).flatten(),
            None => Some(p.to_vec()),
        },
        b"tIME" => Some(p.to_vec()),
        _ => None,
    }
}

fn png_lost(old: &[u8]) -> Vec<&'static str> {
    // How the pixels are to be drawn. They have been, by now.
    const DRAWN: &[&[u8; 4]] = &[
        b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI", b"bKGD", b"hIST", b"sPLT", b"vpAg", b"oFFs",
    ];
    let (mut all, mut end) = (vec![], old.len());
    for (kind, at) in crate::pixels::chunks(old) {
        if &kind == b"IHDR" && old[at.clone()].get(8) == Some(&16) {
            all.push(DEPTH);
        }
        if !DRAWN.contains(&&kind) && png_part(&kind, &old[at.clone()], 1, 1).is_none() {
            all.push(INFO);
        }
        if &kind == b"IEND" {
            end = at.end + 4;
            break;
        }
    }
    all.extend(behind(&old[end..]));
    all
}

fn png_keep(old: &[u8], new: Vec<u8>, width: u32, height: u32) -> Vec<u8> {
    let parts = crate::pixels::chunks(old).filter_map(|(kind, at)| Some((kind, png_part(&kind, &old[at], width, height)?)));
    crate::pixels::with_chunks(new, parts)
}

// ---- WebP ------------------------------------------------------------------------------

/// A WebP's parts. None if it's damaged.
fn webp_parts(b: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WEBP" {
        return None;
    }
    let (mut parts, mut at) = (vec![], 12);
    while at + 8 <= b.len() {
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        let end = (at + 8).checked_add(len)?;
        parts.push((b[at..at + 4].try_into().ok()?, b.get(at + 8..end)?));
        at = end + len % 2;
    }
    Some(parts)
}

/// Are its pixels kept exactly?
pub fn webp_lossless(b: &[u8]) -> bool {
    webp_parts(b).is_some_and(|p| p.iter().any(|(k, _)| k == b"VP8L"))
}

fn webp_exif(p: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    metadata::for_new_picture(p.strip_prefix(b"Exif\0\0").unwrap_or(p), width, height)
}

fn webp_lost(old: &[u8]) -> Vec<&'static str> {
    let Some(parts) = webp_parts(old) else { return vec![INFO] };
    let fine = |(kind, p): &([u8; 4], &[u8])| match kind {
        b"VP8X" | b"VP8 " | b"VP8L" | b"ALPH" | b"ICCP" => true,
        b"EXIF" => webp_exif(p, 1, 1).is_some(),
        b"XMP " => xmp_kept(p).is_some(),
        _ => false,
    };
    if parts.iter().all(fine) { vec![] } else { vec![INFO] }
}

fn webp_keep(old: &[u8], new: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let old = webp_parts(old)?;
    let find = |kind: &[u8; 4]| old.iter().find(|(k, _)| k == kind).map(|(_, p)| *p);
    let exif = find(b"EXIF").and_then(|p| webp_exif(p, width, height));
    let xmp = find(b"XMP ").and_then(xmp_kept);
    if exif.is_none() && xmp.is_none() {
        return None;
    }
    let parts = webp_parts(new)?;
    let (kind, p) = parts.first()?;
    let mut flags = match kind {
        b"VP8X" => *p.first()?,
        // Its fifth byte says, among other things, whether anything is see-through.
        b"VP8L" => p.get(4)? & 0x10,
        _ => 0,
    };
    flags |= if exif.is_some() { 0x08 } else { 0 } | if xmp.is_some() { 0x04 } else { 0 };
    let size = |n: u32| n.checked_sub(1).filter(|n| *n < 1 << 24).map(u32::to_le_bytes);
    let head = [&[flags, 0, 0, 0][..], &size(width)?[..3], &size(height)?[..3]].concat();
    let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
    let pixels = parts.iter().filter(|(k, _)| !matches!(k, b"VP8X" | b"EXIF" | b"XMP ")).copied();
    let extra = [(b"EXIF", &exif), (b"XMP ", &xmp)];
    let extra = extra.iter().filter_map(|(k, p)| Some((**k, p.as_deref()?)));
    for (kind, p) in std::iter::once((*b"VP8X", &head[..])).chain(pixels).chain(extra) {
        out.extend_from_slice(&kind);
        out.extend_from_slice(&u32::try_from(p.len()).ok()?.to_le_bytes());
        out.extend_from_slice(p);
        if p.len() % 2 == 1 {
            out.push(0);
        }
    }
    let len = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&len.to_le_bytes());
    Some(out)
}

// ---- TIFF and BMP ----------------------------------------------------------------------

/// A TIFF's first list: number, kind, how many, and where the value is.
pub struct Tags<'a> {
    b: &'a [u8],
    le: bool,
    all: Vec<(u16, u16, u32, usize)>,
}

impl Tags<'_> {
    fn read(b: &[u8]) -> Option<Tags<'_>> {
        let first = Tags { b, le: b.starts_with(b"II"), all: vec![] }.n32(4)?;
        Tags::list(b, first as usize)
    }
    fn list(b: &[u8], list: usize) -> Option<Tags<'_>> {
        let mut t = Tags { b, le: b.starts_with(b"II"), all: vec![] };
        for i in 0..t.n16(list)? as usize {
            let e = list + 2 + i * 12;
            let (kind, many) = (t.n16(e + 2)?, t.n32(e + 4)?);
            let size = match kind { 3 | 8 => 2, 4 | 9 | 11 | 13 => 4, 5 | 10 | 12 => 8, _ => 1u64 };
            let at = if size * u64::from(many) <= 4 { e + 8 } else { t.n32(e + 8)? as usize };
            t.all.push((t.n16(e)?, kind, many, at));
        }
        Some(t)
    }
    fn n16(&self, at: usize) -> Option<u16> {
        let v = self.b.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(v) } else { u16::from_be_bytes(v) })
    }
    fn n32(&self, at: usize) -> Option<u32> {
        let v = self.b.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) })
    }
    fn find(&self, tag: u16, kind: u16) -> Option<usize> {
        self.all.iter().find(|t| t.0 == tag && t.1 == kind).map(|t| t.3)
    }
    /// How many dots go on an inch or a centimetre, the same both ways: the two halves of the number, and the unit.
    fn dots(&self) -> Option<(u32, u32, u16)> {
        let both = |tag| { let at = self.find(tag, 5)?; Some((self.n32(at)?, self.n32(at + 4)?)) };
        let (x, y) = (both(282)?, both(283)?);
        (x == y).then_some((x.0, x.1, self.find(296, 3).map_or(Some(2), |at| self.n16(at))?))
    }
}

/// Does a text in this photo information claim more than any camera writes? Reading one takes 24 times its size.
pub fn huge_text(b: &[u8]) -> bool {
    let mut lists: Vec<usize> = Tags { b, le: b.starts_with(b"II"), all: vec![] }.n32(4).map(|n| n as usize).into_iter().collect();
    let mut at = 0;
    while let Some(&list) = lists.get(at) {
        at += 1;
        for (tag, kind, many, value) in Tags::list(b, list).map(|t| t.all).unwrap_or_default() {
            if kind == 2 && many > 1 << 16 {
                return true;
            }
            // The lists of the camera, the place, and one more.
            if matches!(tag, 0x8769 | 0x8825 | 0xA005) {
                lists.extend(Tags { b, le: b.starts_with(b"II"), all: vec![] }.n32(value).map(|n| n as usize));
            }
        }
        if lists.len() > 16 {
            return true;
        }
    }
    false
}

fn tiff_lost(old: &[u8]) -> Vec<&'static str> {
    let Some(t) = Tags::read(old) else { return vec![INFO] };
    let mut all = vec![];
    for &(tag, _, many, at) in &t.all {
        match tag {
            // How many bits a colour has, whether they are whole numbers, and CMYK.
            258 if (0..many.min(8) as usize).any(|i| t.n16(at + i * 2).is_some_and(|n| n > 8)) => all.push(DEPTH),
            339 if t.n16(at).is_some_and(|n| n == 3) => all.push(DEPTH),
            262 if t.n16(at) == Some(5) => all.push(DEPTH),
            282 | 283 if t.dots().is_none() => all.push(INFO),
            // How the pixels are kept and drawn, and which program wrote them.
            254..=259 | 262 | 266 | 273 | 274 | 277..=284 | 290..=293 | 296 | 297 | 301 | 305 | 317..=325 | 332 | 334 | 336..=341 | 347 | 512..=521 | 529..=532 | 34675 => {}
            _ => all.push(INFO),
        }
    }
    all
}

fn tiff_keep(old: &[u8], mut new: Vec<u8>) -> Vec<u8> {
    let Some((a, b, unit)) = Tags::read(old).and_then(|t| t.dots()) else { return new };
    let Some((le, x, y, u)) = Tags::read(&new).and_then(|t| Some((t.le, t.find(282, 5)?, t.find(283, 5)?, t.find(296, 3)?))) else { return new };
    let b32 = |n: u32| if le { n.to_le_bytes() } else { n.to_be_bytes() };
    if x.max(y) + 8 <= new.len() && u + 2 <= new.len() {
        for at in [x, y] {
            new[at..at + 4].copy_from_slice(&b32(a));
            new[at + 4..at + 8].copy_from_slice(&b32(b));
        }
        new[u..u + 2].copy_from_slice(&if le { unit.to_le_bytes() } else { unit.to_be_bytes() });
    }
    new
}

/// How many dots go on a metre, the same both ways.
fn bmp_keep(old: &[u8], mut new: Vec<u8>) -> Vec<u8> {
    let long = |b: &[u8]| b.len() >= 46 && b[14] >= 40;
    if long(old) && long(&new) && old[38..42] == old[42..46] {
        new[38..46].copy_from_slice(&old[38..46]);
    }
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixels::{decode, encode, OPENED};
    use image::codecs::{jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder};
    use image::DynamicImage;

    const TAGS: &[u8] = b"<x:xmpmeta><rdf:RDF tiff:Orientation=\"6\" dc:subject=\"fox\"/></x:xmpmeta>";

    fn exif() -> Vec<u8> {
        // Little-endian, one entry: turned to the right.
        [&b"II*\0\x08\0\0\0\x01\0"[..], &[0x12, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]].concat()
    }
    fn jpeg(parts: &[(u8, &[u8])], behind: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        encode(&DynamicImage::new_rgb8(6, 4), JpegEncoder::new(&mut v), None, None).unwrap();
        let extra: Vec<u8> = parts.iter().flat_map(|(k, p)| [&[0xFF, *k][..], &(p.len() as u16 + 2).to_be_bytes(), p].concat()).collect();
        v.splice(2..2, extra);
        v.extend_from_slice(behind);
        v
    }
    fn png(parts: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
        let mut v = Vec::new();
        encode(&DynamicImage::new_rgb8(6, 4), PngEncoder::new(&mut v), None, None).unwrap();
        crate::pixels::with_chunks(v, parts.into_iter())
    }

    #[test]
    fn a_jpeg_keeps_captions_and_names_what_goes() {
        let block = |id: u8, data: &[u8]| [&b"8BIM\x04"[..], &[id, 0, 0], &(data.len() as u32).to_be_bytes(), data, if data.len() % 2 == 1 { &[0] } else { &[] }].concat();
        let photoshop = [PHOTOSHOP, &block(0x0C, b"small picture"), &block(0x04, b"caption")].concat();
        let xmp = [XMP, TAGS].concat();
        let old = jpeg(&[(0xE1, &xmp), (0xED, &photoshop), (0xFE, b"a note")], b"\0\0");
        assert!(lost("jpg", &old).is_empty());
        let new = keep("jpg", &old, metadata::carry(Some(&exif()), jpeg(&[], b""), metadata::Keep::All, 6, 4), 6, 4);
        assert_eq!(decode(&new, OPENED).unwrap().img.width(), 6);
        assert!(holds(&new, b"caption") && holds(&new, b"a note") && holds(&new, b"tiff:Orientation=\"1\" dc:subject=\"fox\""));
        assert!(!holds(&new, b"small picture"));
        assert!(lost("jpg", &new).is_empty());

        for (parts, behind, what) in [
            (&[][..], &b"\0\0\0\x18ftypmp42 a video"[..], &[VIDEO][..]),
            (&[], &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2][..], &[PICTURE]),
            (&[], b"notes of a phone", &[INFO]),
            (&[(0xE1, &b"http://ns.adobe.com/xmp/extension/\0"[..])], b"", &[INFO]),
            (&[(0xE1, &b"http://ns.adobe.com/xap/1.0/\0<rdf:RDF xmpGImg:image=\"\""[..])], b"", &[INFO]),
            (&[(0xE1, b"Exif\0\0damaged")], b"", &[INFO]),
            (&[(0xE2, b"ICC_PROFILE\0\x01\x01")], b"", &[]),
        ] {
            assert_eq!(lost("jpg", &jpeg(parts, behind)), what, "{parts:?}");
        }
    }

    #[test]
    fn a_png_keeps_its_text_and_resolution() {
        let dots = [0, 0, 0x2E, 0x23, 0, 0, 0x2E, 0x23, 1];
        let old = png(vec![(*b"pHYs", dots.to_vec()), (*b"tEXt", b"parameters\0a fox".to_vec()), (*b"eXIf", exif()), (*b"gAMA", vec![0, 0, 0xB1, 0x8F])]);
        assert!(lost("png", &old).is_empty());
        let new = keep("png", &old, png(vec![]), 6, 4);
        let parts: Vec<_> = crate::pixels::chunks(&new).map(|(k, r)| (k, &new[r])).collect();
        assert!(parts.contains(&(*b"pHYs", &dots[..])) && parts.contains(&(*b"tEXt", b"parameters\0a fox")));
        assert!(parts.iter().any(|(k, _)| k == b"eXIf") && !parts.iter().any(|(k, _)| k == b"gAMA"));
        let read = decode(&new, OPENED).unwrap().img;
        assert_eq!((read.width(), read.height()), (6, 4)); // upright: not turned a second time
        for (kind, holds) in [(b"tEXt", &b"Raw profile type exif\0a small picture"[..]), (b"caBX", b"x"), (b"iTXt", b"XML:com.adobe.xmp\0\x01\0\0\0packed"), (b"pHYs", &[0, 0, 0, 1, 0, 0, 0, 2, 1])] {
            let old = png(vec![(*kind, holds.to_vec())]);
            assert_eq!(lost("png", &old), [INFO]);
            assert_eq!(keep("png", &old, png(vec![]), 6, 4), png(vec![]));
        }
        let mut deep = Vec::new();
        encode(&DynamicImage::new_rgb16(2, 2), PngEncoder::new(&mut deep), None, None).unwrap();
        assert_eq!(lost("png", &deep), [DEPTH]);
    }

    #[test]
    fn a_webp_keeps_its_photo_information() {
        let webp = |exif: Option<Vec<u8>>, img: DynamicImage| { let mut v = Vec::new(); encode(&img, WebPEncoder::new_lossless(&mut v), None, exif).unwrap(); v };
        let plain = webp(None, DynamicImage::new_rgb8(6, 4));
        let mut old = webp(Some(exif()), DynamicImage::new_rgb8(6, 4));
        old.extend_from_slice(&[&b"XMP "[..], &(TAGS.len() as u32).to_le_bytes(), TAGS, &[0][..TAGS.len() % 2]].concat());
        assert!(webp_lossless(&old) && lost("webp", &old).is_empty());
        for (new, clear) in [(plain, false), (webp(None, DynamicImage::new_rgba8(6, 4)), true)] {
            let out = keep("webp", &old, new, 6, 4);
            let read = decode(&out, OPENED).unwrap();
            assert_eq!((read.img.width(), read.img.height(), read.img.color().has_alpha()), (6, 4, clear));
            assert!(read.exif.is_some() && holds(&out, b"tiff:Orientation=\"1\""));
            assert_eq!(u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize, out.len() - 8);
        }
        let bare = webp(None, DynamicImage::new_rgb8(6, 4));
        assert_eq!(keep("webp", &bare, bare.clone(), 6, 4), bare);
    }

    #[test]
    fn a_tiff_and_a_bmp_keep_their_resolution() {
        let make = |img: DynamicImage, kind| { let mut v = std::io::Cursor::new(Vec::new()); img.write_to(&mut v, kind).unwrap(); v.into_inner() };
        let new = make(DynamicImage::new_rgb8(6, 4), image::ImageFormat::Tiff);
        let mut old = new.clone();
        let (x, y, u) = { let t = Tags::read(&old).unwrap(); (t.find(282, 5).unwrap(), t.find(283, 5).unwrap(), t.find(296, 3).unwrap()) };
        for at in [x, y] { old[at..at + 4].copy_from_slice(&300u32.to_le_bytes()); }
        old[u] = 2;
        assert!(lost("tif", &old).is_empty(), "{:?}", Tags::read(&old).unwrap().all);
        assert_eq!(keep("tif", &old, new, 6, 4), old);
        assert_eq!(lost("tif", &make(DynamicImage::new_rgb16(6, 4), image::ImageFormat::Tiff)), [DEPTH]);
        assert_eq!(lost("tif", b"II*\0"), [INFO]);
        let new = make(DynamicImage::new_rgb8(6, 4), image::ImageFormat::Bmp);
        let mut old = new.clone();
        for at in [38, 42] { old[at..at + 4].copy_from_slice(&11811u32.to_le_bytes()); }
        assert_eq!(keep("bmp", &old, new, 6, 4), old);
    }
}
