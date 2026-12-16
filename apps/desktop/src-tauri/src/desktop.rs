//! Small Windows desktop integrations: "run when I sign in" and the wallpaper thumbnail.
//!
//! - Run at sign-in uses the per-user `HKCU\...\CurrentVersion\Run` key, so it needs no
//!   administrator rights and the user can also turn it off in Task Manager > Startup apps.
//!   The app then starts minimised, in the taskbar: it never starts hidden.
//! - The wallpaper thumbnail is a small JPEG (256 x 144) of the desktop *background image*
//!   only, never a screenshot. It is sent only to paired PCs, and only while the owner
//!   leaves "Share my wallpaper" on.

#![cfg(windows)]

use std::io::Cursor;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, REG_SZ,
};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
use windows::core::{HSTRING, PCWSTR};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Uranium Remote";
pub const AUTOSTART_ARG: &str = "--autostart";
pub const THUMB_W: u32 = 256;
pub const THUMB_H: u32 = 144;
pub const MAX_THUMB_BYTES: usize = 48 * 1024;

fn run_command() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(format!("\"{}\" {AUTOSTART_ARG}", exe.display()))
}

fn read_run_value() -> Option<String> {
    let key = HSTRING::from(RUN_KEY);
    let name = HSTRING::from(RUN_VALUE);
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// True when Windows will start this copy of the app at sign-in.
pub fn autostart_enabled() -> bool {
    match (read_run_value(), run_command()) {
        (Some(v), Ok(cmd)) => v.eq_ignore_ascii_case(&cmd),
        _ => false,
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let key = HSTRING::from(RUN_KEY);
    let name = HSTRING::from(RUN_VALUE);
    unsafe {
        if enabled {
            let cmd = HSTRING::from(run_command()?);
            let bytes = std::slice::from_raw_parts(cmd.as_ptr().cast::<u8>(), (cmd.len() + 1) * 2);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(bytes.as_ptr().cast()),
                bytes.len() as u32,
            )
            .ok()
            .map_err(|e| format!("could not turn on start at sign-in: {e}"))
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()));
            if r.is_ok() || read_run_value().is_none() {
                Ok(())
            } else {
                Err(format!("could not turn off start at sign-in: {r:?}"))
            }
        }
    }
}

/// Where the desktop background may be, best first: the file the owner picked, then the
/// copy Windows keeps (slideshows and Spotlight use it, and it is a JPEG even when the
/// picked file is a format this app cannot read, such as WebP or HEIC).
fn wallpaper_paths() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut buf = [0u16; 1024];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len > 0 {
            out.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let t = std::path::PathBuf::from(appdata).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// A small JPEG of the desktop background, or `None` for a solid colour or any problem.
pub fn wallpaper_thumbnail() -> Option<Vec<u8>> {
    wallpaper_paths().into_iter().find_map(|path| {
        let meta = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
        if meta.len() > 64 * 1024 * 1024 {
            return None;
        }
        let t = make_thumbnail(&std::fs::read(&path).ok()?);
        if t.is_none() {
            tracing::info!(path = %path.display(), "could not read the wallpaper; trying the next copy");
        }
        t
    })
}

pub fn make_thumbnail(image_bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(image_bytes).ok()?;
    let small = img.resize_to_fill(THUMB_W, THUMB_H, image::imageops::FilterType::Triangle).to_rgb8();
    for quality in [75u8, 55, 35] {
        let mut out = Cursor::new(Vec::new());
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        if small.write_with_encoder(enc).is_err() {
            return None;
        }
        let out = out.into_inner();
        if out.len() <= MAX_THUMB_BYTES {
            return Some(out);
        }
    }
    None
}

/// Accepts only a small, well-formed JPEG from a peer.
pub fn is_valid_thumbnail(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_THUMB_BYTES
        && bytes.starts_with(&[0xFF, 0xD8])
        && image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
            .is_ok_and(|i| i.width() <= THUMB_W && i.height() <= THUMB_H)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_is_small_jpeg_of_fixed_size() {
        let img = image::RgbImage::from_fn(1920, 1080, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]));
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let t = make_thumbnail(png.get_ref()).unwrap();
        assert!(is_valid_thumbnail(&t));
        let d = image::load_from_memory(&t).unwrap();
        assert_eq!((d.width(), d.height()), (THUMB_W, THUMB_H));
    }

    #[test]
    fn rejects_non_jpeg_and_garbage() {
        assert!(!is_valid_thumbnail(b"not an image"));
        assert!(!is_valid_thumbnail(&[0xFF, 0xD8, 0, 1, 2]));
    }
}
