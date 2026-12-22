//! Camera RAW files: Gazou shows the full-size JPEG preview that cameras embed in them.
//!
//! Every common RAW format (CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF) carries one or more JPEG
//! previews; modern cameras store one at full resolution. Finding the largest is far faster than
//! developing the raw sensor data, and shows the picture as the camera rendered it.

use std::ops::Range;

/// Width, height and byte range of the JPEG starting at `start` (at an SOI marker), if it parses.
/// `pos` is how far it looked.
fn jpeg_at(b: &[u8], start: usize, pos: &mut usize) -> Option<(u32, u32, Range<usize>)> {
    let be16 = |at: usize| -> Option<usize> { Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize) };
    *pos = start + 2;
    let mut size = None;
    loop {
        // Markers may be padded with extra 0xFF bytes.
        while b.get(*pos) == Some(&0xFF) && b.get(*pos + 1) == Some(&0xFF) {
            *pos += 1;
        }
        if *b.get(*pos)? != 0xFF {
            return None;
        }
        let m = *b.get(*pos + 1)?;
        match m {
            0xD9 => return size.map(|(w, h)| (w, h, start..*pos + 2)),
            0xD0..=0xD7 | 0x01 => {
                *pos += 2;
                continue;
            }
            _ => {}
        }
        let len = be16(*pos + 2)?;
        if len < 2 {
            return None;
        }
        // SOF0..SOF15, except DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let h = be16(*pos + 5)? as u32;
            let w = be16(*pos + 7)? as u32;
            if w == 0 || h == 0 {
                return None;
            }
            size = Some((w, h));
        }
        *pos += 2 + len;
        if m == 0xDA {
            // Entropy-coded data runs to the next marker that isn't a stuffed byte or a restart.
            loop {
                let Some(at) = b.get(*pos..)?.iter().position(|&x| x == 0xFF) else {
                    *pos = b.len();
                    return None;
                };
                let at = *pos + at;
                *pos = at;
                let next = *b.get(at + 1)?;
                if next == 0 || (0xD0..=0xD7).contains(&next) {
                    *pos = at + 2;
                } else if next == 0xFF {
                    *pos = at + 1;
                } else {
                    break;
                }
            }
        }
    }
}

/// Every embedded JPEG: its size and byte range. A preview's own EXIF thumbnail sits inside it and
/// isn't counted.
fn jpegs(b: &[u8]) -> Vec<(u32, u32, Range<usize>)> {
    let mut all = Vec::new();
    let mut at = 0;
    // A crafted file can have thousands of starts that each lead through the whole file.
    let mut wasted = 0;
    // Or as many whole ones of a few bytes. Real files have a handful.
    while at + 3 <= b.len() && all.len() < 100 && wasted <= b.len().saturating_mul(8) {
        let Some(i) = b[at..].iter().position(|&x| x == 0xFF) else { break };
        let i = at + i;
        if b.get(i + 1) == Some(&0xD8) && b.get(i + 2) == Some(&0xFF) {
            let mut end = i;
            if let Some(found) = jpeg_at(b, i, &mut end) {
                at = found.2.end;
                all.push(found);
                continue;
            }
            wasted += end - i;
        }
        at = i + 1;
    }
    all
}

fn area(j: &(u32, u32, Range<usize>)) -> u64 {
    j.0 as u64 * j.1 as u64
}

/// The byte range of the largest embedded JPEG, and its size.
pub fn largest_jpeg(b: &[u8]) -> Option<(u32, u32, Range<usize>)> {
    jpegs(b).into_iter().rev().max_by_key(area)
}

/// The smallest embedded JPEG that's still big enough for a thumbnail and has the same shape as the
/// largest. (The tiniest ones often have black bars.)
pub fn small_jpeg(b: &[u8]) -> Option<Range<usize>> {
    let all = jpegs(b);
    let shape = |j: &(u32, u32, Range<usize>)| j.0 as f32 / j.1 as f32;
    let largest = all.iter().rev().max_by_key(|j| area(j)).filter(|j| j.0.max(j.1) >= 1000)?;
    all.iter().filter(|j| j.0.max(j.1) >= 320 && (shape(j) / shape(largest) - 1.0).abs() < 0.03).min_by_key(|j| area(j)).map(|j| j.2.clone())
}

/// The Orientation tag of the TIFF structure at `t` (TIFF-based RAWs start with one; CR3 keeps
/// one in its CMT1 box). The magic number isn't checked: ORF and RW2 use their own.
fn tiff_orientation(t: &[u8]) -> Option<u16> {
    let le = match t.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let x = t.get(at..at + 2)?;
        Some(if le { u16::from_le_bytes([x[0], x[1]]) } else { u16::from_be_bytes([x[0], x[1]]) })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let x = t.get(at..at + 4)?;
        Some(if le { u32::from_le_bytes([x[0], x[1], x[2], x[3]]) } else { u32::from_be_bytes([x[0], x[1], x[2], x[3]]) })
    };
    let ifd = u32_at(4)? as usize;
    let count = u16_at(ifd)? as usize;
    if count > 1000 {
        return None;
    }
    (0..count).find_map(|i| {
        let e = ifd + 2 + i * 12;
        (u16_at(e)? == 0x0112 && u16_at(e + 2)? == 3).then(|| u16_at(e + 8)).flatten()
    })
}

/// The RAW file's own orientation, when it records one where we can find it.
pub fn orientation(b: &[u8]) -> Option<u16> {
    let o = tiff_orientation(b).or_else(|| {
        // CR3: an ISO-BMFF file whose CMT1 box is a TIFF IFD with the camera's settings.
        let head = &b[..b.len().min(1 << 20)];
        let i = head.windows(4).position(|w| w == b"CMT1")?;
        tiff_orientation(head.get(i + 4..)?)
    })?;
    (1..=8).contains(&o).then_some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut v = vec![0xFF, 0xD8];
        v.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8]);
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&[1, 1, 0x11, 0]);
        v.extend_from_slice(&[0xFF, 0xDA, 0, 2]);
        v.extend_from_slice(&[1, 2, 0xFF, 0, 3, 0xFF, 0xD3, 4]); // data with a stuffed byte and a restart
        v.extend_from_slice(&[0xFF, 0xD9]);
        v
    }

    #[test]
    fn thousands_of_tiny_previews_are_not_all_listed() {
        let many = [0xFF, 0xD8, 0xFF, 0xC0, 0, 2, 0xFF, 0xD9].repeat(1000);
        assert!(jpegs(&many).len() <= 100);
        let many = [0xFF, 0xD8, 0xFF, 0xC0, 0, 8, 8, 0, 1, 0, 1, 1, 0xFF, 0xD9].repeat(1000);
        assert_eq!(jpegs(&many).len(), 100);
    }

    #[test]
    fn picks_the_largest_preview() {
        let mut file = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let small = jpeg(160, 120);
        let big = jpeg(6000, 4000);
        file.extend_from_slice(&small);
        file.extend_from_slice(&[0xFF, 0xD8, 0x00]); // not a JPEG
        let at = file.len();
        file.extend_from_slice(&big);
        file.extend_from_slice(&[0; 16]);
        let (w, h, r) = largest_jpeg(&file).unwrap();
        assert_eq!((w, h), (6000, 4000));
        assert_eq!(r, at..at + big.len());
        assert_eq!(orientation(&file), Some(6));
        assert_eq!(small_jpeg(&file), Some(r));
        let middle = jpeg(1500, 1000);
        let at = file.len();
        file.extend_from_slice(&middle);
        assert_eq!(small_jpeg(&file), Some(at..at + middle.len()));
        assert_eq!(largest_jpeg(&file).unwrap().0, 6000);
    }

    /// 8,000 starts that all lead to the same 60 MB of nothing: hours of looking, without the limit.
    #[test]
    fn gives_up_on_a_crafted_file() {
        let n = 8000;
        let mut file = Vec::new();
        for i in 0..n {
            file.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
            file.extend_from_slice(&(((n - i) * 6 - 4) as u16).to_be_bytes());
        }
        file.extend_from_slice(&[0xFF, 0xDA, 0, 2]);
        file.resize(60_000_000, 0);
        let mut end = 0;
        assert!(jpeg_at(&file, 0, &mut end).is_none() && end == file.len());
        let t = std::time::Instant::now();
        assert!(largest_jpeg(&file).is_none());
        assert!(t.elapsed().as_secs() < 20);
    }

    #[test]
    fn rejects_damaged() {
        assert!(largest_jpeg(&[0xFF, 0xD8, 0xFF, 0xC0, 0, 1]).is_none());
        assert!(largest_jpeg(&[]).is_none());
        assert_eq!(orientation(b"II*\0\xff\xff\xff\xff"), None);
    }
}
