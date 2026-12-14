//! Host screen capture and H.264 encoding (Sprint 3, task S3-2). From spikes P2 and P3.
//!
//! - Captures the primary monitor with Windows Graphics Capture, which includes the
//!   mouse pointer and shows Windows' own capture border on the host. Falls back to DXGI
//!   Desktop Duplication (no pointer) if WGC cannot start.
//! - Converts BGRA to NV12 and encodes with the Windows built-in H.264 encoder
//!   (Baseline profile, low latency). No third-party codec is shipped.
//! - Caps the rate at 60 fps. Frames are only produced when the screen changes.
//! - Frames are only kept in memory long enough to encode and send. Nothing is saved.

#![cfg(windows)]

use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Variant::VARIANT;
use windows::core::Interface;
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::dxgi_duplication_api::{DxgiDuplicationApi, DxgiDuplicationFormat, Error as DxgiError};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};

pub const FPS: u32 = 60;
pub const BITRATE: u32 = 8_000_000;
const KEYFRAME_SECS: u32 = 2;
const REPEAT_AFTER: Duration = Duration::from_secs(1);

pub struct EncodedFrame {
    pub captured_at: Instant,
    pub data: Vec<u8>,
}

struct Encoder {
    mft: IMFTransform,
    index: i64,
}

// SAFETY: the encoder is created and used inside the multithreaded COM apartment and is
// only ever used by one thread at a time (it moves with the capture handler).
unsafe impl Send for Encoder {}

impl Encoder {
    unsafe fn media_type(subtype: &windows::core::GUID, w: usize, h: usize) -> windows::core::Result<IMFMediaType> {
        unsafe {
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            t.SetUINT64(&MF_MT_FRAME_SIZE, ((w as u64) << 32) | h as u64)?;
            t.SetUINT64(&MF_MT_FRAME_RATE, ((FPS as u64) << 32) | 1)?;
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            Ok(t)
        }
    }

    fn new(w: usize, h: usize) -> windows::core::Result<Self> {
        unsafe {
            let mft: IMFTransform = CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(a) = mft.GetAttributes() {
                let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let out = Self::media_type(&MFVideoFormat_H264, w, h)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, BITRATE)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, 66)?; // Baseline
            out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, FPS * KEYFRAME_SECS)?;
            mft.SetOutputType(0, &out, 0)?;
            mft.SetInputType(0, &Self::media_type(&MFVideoFormat_NV12, w, h)?, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(Self { mft, index: 0 })
        }
    }

    /// Asks the encoder to make the next frame a keyframe. Best effort.
    fn force_keyframe(&self) {
        unsafe {
            if let Ok(api) = self.mft.cast::<ICodecAPI>() {
                let _ = api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1u32));
            }
        }
    }

    fn encode(&mut self, nv12: &[u8]) -> windows::core::Result<Vec<u8>> {
        let mut out = Vec::new();
        unsafe {
            let buf = MFCreateMemoryBuffer(nv12.len() as u32)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), p, nv12.len());
            buf.Unlock()?;
            buf.SetCurrentLength(nv12.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(self.index * 10_000_000 / FPS as i64)?;
            sample.SetSampleDuration(10_000_000 / FPS as i64)?;
            self.index += 1;
            self.mft.ProcessInput(0, &sample, 0)?;
            loop {
                let info = self.mft.GetOutputStreamInfo(0)?;
                let os = MFCreateSample()?;
                os.AddBuffer(&MFCreateMemoryBuffer(info.cbSize.max(1 << 20))?)?;
                let mut db = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(Some(os)),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0u32;
                let r = self.mft.ProcessOutput(0, &mut db, &mut status);
                let s = ManuallyDrop::take(&mut db[0].pSample);
                let _ = ManuallyDrop::take(&mut db[0].pEvents);
                match r {
                    Ok(()) => {
                        if let Some(s) = s {
                            let b = s.ConvertToContiguousBuffer()?;
                            let mut bp = std::ptr::null_mut();
                            let mut len = 0u32;
                            b.Lock(&mut bp, None, Some(&mut len))?;
                            out.extend_from_slice(std::slice::from_raw_parts(bp, len as usize));
                            b.Unlock()?;
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(out)
    }
}

/// BGRA (no row padding) to NV12. `w` and `h` must be even.
pub fn bgra_to_nv12(src: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    let (yp, uv) = dst.split_at_mut(w * h);
    for y in 0..h {
        let row = &src[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let p = x * 4;
            let (b, g, r) = (row[p] as i32, row[p + 1] as i32, row[p + 2] as i32);
            yp[y * w + x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
            if y % 2 == 0 && x % 2 == 0 {
                let i = (y / 2) * w + x;
                uv[i] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
                uv[i + 1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
            }
        }
    }
}

/// Copies the even-sized top-left area of a `src_w`-wide BGRA image.
fn crop_even(src: &[u8], src_w: usize, w: usize, h: usize, dst: &mut Vec<u8>) {
    dst.clear();
    for y in 0..h {
        dst.extend_from_slice(&src[y * src_w * 4..y * src_w * 4 + w * 4]);
    }
}

/// Runs until `stop` is set or `tx` is closed. `keyframe` is set by the network side
/// when the viewer asks for one. Returns an error text if capture cannot start.
pub fn capture_and_encode(tx: Sender<EncodedFrame>, stop: Arc<AtomicBool>, keyframe: Arc<AtomicBool>) -> Result<(), String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("Media Foundation: {e}"))?;
    }
    let result = match run_wgc(tx.clone(), stop.clone(), keyframe.clone()) {
        Ok(()) => Ok(()),
        Err(e) if !stop.load(Ordering::Relaxed) => {
            tracing::warn!(error = %e, "Windows Graphics Capture unavailable; using DXGI (no pointer)");
            run_dxgi(tx, &stop, &keyframe)
        }
        Err(_) => Ok(()),
    };
    unsafe {
        let _ = MFShutdown();
    }
    result
}

/// Shared state handed to the WGC callback.
#[derive(Clone)]
struct WgcFlags {
    tx: Sender<EncodedFrame>,
    stop: Arc<AtomicBool>,
    keyframe: Arc<AtomicBool>,
}

struct WgcStream {
    flags: WgcFlags,
    scratch: Vec<u8>,
    cropped: Vec<u8>,
    nv12: Vec<u8>,
    encoder: Option<(Encoder, usize, usize)>,
    last_sent: Instant,
    frames: u64,
    total_ms: f64,
    window: (Instant, u64, f64),
}

impl GraphicsCaptureApiHandler for WgcStream {
    type Flags = WgcFlags;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            flags: ctx.flags,
            scratch: Vec::new(),
            cropped: Vec::new(),
            nv12: Vec::new(),
            encoder: None,
            last_sent: Instant::now() - Duration::from_secs(1),
            frames: 0,
            total_ms: 0.0,
            window: (Instant::now(), 0, 0.0),
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        if self.flags.stop.load(Ordering::Relaxed) {
            control.stop();
            return Ok(());
        }
        if self.last_sent.elapsed() < Duration::from_micros(1_000_000 / FPS as u64 - 1500) {
            return Ok(());
        }
        let t = Instant::now();
        let buf = frame.buffer().map_err(|e| format!("frame: {e}"))?;
        let (src_w, src_h) = (buf.width() as usize, buf.height() as usize);
        let (w, h) = (src_w & !1, src_h & !1);
        let bytes = buf.as_nopadding_buffer(&mut self.scratch);
        crop_even(bytes, src_w, w, h, &mut self.cropped);
        if self.encoder.as_ref().is_none_or(|(_, ew, eh)| (*ew, *eh) != (w, h)) {
            self.encoder = Some((Encoder::new(w, h).map_err(|e| format!("H.264 encoder: {e}"))?, w, h));
            self.nv12 = vec![0u8; w * h * 3 / 2];
            tracing::info!(width = w, height = h, fps = FPS, "screen stream started (WGC)");
        }
        bgra_to_nv12(&self.cropped, w, h, &mut self.nv12);
        let (enc, _, _) = self.encoder.as_mut().expect("encoder ready");
        if self.flags.keyframe.swap(false, Ordering::Relaxed) {
            enc.force_keyframe();
        }
        let data = enc.encode(&self.nv12).map_err(|e| format!("encode: {e}"))?;
        self.last_sent = Instant::now();
        self.frames += 1;
        self.total_ms += t.elapsed().as_secs_f64() * 1000.0;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        self.window.1 += 1;
        self.window.2 += ms;
        if self.window.0.elapsed() >= Duration::from_secs(10) {
            let secs = self.window.0.elapsed().as_secs_f64();
            tracing::info!(
                fps = format!("{:.1}", self.window.1 as f64 / secs),
                convert_encode_ms = format!("{:.1}", self.window.2 / self.window.1.max(1) as f64),
                "video sent"
            );
            self.window = (Instant::now(), 0, 0.0);
        }
        if !data.is_empty() && self.flags.tx.send(EncodedFrame { captured_at: t, data }).is_err() {
            control.stop();
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        tracing::info!(frames = self.frames, "screen stream stopped (WGC)");
        Ok(())
    }
}

fn run_wgc(tx: Sender<EncodedFrame>, stop: Arc<AtomicBool>, keyframe: Arc<AtomicBool>) -> Result<(), String> {
    let monitor = Monitor::primary().map_err(|e| format!("no primary monitor: {e}"))?;
    let settings = Settings::new(
        monitor,
        CursorCaptureSettings::WithCursor,
        DrawBorderSettings::Default, // Windows shows its capture border: a visible sign of sharing
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Custom(Duration::from_millis(1)),
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        WgcFlags { tx, stop, keyframe },
    );
    WgcStream::start(settings).map_err(|e| format!("{e}"))
}

fn run_dxgi(tx: Sender<EncodedFrame>, stop: &AtomicBool, keyframe: &AtomicBool) -> Result<(), String> {
    let monitor = Monitor::primary().map_err(|e| format!("no primary monitor: {e}"))?;
    let mut dup = DxgiDuplicationApi::new_options(monitor, &[DxgiDuplicationFormat::Bgra8])
        .map_err(|e| format!("screen capture unavailable: {e}"))?;
    let mut scratch = Vec::new();
    let mut cropped = Vec::new();
    let mut encoder: Option<Encoder> = None;
    let mut nv12 = Vec::new();
    let min_gap = Duration::from_millis(1000 / FPS as u64 - 2);
    let mut last_sent = Instant::now() - Duration::from_secs(1);
    let mut stats = (0u64, 0f64);

    while !stop.load(Ordering::Relaxed) {
        let fresh = match dup.acquire_next_frame(100) {
            Ok(mut frame) => {
                if last_sent.elapsed() < min_gap {
                    continue;
                }
                let buf = frame.buffer().map_err(|e| format!("frame: {e}"))?;
                let (src_w, src_h) = (buf.width() as usize, buf.height() as usize);
                let (w, h) = (src_w & !1, src_h & !1);
                let bytes = buf.as_nopadding_buffer(&mut scratch);
                let t = Instant::now();
                crop_even(bytes, src_w, w, h, &mut cropped);
                if encoder.is_none() {
                    encoder = Some(Encoder::new(w, h).map_err(|e| format!("H.264 encoder: {e}"))?);
                    nv12 = vec![0u8; w * h * 3 / 2];
                    tracing::info!(width = w, height = h, "screen stream started");
                }
                bgra_to_nv12(&cropped, w, h, &mut nv12);
                Some(t)
            }
            Err(DxgiError::Timeout) => {
                // Screen unchanged: resend the last frame now and then.
                if encoder.is_some() && last_sent.elapsed() >= REPEAT_AFTER { Some(Instant::now()) } else { None }
            }
            Err(DxgiError::AccessLost) => {
                // Happens on desktop switches (UAC prompt, lock screen, resolution change).
                std::thread::sleep(Duration::from_millis(200));
                dup = dup.recreate().map_err(|e| format!("screen capture lost: {e}"))?;
                encoder = None; // size may have changed
                None
            }
            Err(e) => return Err(format!("capture error: {e}")),
        };
        let Some(t) = fresh else { continue };
        let enc = encoder.as_mut().expect("encoder ready");
        if keyframe.swap(false, Ordering::Relaxed) {
            enc.force_keyframe();
        }
        let data = enc.encode(&nv12).map_err(|e| format!("encode: {e}"))?;
        last_sent = Instant::now();
        stats.0 += 1;
        stats.1 += t.elapsed().as_secs_f64() * 1000.0;
        if stats.0 % 900 == 0 {
            tracing::debug!(avg_ms = stats.1 / stats.0 as f64, frames = stats.0, "encode timing");
        }
        if !data.is_empty() && tx.send(EncodedFrame { captured_at: t, data }).is_err() {
            break;
        }
    }
    tracing::info!(frames = stats.0, "screen stream stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_of_white_and_black() {
        let (w, h) = (4, 2);
        let mut src = vec![255u8; w * h * 4];
        let mut dst = vec![0u8; w * h * 3 / 2];
        bgra_to_nv12(&src, w, h, &mut dst);
        assert!(dst[..w * h].iter().all(|&y| y == 235));
        assert!(dst[w * h..].iter().all(|&c| c == 128));
        src.fill(0);
        bgra_to_nv12(&src, w, h, &mut dst);
        assert!(dst[..w * h].iter().all(|&y| y == 16));
    }

    #[test]
    fn crop_keeps_rows_aligned() {
        let src: Vec<u8> = (0..(3 * 2 * 4) as u8).collect(); // 3x2 image
        let mut out = Vec::new();
        crop_even(&src, 3, 2, 2, &mut out);
        assert_eq!(out.len(), 2 * 2 * 4);
        assert_eq!(&out[8..12], &src[12..16]);
    }
}
