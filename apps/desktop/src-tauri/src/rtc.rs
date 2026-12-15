//! Host side of the WebRTC video stream (Sprint 3, task S3-3). From spike P1.
//!
//! The viewer's offer arrives over the encrypted Noise channel (never over the network
//! in the clear). The host answers with a host candidate on its LAN address and, when a
//! public STUN server answers, a server-reflexive candidate (its router's public address). Media is encrypted by WebRTC (DTLS-SRTP) end to end.

#![cfg(windows)]

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use str0m::change::SdpOffer;
use str0m::format::Codec;
use str0m::media::{MediaTime, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};

use crate::media::{self, EncodedFrame};

/// Removes ICE candidates that use `.local` mDNS names. WebView2 hides local IPs that
/// way; the host cannot resolve them, and the connection still forms through the
/// viewer's own checks (peer-reflexive candidates).
pub fn strip_mdns_candidates(sdp: &str) -> String {
    sdp.split("\r\n")
        .filter(|l| !(l.starts_with("a=candidate:") && l.contains(".local ")))
        .collect::<Vec<_>>()
        .join("\r\n")
}

/// Answers the viewer's offer and starts streaming in the background. `on_end` is called
/// once with a reason when the stream stops for any cause.
pub fn start(
    offer_sdp: &str,
    bind_ip: IpAddr,
    stop: Arc<AtomicBool>,
    on_end: Box<dyn FnOnce(String) + Send>,
    on_input: Box<dyn FnMut(&[u8]) + Send>,
) -> Result<String, String> {
    let offer = SdpOffer::from_sdp_string(&strip_mdns_candidates(offer_sdp)).map_err(|e| format!("bad offer: {e}"))?;
    let mut rtc = RtcConfig::new().build(Instant::now());
    // A tunnel through the built-in online servers arrives on loopback: then listen on
    // every interface and announce this PC's LAN address as the base.
    let base_ip = if bind_ip.is_loopback() { primary_ip().unwrap_or(bind_ip) } else { bind_ip };
    let listen_ip = if bind_ip.is_loopback() { IpAddr::from([0, 0, 0, 0]) } else { bind_ip };
    let socket = UdpSocket::bind((listen_ip, 0)).map_err(|e| format!("could not open a media port: {e}"))?;
    let local = SocketAddr::new(base_ip, socket.local_addr().map_err(|e| e.to_string())?.port());
    let cand = Candidate::host(local, "udp").map_err(|e| format!("candidate: {e}"))?;
    rtc.add_local_candidate(cand);
    // The router's public address for this socket (free public STUN), so a viewer on
    // another network can reach it directly. Not needed for, and harmless on, a LAN.
    let public = crate::public::public_address(&socket).filter(|p| p.ip() != base_ip);
    if let Some(p) = public
        && let Ok(c) = Candidate::server_reflexive(p, local, "udp")
    {
        rtc.add_local_candidate(c);
    }
    let answer = rtc.sdp_api().accept_offer(offer).map_err(|e| format!("offer not accepted: {e}"))?;
    tracing::info!(%local, public = ?public, "media socket ready");
    thread::spawn(move || {
        let reason = run(rtc, socket, local, &stop, on_input);
        stop.store(true, Ordering::SeqCst);
        on_end(reason);
    });
    Ok(answer.to_sdp_string())
}

/// This PC's main LAN address: the one used to reach the Internet (no packet is sent).
fn primary_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect(("8.8.8.8", 53)).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified())
}

fn h264_pt(rtc: &mut Rtc, mid: Mid) -> Option<str0m::media::Pt> {
    let writer = rtc.writer(mid)?;
    writer
        .payload_params()
        .find(|p| {
            let s = p.spec();
            s.codec == Codec::H264
                && s.format.packetization_mode == Some(1)
                && matches!(s.format.profile_level_id, Some(0x42e01f) | Some(0x42001f))
        })
        .map(|p| p.pt())
}

fn run(mut rtc: Rtc, socket: UdpSocket, local: SocketAddr, stop: &Arc<AtomicBool>, mut on_input: Box<dyn FnMut(&[u8]) + Send>) -> String {
    let mut buf = vec![0u8; 2000];
    let mut mid: Option<Mid> = None;
    let mut frames: Option<mpsc::Receiver<EncodedFrame>> = None;
    let keyframe = Arc::new(AtomicBool::new(false));
    let mut origin: Option<Instant> = None;
    let started = Instant::now();
    let connect_deadline = started + Duration::from_secs(20);
    let mut connected = false;

    loop {
        if stop.load(Ordering::Relaxed) {
            return "ended".into();
        }
        if !connected && Instant::now() > connect_deadline {
            return "video connection could not be established".into();
        }
        if let (Some(rx), Some(m)) = (&frames, mid) {
            while let Ok(f) = rx.try_recv() {
                let Some(pt) = h264_pt(&mut rtc, m) else {
                    return "viewer does not support H.264 Baseline".into();
                };
                let start = *origin.get_or_insert(f.captured_at);
                let rtp_time = MediaTime::from_90khz((f.captured_at - start).as_micros() as u64 * 9 / 100);
                if let Some(writer) = rtc.writer(m)
                    && let Err(e) = writer.write(pt, f.captured_at, rtp_time, f.data)
                {
                    tracing::warn!(error = ?e, "video write failed");
                }
            }
        }

        let timeout = match rtc.poll_output() {
            Ok(Output::Timeout(v)) => v,
            Ok(Output::Transmit(v)) => {
                let _ = socket.send_to(&v.contents, v.destination);
                continue;
            }
            Ok(Output::Event(e)) => {
                match e {
                    Event::IceConnectionStateChange(s) => {
                        tracing::info!(state = ?s, "ice");
                        if s == IceConnectionState::Disconnected {
                            return "video connection lost".into();
                        }
                    }
                    Event::Connected => {
                        connected = true;
                        tracing::info!(ms = started.elapsed().as_millis() as u64, "video connected");
                        let (tx, rx) = mpsc::channel();
                        frames = Some(rx);
                        let stop2 = stop.clone();
                        let key2 = keyframe.clone();
                        thread::spawn(move || {
                            if let Err(e) = media::capture_and_encode(tx, stop2.clone(), key2) {
                                tracing::error!(error = %e, "screen stream failed");
                                stop2.store(true, Ordering::SeqCst);
                            }
                        });
                    }
                    Event::MediaAdded(m) => mid = Some(m.mid),
                    Event::KeyframeRequest(_) => keyframe.store(true, Ordering::Relaxed),
                    // Mouse and keyboard from the viewer, straight over the direct (DTLS)
                    // connection; the session applies the same permission gate as before.
                    Event::ChannelData(d) => on_input(&d.data),
                    _ => {}
                }
                continue;
            }
            Err(e) => return format!("video error: {e}"),
        };

        let wait = timeout.saturating_duration_since(Instant::now()).min(Duration::from_millis(5));
        if wait.is_zero() {
            let _ = rtc.handle_input(Input::Timeout(Instant::now()));
            continue;
        }
        let _ = socket.set_read_timeout(Some(wait));
        buf.resize(2000, 0);
        let input = match socket.recv_from(&mut buf) {
            Ok((n, source)) => {
                buf.truncate(n);
                let Ok(contents) = buf.as_slice().try_into() else { continue };
                Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: local, contents })
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Input::Timeout(Instant::now()),
            Err(e) if e.kind() == ErrorKind::ConnectionReset => continue, // ICMP from a closed port
            Err(e) => return format!("media socket error: {e}"),
        };
        let _ = rtc.handle_input(input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_only_mdns_candidates() {
        let sdp = "v=0\r\na=candidate:1 1 udp 2122260223 3f1b-uuid.local 54321 typ host\r\na=candidate:2 1 udp 2122260223 192.168.1.5 54321 typ host\r\na=mid:0";
        let out = strip_mdns_candidates(sdp);
        assert!(!out.contains(".local"));
        assert!(out.contains("192.168.1.5"));
        assert!(out.contains("a=mid:0"));
    }
}
