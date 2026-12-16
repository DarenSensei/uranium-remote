import { useEffect, useRef, useState } from "react";
import { Button } from "../components/Button";
import { PhoneStage } from "../components/PhoneViewer";
import { StatusPill } from "../components/StatusPill";
import { isPhone } from "../lib/platform";
import { toInput, videoPoint } from "../lib/keys";
import { endSession, errorText, iceServers, viewerInput, viewerOffer, type InputEvent, type SessionInfo } from "../lib/tauri";

interface Quality {
  fps: number;
  kbps: number;
  rttMs: number | null;
  width: number;
  height: number;
}

/** Waits for ICE gathering, but never longer than `ms`. */
function gatheringDone(pc: RTCPeerConnection, ms: number): Promise<void> {
  return new Promise((resolve) => {
    if (pc.iceGatheringState === "complete") return resolve();
    const timer = window.setTimeout(resolve, ms);
    pc.addEventListener("icegatheringstatechange", () => {
      if (pc.iceGatheringState === "complete") {
        window.clearTimeout(timer);
        resolve();
      }
    });
  });
}

/**
 * Controller view of a remote screen. Video arrives over WebRTC; input goes back over a
 * WebRTC data channel (falling back to the encrypted session channel). Nothing is recorded.
 */
export function ViewerPage({ session, visible }: { session: SessionInfo; visible: boolean }) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const [state, setState] = useState<"connecting" | "live" | "failed">("connecting");
  const [error, setError] = useState<string | null>(null);
  const [quality, setQuality] = useState<Quality | null>(null);
  const queue = useRef<InputEvent[]>([]);
  /** Direct input path (WebRTC data channel). Falls back to the session channel. */
  const channel = useRef<RTCDataChannel | null>(null);
  const held = useRef<Set<number>>(new Set());

  // WebRTC setup.
  useEffect(() => {
    const pc = new RTCPeerConnection({ iceServers: [] });
    pc.addTransceiver("video", { direction: "recvonly" });
    if (session.control) {
      // Mouse and keyboard go directly to the other PC, like the video, instead of
      // through the session channel (which may run through an online server).
      const dc = pc.createDataChannel("input", { ordered: true });
      dc.onopen = () => (channel.current = dc);
      dc.onclose = () => (channel.current = null);
    }
    pc.ontrack = (e) => {
      if (videoRef.current) videoRef.current.srcObject = e.streams[0] ?? new MediaStream([e.track]);
    };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === "connected") setState("live");
      if (pc.connectionState === "failed") {
        setState("failed");
        setError("The video connection failed. The other PC may be blocking it with its firewall.");
      }
    };
    let cancelled = false;
    (async () => {
      try {
        // TURN from the connection server (if set up) lets video cross the Internet when
        // a direct path is impossible. On a LAN it goes unused.
        const ice = await iceServers().catch(() => ({ servers: [] as RTCIceServer[], relayOnly: false }));
        if (cancelled) return;
        if (ice.servers.length) {
          pc.setConfiguration({ iceServers: ice.servers, iceTransportPolicy: ice.relayOnly ? "relay" : "all" });
        }
        await pc.setLocalDescription(await pc.createOffer());
        await gatheringDone(pc, ice.servers.length ? 5000 : 2000);
        const answer = await viewerOffer(session.id, pc.localDescription!.sdp);
        if (!cancelled) await pc.setRemoteDescription({ type: "answer", sdp: answer });
      } catch (e) {
        if (!cancelled) {
          setState("failed");
          setError(errorText(e));
        }
      }
    })();

    let last: { bytes: number; at: number } | null = null;
    const stats = window.setInterval(async () => {
      const report = await pc.getStats();
      let q: Quality = { fps: 0, kbps: 0, rttMs: null, width: 0, height: 0 };
      report.forEach((s) => {
        if (s.type === "inbound-rtp" && s.kind === "video") {
          const now = s.timestamp as number;
          const bytes = s.bytesReceived as number;
          const kbps = last ? ((bytes - last.bytes) * 8) / (now - last.at) : 0;
          last = { bytes, at: now };
          q = { ...q, fps: Math.round(s.framesPerSecond ?? 0), kbps: Math.round(kbps), width: s.frameWidth ?? 0, height: s.frameHeight ?? 0 };
        }
        if (s.type === "candidate-pair" && s.state === "succeeded" && s.currentRoundTripTime !== undefined) {
          q = { ...q, rttMs: Math.round(s.currentRoundTripTime * 1000) };
        }
      });
      setQuality(q);
    }, 2000);

    return () => {
      cancelled = true;
      window.clearInterval(stats);
      pc.close();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Input: batch every 16 ms.
  useEffect(() => {
    if (!session.control) return;
    const flush = window.setInterval(() => {
      if (queue.current.length === 0) return;
      const batch = queue.current.splice(0, 200);
      const dc = channel.current;
      if (dc && dc.readyState === "open") dc.send(JSON.stringify(batch));
      else void viewerInput(session.id, batch).catch(() => {});
    }, 16);
    const releaseAll = () => {
      for (const vk of held.current) queue.current.push({ k: "key", vk, down: false });
      held.current.clear();
    };
    window.addEventListener("blur", releaseAll);
    return () => {
      releaseAll();
      window.clearInterval(flush);
      window.removeEventListener("blur", releaseAll);
    };
  }, [session.control, session.id]);

  const point = (e: React.PointerEvent | React.WheelEvent) => {
    const v = videoRef.current;
    if (!v) return null;
    return videoPoint(e.clientX, e.clientY, v.getBoundingClientRect(), v.videoWidth, v.videoHeight);
  };

  const push = (ev: InputEvent) => {
    if (!session.control) return;
    const q = queue.current;
    // Keep only the newest pending move.
    if (ev.k === "move" && q.length > 0 && q[q.length - 1].k === "move") q[q.length - 1] = ev;
    else q.push(ev);
  };

  const onKey = (e: React.KeyboardEvent, down: boolean) => {
    if (!session.control) return;
    e.preventDefault();
    const ev = toInput(e, down);
    if (!ev) return;
    if (ev.k === "key") {
      if (down) held.current.add(ev.vk);
      else held.current.delete(ev.vk);
    }
    push(ev);
  };

  const disconnect = () => {
    void endSession(session.id);
  };

  return (
    <div className={`relative h-full flex-col bg-black ${visible ? "flex" : "hidden"}`}>
      <header
        className={`flex items-center justify-between border-b border-border bg-surface ${isPhone ? "gap-2 px-2 py-1.5" : "gap-4 px-4 py-2"}`}
      >
        <div className="flex min-w-0 items-center gap-3">
          <StatusPill
            status={state === "live" ? "ok" : state === "failed" ? "danger" : "warn"}
            label={state === "live" ? "Connected" : state === "failed" ? "Not connected" : "Connecting…"}
          />
          <span className="truncate text-sm text-text">
            {session.peerName} {!isPhone && <span className="text-muted">(ID {session.peerDeviceId})</span>}
          </span>
          {!isPhone && <span className="text-xs text-muted">{session.control ? "View and control" : "View only"}</span>}
        </div>
        <div className="flex items-center gap-4">
          {quality && state === "live" && !isPhone && (
            <span className="font-mono text-xs text-muted" aria-label="Connection quality">
              {quality.width}×{quality.height} · {quality.fps} fps · {quality.kbps} kbit/s
              {quality.rttMs !== null ? ` · ${quality.rttMs} ms` : ""}
            </span>
          )}
          <Button variant="danger" onClick={disconnect}>Disconnect</Button>
        </div>
      </header>
      {error && (
        <p role="alert" className="bg-surface px-4 py-2 text-sm text-danger">{error}</p>
      )}
      {isPhone ? (
        <PhoneStage videoRef={videoRef} peerName={session.peerName} control={session.control} send={push} />
      ) : (
      <div className="relative min-h-0 flex-1">
        <video
          ref={videoRef}
          autoPlay
          muted
          playsInline
          tabIndex={0}
          aria-label={`Screen of ${session.peerName}`}
          className="h-full w-full object-contain outline-none"
          onContextMenu={(e) => e.preventDefault()}
          onPointerMove={(e) => {
            const p = point(e);
            if (p) push({ k: "move", ...p });
          }}
          onPointerDown={(e) => {
            videoRef.current?.focus();
            const p = point(e);
            if (!p || e.button > 2) return;
            e.currentTarget.setPointerCapture(e.pointerId);
            push({ k: "move", ...p });
            push({ k: "button", button: e.button, down: true });
          }}
          onPointerUp={(e) => {
            if (e.button > 2) return;
            const p = point(e);
            if (p) push({ k: "move", ...p });
            push({ k: "button", button: e.button, down: false });
          }}
          onWheel={(e) => {
            const dy = Math.sign(e.deltaY) * 120;
            const dx = Math.sign(e.deltaX) * 120;
            if (dx || dy) push({ k: "wheel", dx, dy });
          }}
          onKeyDown={(e) => onKey(e, true)}
          onKeyUp={(e) => onKey(e, false)}
        />
        {state === "connecting" && (
          <p className="absolute inset-0 flex items-center justify-center text-sm text-white/80">Starting video…</p>
        )}
      </div>
      )}
      {isPhone && state === "connecting" && (
        <p className="pointer-events-none absolute inset-0 flex items-center justify-center text-sm text-white/80">Starting video…</p>
      )}
      {session.control && !isPhone && (
        <p className="bg-surface px-4 py-1 text-xs text-muted">
          Click the screen to send your keyboard and mouse. The Windows key, Ctrl+Alt+Del and administrator windows are not
          controlled from here.
        </p>
      )}
    </div>
  );
}
