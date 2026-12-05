//! Lossless JPEG rotation by rewriting the EXIF Orientation tag.
//!
//! The pixels are never touched: we only change (or add) the Orientation value,
//! which every modern viewer, browser and Windows itself honours.

/// Orientation after rotating the displayed image 90° clockwise.
fn cw(o: u16) -> u16 {
    match o {
        1 => 6,
        6 => 3,
        3 => 8,
        8 => 1,
        2 => 7,
        7 => 4,
        4 => 5,
        5 => 2,
        _ => 6,
    }
}

/// Orientation after flipping the displayed image horizontally.
fn flip_h(o: u16) -> u16 {
    match o {
        1 => 2,
        2 => 1,
        3 => 4,
        4 => 3,
        5 => 8,
        8 => 5,
        6 => 7,
        7 => 6,
        _ => 2,
    }
}

pub fn compose(o: u16, quarter_turns_cw: i32) -> u16 {
    let turns = quarter_turns_cw.rem_euclid(4);
    let mut o = if (1..=8).contains(&o) { o } else { 1 };
    for _ in 0..turns {
        o = cw(o);
    }
    o
}

#[allow(dead_code)]
pub fn compose_flip(o: u16) -> u16 {
    flip_h(if (1..=8).contains(&o) { o } else { 1 })
}

pub enum Outcome {
    /// New file bytes with the orientation tag patched or inserted.
    Patched(Vec<u8>),
    /// The file has EXIF but no orientation tag in a place we can patch safely.
    NeedsReencode,
}

struct Tiff<'a> {
    data: &'a [u8],
    le: bool,
}

impl<'a> Tiff<'a> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.data.get(at..at + 2)?;
        Some(if self.le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.data.get(at..at + 4)?;
        Some(if self.le {
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        } else {
            u32::from_be_bytes([b[0], b[1], b[2], b[3]])
        })
    }
}

/// Finds the absolute byte offset of the Orientation value (2 bytes) and the endianness.
fn find_orientation(file: &[u8], tiff_start: usize, tiff_len: usize) -> Option<(usize, bool)> {
    let data = file.get(tiff_start..tiff_start + tiff_len)?;
    let le = match data.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let t = Tiff { data, le };
    if t.u16(2)? != 42 {
        return None;
    }
    let ifd = t.u32(4)? as usize;
    let count = t.u16(ifd)? as usize;
    for i in 0..count {
        let e = ifd + 2 + i * 12;
        if t.u16(e)? == 0x0112 {
            let typ = t.u16(e + 2)?;
            let n = t.u32(e + 4)?;
            // The value itself must be inside the segment too: callers read and write it.
            if typ != 3 || n != 1 || t.u16(e + 8).is_none() {
                return None;
            }
            return Some((tiff_start + e + 8, le));
        }
    }
    None
}

fn read_u16(file: &[u8], at: usize, le: bool) -> u16 {
    let b = [file[at], file[at + 1]];
    if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }
}

fn write_u16(file: &mut [u8], at: usize, v: u16, le: bool) {
    let b = if le { v.to_le_bytes() } else { v.to_be_bytes() };
    file[at] = b[0];
    file[at + 1] = b[1];
}

/// A minimal APP1 Exif segment holding only an Orientation tag.
fn minimal_exif(orientation: u16) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"MM\0\x2a");
    tiff.extend_from_slice(&8u32.to_be_bytes());
    tiff.extend_from_slice(&1u16.to_be_bytes()); // one entry
    tiff.extend_from_slice(&0x0112u16.to_be_bytes());
    tiff.extend_from_slice(&3u16.to_be_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&orientation.to_be_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_be_bytes()); // no next IFD
    let mut seg = vec![0xFF, 0xE1];
    let len = (2 + 6 + tiff.len()) as u16;
    seg.extend_from_slice(&len.to_be_bytes());
    seg.extend_from_slice(b"Exif\0\0");
    seg.extend_from_slice(&tiff);
    seg
}

/// Reads the current orientation (1 when absent).
#[cfg(test)]
pub fn current(file: &[u8]) -> u16 {
    match locate(file) {
        Some(Loc::Tag(at, le)) => read_u16(file, at, le),
        _ => 1,
    }
}

enum Loc {
    Tag(usize, bool),
    ExifWithoutTag,
    NoExif(usize), // insertion point
}

fn locate(file: &[u8]) -> Option<Loc> {
    if file.len() < 4 || file[0] != 0xFF || file[1] != 0xD8 {
        return None;
    }
    let mut pos = 2;
    let mut insert_at = 2;
    while pos + 4 <= file.len() {
        if file[pos] != 0xFF {
            return None;
        }
        let marker = file[pos + 1];
        if marker == 0xD8 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            pos += 2;
            continue;
        }
        if marker == 0xFF {
            pos += 1;
            continue;
        }
        if marker == 0xDA || marker == 0xD9 {
            break; // start of scan: no more metadata
        }
        let len = u16::from_be_bytes([file[pos + 2], file[pos + 3]]) as usize;
        // A segment that is shorter than its own length field, or runs past the end of the file,
        // means the file is damaged: don't touch it.
        if len < 2 || pos + 2 + len > file.len() {
            return None;
        }
        let body = pos + 4;
        if marker == 0xE0 {
            insert_at = pos + 2 + len; // after JFIF APP0
        }
        if marker == 0xE1 && file.get(body..body + 6) == Some(b"Exif\0\0") {
            let tiff_start = body + 6;
            let tiff_len = len.saturating_sub(8);
            return Some(match find_orientation(file, tiff_start, tiff_len) {
                Some((at, le)) => Loc::Tag(at, le),
                None => Loc::ExifWithoutTag,
            });
        }
        pos += 2 + len;
    }
    Some(Loc::NoExif(insert_at))
}

pub fn rotate(file: &[u8], quarter_turns_cw: i32) -> Option<Outcome> {
    match locate(file)? {
        Loc::Tag(at, le) => {
            let mut out = file.to_vec();
            let o = read_u16(file, at, le);
            write_u16(&mut out, at, compose(o, quarter_turns_cw), le);
            Some(Outcome::Patched(out))
        }
        Loc::NoExif(insert_at) => {
            let o = compose(1, quarter_turns_cw);
            let mut out = Vec::with_capacity(file.len() + 40);
            out.extend_from_slice(&file[..insert_at]);
            out.extend_from_slice(&minimal_exif(o));
            out.extend_from_slice(&file[insert_at..]);
            Some(Outcome::Patched(out))
        }
        Loc::ExifWithoutTag => Some(Outcome::NeedsReencode),
    }
}

/// The same JPEG with its orientation set to `o` (patched or added). None if it can't be done
/// without re-encoding.
pub fn with_orientation(file: &[u8], o: u16) -> Option<Vec<u8>> {
    match locate(file)? {
        Loc::Tag(at, le) => {
            let mut out = file.to_vec();
            write_u16(&mut out, at, o, le);
            Some(out)
        }
        Loc::NoExif(insert_at) => {
            let mut out = Vec::with_capacity(file.len() + 40);
            out.extend_from_slice(&file[..insert_at]);
            out.extend_from_slice(&minimal_exif(o));
            out.extend_from_slice(&file[insert_at..]);
            Some(out)
        }
        Loc::ExifWithoutTag => None,
    }
}

/// Where a new APP1 segment goes: after SOI and any JFIF APP0.
pub fn app1_insert_point(file: &[u8]) -> Option<usize> {
    if file.len() < 4 || file[0] != 0xFF || file[1] != 0xD8 {
        return None;
    }
    if file[2] == 0xFF && file[3] == 0xE0 && file.len() >= 6 {
        let len = u16::from_be_bytes([file[4], file[5]]) as usize;
        if 4 + len <= file.len() {
            return Some(4 + len);
        }
    }
    Some(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_segment_lengths_are_refused() {
        // APP0 claims 65535 bytes in a 6-byte file: used to panic when rotating.
        assert!(rotate(&[0xFF, 0xD8, 0xFF, 0xE0, 0xFF, 0xFF], 1).is_none());
        assert!(rotate(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x01, 0xFF, 0xD9], 1).is_none());
    }

    #[test]
    fn four_turns_is_identity() {
        for o in 1..=8 {
            assert_eq!(compose(o, 4), o);
            assert_eq!(compose(compose(o, 1), -1), o);
        }
    }

    #[test]
    fn inserts_and_patches() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xDA, 0, 2, 0xFF, 0xD9];
        let Some(Outcome::Patched(a)) = rotate(&jpeg, 1) else { panic!() };
        assert_eq!(current(&a), 6);
        let Some(Outcome::Patched(b)) = rotate(&a, 1) else { panic!() };
        assert_eq!(current(&b), 3);
        assert_eq!(b.len(), a.len());
    }
}
