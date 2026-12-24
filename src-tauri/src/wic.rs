//! Decoding with the Windows Imaging Component, for formats Gazou has no decoder of its own for:
//! HEIC/HEIF (Microsoft's HEIF and HEVC extensions) and, as a fallback, camera RAW (Microsoft's
//! Raw Image Extension). These codecs come from the Microsoft Store and may not be installed.

use crate::pixels::Picture;
use image::{DynamicImage, RgbaImage};
use std::path::Path;

#[cfg(windows)]
/// The picture, and its colour profile: iPhone photos use more colours than sRGB has.
pub fn decode(path: &Path) -> Result<Picture, String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

    const COMPONENT_NOT_FOUND: i32 = 0x8898_2F50_u32 as i32; // WINCODEC_ERR_COMPONENTNOTFOUND
    const UNKNOWN_IMAGE_FORMAT: i32 = 0x8898_2F07_u32 as i32; // WINCODEC_ERR_UNKNOWNIMAGEFORMAT
    let missing = |e: &windows::core::Error| matches!(e.code().0, COMPONENT_NOT_FOUND | UNKNOWN_IMAGE_FORMAT);

    unsafe {
        // Fine if this thread already has COM (S_FALSE or a different mode): WIC works in either.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let name = HSTRING::from(path.as_os_str());
        let decoder = factory
            .CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| if missing(&e) { "missing".to_string() } else { e.message().to_string() })?;
        let frame = decoder.GetFrame(0).map_err(|e| e.message().to_string())?;
        let orientation = frame_orientation(&frame);
        let converter = factory.CreateFormatConverter().map_err(|e| e.to_string())?;
        converter
            .Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| e.message().to_string())?;
        let (mut w, mut h) = (0u32, 0u32);
        converter.GetSize(&mut w, &mut h).map_err(|e| e.to_string())?;
        if w == 0 || h == 0 || (w as u64) * (h as u64) * 4 > crate::pixels::GLANCED {
            return Err(crate::words::tr("This image is too large for Gazou to open.").into());
        }
        let room = crate::pixels::Room::take((w as u64) * (h as u64) * 4);
        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut buf).map_err(|e| e.message().to_string())?;
        let img = RgbaImage::from_raw(w, h, buf).ok_or_else(|| crate::words::tr("Couldn't read the image."))?;
        let mut img = DynamicImage::ImageRgba8(img);
        if let Some(o) = orientation.and_then(image::metadata::Orientation::from_exif) {
            img.apply_orientation(o);
        }
        Ok(Picture { img, icc: colour_profile(&factory, &frame), exif: None, room })
    }
}

#[cfg(windows)]
unsafe fn colour_profile(factory: &windows::Win32::Graphics::Imaging::IWICImagingFactory, frame: &windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Imaging::WICColorContextProfile;
    use windows::core::Interface;
    // Windows only says how many (or how long) when asked with a null pointer, which the safe calls can't pass.
    let mut n = 0;
    (frame.vtable().GetColorContexts)(frame.as_raw(), 0, std::ptr::null_mut(), &mut n).ok().ok()?;
    let mut all = (0..n.min(8)).map(|_| factory.CreateColorContext().ok()).collect::<Vec<_>>();
    if all.is_empty() || all.iter().any(Option::is_none) {
        return None;
    }
    frame.GetColorContexts(&mut all, &mut n).ok()?;
    all.into_iter().flatten().find_map(|c| {
        if c.GetType().ok()? != WICColorContextProfile {
            return None;
        }
        let mut len = 0;
        (c.vtable().GetProfileBytes)(c.as_raw(), 0, std::ptr::null_mut(), &mut len).ok().ok()?;
        if len > 8 << 20 {
            return None;
        }
        let mut icc = vec![0; len as usize];
        c.GetProfileBytes(&mut icc, &mut len).ok()?;
        // Only profiles for RGB pixels, which is what the picture has been turned into.
        (icc.get(16..20) == Some(b"RGB ")).then_some(icc)
    })
}

/// The orientation Windows reports for the frame (HEIF's rotation and mirroring, or EXIF's).
#[cfg(windows)]
unsafe fn frame_orientation(frame: &windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode) -> Option<u8> {
    use windows::core::w;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToUInt16;
    let reader = frame.GetMetadataQueryReader().ok()?;
    let mut v = Default::default();
    reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut v).ok()?;
    let o = PropVariantToUInt16(&v).ok()?;
    (1..=8).contains(&o).then_some(o as u8)
}

#[cfg(not(windows))]
pub fn decode(_path: &Path) -> Result<Picture, String> {
    Err("missing".into())
}
