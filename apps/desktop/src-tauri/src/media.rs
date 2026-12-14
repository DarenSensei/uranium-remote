//! Host screen capture and H.264 encoding (Sprint 3, task S3-2). From spikes P2 and P3.
//!
//! - Captures the primary monitor with Windows Graphics Capture, which includes the
//!   mouse pointer and shows Windows' own capture border on the host. Falls back to DXGI
//!   Desktop Duplication (no pointer) if WGC cannot start.
//! - Converts BGRA to NV12 and encodes with the Windows built-in H.264 encoder
//!   (Baseline profile, low latency). No third-party codec is shipped.
//! - Caps the rate at 60 fps. Frames are only produced when the screen changes.
//! - With WGC, conversion runs on the capture thread (split across up to 4 cores) and
//!   encoding on its own thread, so the two overlap. If the encoder is still busy, a
//!   frame is skipped rather than queued, so delay does not build up.
//! - Frames are only kept in memory long enough to encode and send. Nothing is saved.

#![cfg(windows)]

use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError, sync_channel};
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
#[cfg(test)]
pub fn bgra_to_nv12(src: &[u8], w: usize, h: usize, dst: &mut [u8]) {
    bgra_to_nv12_strided(src, w, w, h, dst);
}

#[inline(always)]
fn luma(b: i32, g: i32, r: i32) -> u8 {
    (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8
}

/// Converts row pairs `rows` (in units of 2 source rows) of a BGRA image.
fn nv12_rows(src: &[u8], src_w: usize, w: usize, y_out: &mut [u8], uv_out: &mut [u8], first_pair: usize) {
    let pairs = uv_out.len() / w;
    for p in 0..pairs {
        let sy = (first_pair + p) * 2;
        let r0 = &src[sy * src_w * 4..sy * src_w * 4 + w * 4];
        let r1 = &src[(sy + 1) * src_w * 4..(sy + 1) * src_w * 4 + w * 4];
        let (y0, y1) = y_out[p * 2 * w..(p * 2 + 2) * w].split_at_mut(w);
        let uv = &mut uv_out[p * w..(p + 1) * w];
        for x in (0..w).step_by(2) {
            let i = x * 4;
            let (b00, g00, r00) = (r0[i] as i32, r0[i + 1] as i32, r0[i + 2] as i32);
            let (b01, g01, r01) = (r0[i + 4] as i32, r0[i + 5] as i32, r0[i + 6] as i32);
            let (b10, g10, r10) = (r1[i] as i32, r1[i + 1] as i32, r1[i + 2] as i32);
            let (b11, g11, r11) = (r1[i + 4] as i32, r1[i + 5] as i32, r1[i + 6] as i32);
            y0[x] = luma(b00, g00, r00);
            y0[x + 1] = luma(b01, g01, r01);
            y1[x] = luma(b10, g10, r10);
            y1[x + 1] = luma(b11, g11, r11);
            let b = (b00 + b01 + b10 + b11 + 2) >> 2;
            let g = (g00 + g01 + g10 + g11 + 2) >> 2;
            let r = (r00 + r01 + r10 + r11 + 2) >> 2;
            uv[x] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
            uv[x + 1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
        }
    }
}

/// BGRA rows `src_w` pixels wide to NV12 of the even-sized top-left `w` x `h` area.
/// Chroma is the average of each 2x2 block. Work is split across up to 4 threads.
pub fn bgra_to_nv12_strided(src: &[u8], src_w: usize, w: usize, h: usize, dst: &mut [u8]) {
    let (yp, uv) = dst.split_at_mut(w * h);
    let pairs = h / 2;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4);
    if threads == 1 || pairs < 64 {
        nv12_rows(src, src_w, w, yp, uv, 0);
        return;
    }
    let per = pairs.div_ceil(threads);
    std::thread::scope(|s| {
        for (i, (yc, uvc)) in yp.chunks_mut(per * 2 * w).zip(uv.chunks_mut(per * w)).enumerate() {
            s.spawn(move || nv12_rows(src, src_w, w, yc, uvc, i * per));
        }
    });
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

/// One converted frame on its way from the capture thread to the encoder thread.
struct RawFrame {
    captured_at: Instant,
    w: usize,
    h: usize,
    nv12: Vec<u8>,
}

/// Capture-side counters for the 10-second log line.
struct CaptureStats {
    since: Instant,
    arrived: u64,
    taken: u64,
    dropped: u64,
    map_ms: f64,
    convert_ms: f64,
}

impl CaptureStats {
    fn new() -> Self {
        Self { since: Instant::now(), arrived: 0, taken: 0, dropped: 0, map_ms: 0.0, convert_ms: 0.0 }
    }
}

/// Encodes frames from `rx` on its own thread, so capture and encoding overlap.
/// Ends when the capture side hangs up or the network side stops listening.
fn encode_loop(rx: Receiver<RawFrame>, tx: Sender<EncodedFrame>, keyframe: Arc<AtomicBool>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut encoder: Option<(Encoder, usize, usize)> = None;
    let mut window = (Instant::now(), 0u64, 0f64);
    while let Ok(f) = rx.recv() {
        if encoder.as_ref().is_none_or(|(_, ew, eh)| (*ew, *eh) != (f.w, f.h)) {
            match Encoder::new(f.w, f.h) {
                Ok(e) => encoder = Some((e, f.w, f.h)),
                Err(e) => {
                    tracing::warn!(error = %e, "H.264 encoder could not start");
                    return;
                }
            }
            tracing::info!(width = f.w, height = f.h, fps = FPS, "screen stream started (WGC)");
        }
        let (enc, _, _) = encoder.as_mut().expect("encoder ready");
        if keyframe.swap(false, Ordering::Relaxed) {
            enc.force_keyframe();
        }
        let t = Instant::now();
        let data = match enc.encode(&f.nv12) {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!(error = %e, "encode failed");
                return;
            }
        };
        window.1 += 1;
        window.2 += t.elapsed().as_secs_f64() * 1000.0;
        if window.0.elapsed() >= Duration::from_secs(10) {
            let secs = window.0.elapsed().as_secs_f64();
            tracing::info!(
                fps = format!("{:.1}", window.1 as f64 / secs),
                encode_ms = format!("{:.1}", window.2 / window.1.max(1) as f64),
                "video sent"
            );
            window = (Instant::now(), 0, 0.0);
        }
        if !data.is_empty() && tx.send(EncodedFrame { captured_at: f.captured_at, data }).is_err() {
            return;
        }
    }
}

struct WgcStream {
    flags: WgcFlags,
    scratch: Vec<u8>,
    to_encoder: Option<SyncSender<RawFrame>>,
    encoder_thread: Option<std::thread::JoinHandle<()>>,
    next_due: Instant,
    frames: u64,
    stats: CaptureStats,
}

impl GraphicsCaptureApiHandler for WgcStream {
    type Flags = WgcFlags;
    type Error = String;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        // Room for one frame in flight: if the encoder is still busy, the newest frame
        // replaces nothing and is simply skipped, so latency never builds up.
        let (to_encoder, rx) = sync_channel::<RawFrame>(1);
        let (tx, keyframe) = (ctx.flags.tx.clone(), ctx.flags.keyframe.clone());
        let encoder_thread = std::thread::Builder::new()
            .name("uranium-encode".into())
            .spawn(move || encode_loop(rx, tx, keyframe))
            .map_err(|e| format!("encoder thread: {e}"))?;
        Ok(Self {
            flags: ctx.flags,
            scratch: Vec::new(),
            to_encoder: Some(to_encoder),
            encoder_thread: Some(encoder_thread),
            next_due: Instant::now(),
            frames: 0,
            stats: CaptureStats::new(),
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        if self.flags.stop.load(Ordering::Relaxed) {
            control.stop();
            return Ok(());
        }
        self.stats.arrived += 1;
        // Pace against a fixed 60 fps schedule (not against when the last encode finished),
        // with 3 ms of slack for timing jitter on a 60 Hz display.
        let now = Instant::now();
        let period = Duration::from_micros(1_000_000 / FPS as u64);
        if now + Duration::from_millis(3) < self.next_due {
            return Ok(());
        }
        self.next_due = if now > self.next_due + period { now + period } else { self.next_due + period };

        let t = now;
        let buf = frame.buffer().map_err(|e| format!("frame: {e}"))?;
        let (src_w, src_h) = (buf.width() as usize, buf.height() as usize);
        let (w, h) = (src_w & !1, src_h & !1);
        let bytes = buf.as_nopadding_buffer(&mut self.scratch);
        let mapped = Instant::now();
        let mut nv12 = vec![0u8; w * h * 3 / 2];
        bgra_to_nv12_strided(bytes, src_w, w, h, &mut nv12);
        let done = Instant::now();
        self.stats.taken += 1;
        self.stats.map_ms += (mapped - t).as_secs_f64() * 1000.0;
        self.stats.convert_ms += (done - mapped).as_secs_f64() * 1000.0;

        let Some(to_encoder) = &self.to_encoder else { return Ok(()) };
        match to_encoder.try_send(RawFrame { captured_at: t, w, h, nv12 }) {
            Ok(()) => self.frames += 1,
            Err(TrySendError::Full(_)) => self.stats.dropped += 1,
            Err(TrySendError::Disconnected(_)) => {
                control.stop();
                return Ok(());
            }
        }

        if self.stats.since.elapsed() >= Duration::from_secs(10) {
            let s = &self.stats;
            let secs = s.since.elapsed().as_secs_f64();
            let n = s.taken.max(1) as f64;
            tracing::info!(
                screen_updates = format!("{:.1}", s.arrived as f64 / secs),
                captured = format!("{:.1}", s.taken as f64 / secs),
                busy_skipped = s.dropped,
                copy_ms = format!("{:.1}", s.map_ms / n),
                convert_ms = format!("{:.1}", s.convert_ms / n),
                "capture"
            );
            self.stats = CaptureStats::new();
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.to_encoder = None;
        if let Some(h) = self.encoder_thread.take() {
            let _ = h.join();
        }
        tracing::info!(frames = self.frames, "screen stream stopped (WGC)");
        Ok(())
    }
}

impl Drop for WgcStream {
    fn drop(&mut self) {
        self.to_encoder = None;
        if let Some(h) = self.encoder_thread.take() {
            let _ = h.join();
        }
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
                if encoder.is_none() {
                    encoder = Some(Encoder::new(w, h).map_err(|e| format!("H.264 encoder: {e}"))?);
                    nv12 = vec![0u8; w * h * 3 / 2];
                    tracing::info!(width = w, height = h, "screen stream started");
                }
                bgra_to_nv12_strided(bytes, src_w, w, h, &mut nv12);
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
    fn strided_convert_ignores_odd_column_and_averages_chroma() {
        // 3x2 source: the third column is red and must be ignored for a 2x2 output.
        let mut src = vec![0u8; 3 * 2 * 4];
        for y in 0..2 {
            src[(y * 3 + 2) * 4 + 2] = 255;
        }
        let mut dst = vec![0u8; 2 * 2 * 3 / 2];
        bgra_to_nv12_strided(&src, 3, 2, 2, &mut dst);
        assert_eq!(&dst[..4], &[16, 16, 16, 16]);
        assert_eq!(&dst[4..], &[128, 128]);
    }

    #[test]
    fn threaded_convert_matches_single_thread() {
        let (w, h) = (640, 360);
        let src: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 251) as u8).collect();
        let mut a = vec![0u8; w * h * 3 / 2];
        let mut b = vec![0u8; w * h * 3 / 2];
        bgra_to_nv12_strided(&src, w, w, h, &mut a);
        let (yp, uv) = b.split_at_mut(w * h);
        nv12_rows(&src, w, w, yp, uv, 0);
        assert_eq!(a, b);
    }
}
