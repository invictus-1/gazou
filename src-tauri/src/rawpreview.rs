//! Camera RAW files: Gazou shows the full-size JPEG preview that cameras embed in them.
//!
//! Every common RAW format (CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF) carries one or more JPEG
//! previews; modern cameras store one at full resolution. Finding the largest is far faster than
//! developing the raw sensor data, and shows the picture as the camera rendered it.

use std::ops::Range;

/// Width, height and byte range of the JPEG starting at `start` (at an SOI marker), if it parses.
fn jpeg_at(b: &[u8], start: usize) -> Option<(u32, u32, Range<usize>)> {
    let be16 = |at: usize| -> Option<usize> { Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize) };
    let mut pos = start + 2;
    let mut size = None;
    loop {
        // Markers may be padded with extra 0xFF bytes.
        while b.get(pos) == Some(&0xFF) && b.get(pos + 1) == Some(&0xFF) {
            pos += 1;
        }
        if *b.get(pos)? != 0xFF {
            return None;
        }
        let m = *b.get(pos + 1)?;
        match m {
            0xD9 => return size.map(|(w, h)| (w, h, start..pos + 2)),
            0xD0..=0xD7 | 0x01 => {
                pos += 2;
                continue;
            }
            _ => {}
        }
        let len = be16(pos + 2)?;
        if len < 2 {
            return None;
        }
        // SOF0..SOF15, except DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
            let h = be16(pos + 5)? as u32;
            let w = be16(pos + 7)? as u32;
            if w == 0 || h == 0 {
                return None;
            }
            size = Some((w, h));
        }
        pos += 2 + len;
        if m == 0xDA {
            // Entropy-coded data runs to the next marker that isn't a stuffed byte or a restart.
            loop {
                let at = pos + b.get(pos..)?.iter().position(|&x| x == 0xFF)?;
                let next = *b.get(at + 1)?;
                if next == 0 || (0xD0..=0xD7).contains(&next) {
                    pos = at + 2;
                } else if next == 0xFF {
                    pos = at + 1;
                } else {
                    pos = at;
                    break;
                }
            }
        }
    }
}

/// The byte range of the largest embedded JPEG, and its size.
pub fn largest_jpeg(b: &[u8]) -> Option<(u32, u32, Range<usize>)> {
    let mut best: Option<(u32, u32, Range<usize>)> = None;
    let mut at = 0;
    while at + 3 <= b.len() {
        let Some(i) = b[at..].iter().position(|&x| x == 0xFF) else { break };
        let i = at + i;
        if b.get(i + 1) == Some(&0xD8) && b.get(i + 2) == Some(&0xFF) {
            if let Some((w, h, r)) = jpeg_at(b, i) {
                if best.as_ref().map_or(true, |(bw, bh, _)| (w as u64) * (h as u64) > (*bw as u64) * (*bh as u64)) {
                    best = Some((w, h, r.clone()));
                }
                // A preview's own EXIF thumbnail sits inside it and is smaller: skip past it.
                at = r.end;
                continue;
            }
        }
        at = i + 1;
    }
    best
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
    }

    #[test]
    fn rejects_damaged() {
        assert!(largest_jpeg(&[0xFF, 0xD8, 0xFF, 0xC0, 0, 1]).is_none());
        assert!(largest_jpeg(&[]).is_none());
        assert_eq!(orientation(b"II*\0\xff\xff\xff\xff"), None);
    }
}
