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

/// The same TIFF structure (a photo's EXIF block, or a whole TIFF file) with its first Orientation
/// changed by `new`. Only those two bytes change. If there's no usable tag, the first directory is
/// written again at the end, with one, and everything else stays where it is.
pub fn turn_tiff(data: &[u8], new: impl Fn(u16) -> u16) -> Option<Vec<u8>> {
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
    let end = ifd.checked_add(2 + count * 12)?;
    let next = data.get(end..end + 4)?;
    let mut out = data.to_vec();
    let mut entries: Vec<&[u8]> = Vec::with_capacity(count + 1);
    let mut was = 1;
    for i in 0..count {
        let e = ifd + 2 + i * 12;
        if t.u16(e)? != 0x0112 {
            entries.push(&data[e..e + 12]);
            continue;
        }
        match (t.u16(e + 2)?, t.u32(e + 4)?) {
            (3, 1) => {
                write_u16(&mut out, e + 8, new(t.u16(e + 8)?), le);
                return Some(out);
            }
            (4, 1) => was = t.u32(e + 8)?.min(9) as u16,
            _ => {}
        }
    }
    let b16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let b32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let mut tag = Vec::with_capacity(12);
    tag.extend_from_slice(&b16(0x0112));
    tag.extend_from_slice(&b16(3)); // SHORT
    tag.extend_from_slice(&b32(1));
    tag.extend_from_slice(&b16(new(was)));
    tag.extend_from_slice(&[0, 0]);
    let number = |e: &[u8]| if le { u16::from_le_bytes([e[0], e[1]]) } else { u16::from_be_bytes([e[0], e[1]]) };
    let at = entries.iter().position(|e| number(e) > 0x0112).unwrap_or(entries.len());
    entries.insert(at, &tag);
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let start = u32::try_from(out.len()).ok()?;
    out.extend_from_slice(&b16(u16::try_from(entries.len()).ok()?));
    for e in &entries {
        out.extend_from_slice(e);
    }
    out.extend_from_slice(next);
    out[4..8].copy_from_slice(&b32(start));
    Some(out)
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

enum Loc {
    /// The EXIF segment (marker and length included).
    Exif(std::ops::Range<usize>),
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
        if marker == 0xE1 && len >= 8 && file.get(body..body + 6) == Some(b"Exif\0\0") {
            return Some(Loc::Exif(pos..pos + 2 + len));
        }
        pos += 2 + len;
    }
    Some(Loc::NoExif(insert_at))
}

/// The same JPEG with its orientation changed by `new`. The pixels and all other information stay
/// as they are. None if the file or its EXIF is damaged.
fn turn(file: &[u8], new: impl Fn(u16) -> u16) -> Option<Vec<u8>> {
    let (cut, seg) = match locate(file)? {
        Loc::Exif(seg) => {
            let tiff = turn_tiff(&file[seg.start + 10..seg.end], new)?;
            let len = u16::try_from(tiff.len() + 8).ok()?;
            let mut v = vec![0xFF, 0xE1];
            v.extend_from_slice(&len.to_be_bytes());
            v.extend_from_slice(b"Exif\0\0");
            v.extend_from_slice(&tiff);
            (seg, v)
        }
        Loc::NoExif(at) => (at..at, minimal_exif(new(1))),
    };
    Some([&file[..cut.start], &seg, &file[cut.end..]].concat())
}

pub fn rotate(file: &[u8], quarter_turns_cw: i32) -> Option<Vec<u8>> {
    turn(file, |o| compose(o, quarter_turns_cw))
}

/// The same JPEG with its orientation set to `o`.
pub fn with_orientation(file: &[u8], o: u16) -> Option<Vec<u8>> {
    turn(file, |_| o)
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

    fn current(file: &[u8]) -> u16 {
        let ex = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(file)).unwrap();
        ex.get_field(exif::Tag::Orientation, exif::In::PRIMARY).unwrap().value.get_uint(0).unwrap() as u16
    }

    #[test]
    fn inserts_and_patches() {
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xDA, 0, 2, 0xFF, 0xD9];
        let a = rotate(&jpeg, 1).unwrap();
        assert_eq!(current(&a), 6);
        let b = rotate(&a, 1).unwrap();
        assert_eq!(current(&b), 3);
        assert_eq!(b.len(), a.len());
        assert_eq!(current(&with_orientation(&b, 8).unwrap()), 8);
    }

    #[test]
    fn adds_the_tag_to_photo_information_without_one() {
        for le in [true, false] {
            let n16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
            let n32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
            let mut tiff = if le { b"II".to_vec() } else { b"MM".to_vec() };
            tiff.extend(n16(42));
            tiff.extend(n32(8));
            tiff.extend(n16(2));
            for (tag, at) in [(0x010Fu16, 38u32), (0x0131, 46)] {
                tiff.extend(n16(tag));
                tiff.extend(n16(2));
                tiff.extend(n32(8));
                tiff.extend(n32(at));
            }
            tiff.extend(n32(0));
            tiff.extend(b"TestCam\0Gazou 1\0");
            let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
            jpeg.extend(((tiff.len() + 8) as u16).to_be_bytes());
            jpeg.extend(b"Exif\0\0");
            jpeg.extend(&tiff);
            let pixels = [0xFF, 0xDA, 0, 2, 1, 2, 3, 0xFF, 0xD9];
            jpeg.extend(pixels);
            let out = rotate(&jpeg, 1).unwrap();
            assert_eq!(current(&out), 6);
            assert!(out.ends_with(&pixels));
            let ex = exif::Reader::new().read_from_container(&mut std::io::Cursor::new(&out)).unwrap();
            let text = |t| ex.get_field(t, exif::In::PRIMARY).unwrap().display_value().to_string();
            assert_eq!((text(exif::Tag::Make), text(exif::Tag::Software)), ("\"TestCam\"".into(), "\"Gazou 1\"".into()));
            // The next turn changes the tag in place.
            assert_eq!(rotate(&out, 1).unwrap().len(), out.len());
        }
    }

    #[test]
    fn damaged_photo_information_is_left_alone() {
        let jpeg = [&[0xFF, 0xD8, 0xFF, 0xE1, 0, 16][..], b"Exif\0\0II*\0\xff\xff\xff\x7f", &[0xFF, 0xDA, 0, 2, 0xFF, 0xD9]].concat();
        assert!(rotate(&jpeg, 1).is_none());
    }
}
