//! Decoding with the Windows Imaging Component, for formats Gazou has no decoder of its own for:
//! HEIC/HEIF (Microsoft's HEIF and HEVC extensions) and, as a fallback, camera RAW (Microsoft's
//! Raw Image Extension). These codecs come from the Microsoft Store and may not be installed.

use image::{DynamicImage, RgbaImage};
use std::path::Path;

#[cfg(windows)]
pub fn decode(path: &Path) -> Result<DynamicImage, String> {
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
        if w == 0 || h == 0 || (w as u64) * (h as u64) > 400_000_000 {
            return Err("This image is too large for Gazou to open.".into());
        }
        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut buf).map_err(|e| e.message().to_string())?;
        let img = RgbaImage::from_raw(w, h, buf).ok_or("Couldn't read the image.")?;
        let mut img = DynamicImage::ImageRgba8(img);
        if let Some(o) = orientation.and_then(image::metadata::Orientation::from_exif) {
            img.apply_orientation(o);
        }
        Ok(img)
    }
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
pub fn decode(_path: &Path) -> Result<DynamicImage, String> {
    Err("missing".into())
}
