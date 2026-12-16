import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { videoPoint } from "../lib/keys";
import { fromBeforeInput, keyPress, SPECIAL_KEYS, typed, type Modifier } from "../lib/keybar";
import type { InputEvent } from "../lib/tauri";
import { Gestures, type Pt, type TouchMode } from "../lib/touch";

const MAX_ZOOM = 5;

const toPts = (list: React.TouchList): Pt[] =>
  Array.from(list, (t) => ({ id: t.identifier, x: t.clientX, y: t.clientY }));

/**
 * The remote screen on a phone (ADR-009): touch gestures become mouse input, pinch zooms
 * the picture, and a key bar adds the keys a phone keyboard lacks.
 */
export function PhoneStage({
  videoRef,
  peerName,
  control,
  send,
}: {
  videoRef: RefObject<HTMLVideoElement | null>;
  peerName: string;
  control: boolean;
  send: (ev: InputEvent) => void;
}) {
  const stageRef = useRef<HTMLDivElement>(null);
  const kbRef = useRef<HTMLInputElement>(null);
  const view = useRef({ s: 1, tx: 0, ty: 0 });
  const [mode, setMode] = useState<TouchMode>("touchpad");
  const [mods, setMods] = useState<Set<Modifier>>(new Set());
  const [zoomed, setZoomed] = useState(false);
  const modsRef = useRef(mods);
  modsRef.current = mods;

  const applyView = () => {
    const v = videoRef.current;
    const st = stageRef.current;
    if (!v || !st) return;
    const z = view.current;
    // Keep the picture covering the stage: no panning past its edges.
    z.tx = Math.min(0, Math.max(st.clientWidth * (1 - z.s), z.tx));
    z.ty = Math.min(0, Math.max(st.clientHeight * (1 - z.s), z.ty));
    v.style.transform = `translate(${z.tx}px, ${z.ty}px) scale(${z.s})`;
    setZoomed(z.s > 1.01);
  };

  const sendAll = (evs: InputEvent[]) => {
    if (!control) return;
    evs.forEach(send);
    if (evs.length && modsRef.current.size) setMods(new Set()); // sticky keys apply once
  };

  const gestures = useMemo(
    () =>
      new Gestures({
        input: (ev) => {
          if (control) send(ev);
        },
        toRemote: (x, y) => {
          const v = videoRef.current;
          return v ? videoPoint(x, y, v.getBoundingClientRect(), v.videoWidth, v.videoHeight) : null;
        },
        shownSize: () => {
          const v = videoRef.current;
          if (!v || !v.videoWidth) return { w: 0, h: 0 };
          const r = v.getBoundingClientRect();
          const k = Math.min(r.width / v.videoWidth, r.height / v.videoHeight);
          return { w: v.videoWidth * k, h: v.videoHeight * k };
        },
        zoomBy: (f, cx, cy) => {
          const st = stageRef.current;
          if (!st) return;
          const box = st.getBoundingClientRect();
          const z = view.current;
          const s = Math.min(MAX_ZOOM, Math.max(1, z.s * f));
          const px = cx - box.left;
          const py = cy - box.top;
          z.tx = px - ((px - z.tx) / z.s) * s;
          z.ty = py - ((py - z.ty) / z.s) * s;
          z.s = s;
          applyView();
        },
        panBy: (dx, dy) => {
          view.current.tx += dx;
          view.current.ty += dy;
          applyView();
        },
        schedule: (fn, ms) => {
          const t = window.setTimeout(fn, ms);
          return () => window.clearTimeout(t);
        },
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [control],
  );
  gestures.mode = mode;

  // Release a held button if the view goes away mid-drag.
  useEffect(() => () => gestures.release(), [gestures]);

  // Phone keyboard: a hidden field catches typing; each character goes straight to the PC.
  useEffect(() => {
    const el = kbRef.current;
    if (!el) return;
    const onBefore = (e: Event) => {
      const ie = e as globalThis.InputEvent;
      if (ie.isComposing || ie.inputType === "insertCompositionText") return; // sent on compositionend
      e.preventDefault();
      sendAll(fromBeforeInput(ie.inputType, ie.data, modsRef.current));
    };
    const onCompositionEnd = (e: CompositionEvent) => {
      sendAll(typed(e.data, modsRef.current));
      el.value = "";
    };
    const onInput = () => {
      if (!(el as HTMLInputElement & { isComposing?: boolean }).isComposing) el.value = "";
    };
    el.addEventListener("beforeinput", onBefore);
    el.addEventListener("compositionend", onCompositionEnd);
    el.addEventListener("input", onInput);
    return () => {
      el.removeEventListener("beforeinput", onBefore);
      el.removeEventListener("compositionend", onCompositionEnd);
      el.removeEventListener("input", onInput);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [control]);

  const toggleMod = (m: Modifier) =>
    setMods((cur) => {
      const next = new Set(cur);
      if (next.has(m)) next.delete(m);
      else next.add(m);
      return next;
    });

  const barBtn = "shrink-0 rounded-md border border-white/15 px-3 py-2 text-xs font-medium text-white/90 active:bg-white/20";

  return (
    <>
      <div
        ref={stageRef}
        className="relative min-h-0 flex-1 touch-none overflow-hidden"
        onTouchStart={(e) => gestures.down(toPts(e.touches), e.timeStamp)}
        onTouchMove={(e) => gestures.move(toPts(e.touches))}
        onTouchEnd={(e) => gestures.up(toPts(e.touches), e.timeStamp)}
        onTouchCancel={(e) => gestures.up(toPts(e.touches), e.timeStamp)}
      >
        <video
          ref={videoRef}
          autoPlay
          muted
          playsInline
          aria-label={`Screen of ${peerName}`}
          className="h-full w-full origin-top-left object-contain"
          onContextMenu={(e) => e.preventDefault()}
        />
        <input
          ref={kbRef}
          aria-label="Type on the other PC"
          autoCapitalize="off"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          className="pointer-events-none absolute bottom-0 left-0 h-px w-px opacity-0"
        />
      </div>
      {control && (
        <div className="ur-safe-bottom shrink-0 border-t border-white/10 bg-sidebar">
          <div className="flex items-center gap-2 overflow-x-auto px-2 pt-2">
            <div role="radiogroup" aria-label="Touch mode" className="flex shrink-0 rounded-md border border-white/15 p-0.5">
              {(["touchpad", "direct"] as const).map((m) => (
                <button
                  key={m}
                  type="button"
                  role="radio"
                  aria-checked={mode === m}
                  onClick={() => setMode(m)}
                  className={`rounded px-3 py-1.5 text-xs font-medium ${mode === m ? "bg-sidebar-active text-sidebar-accent" : "text-white/70"}`}
                >
                  {m === "touchpad" ? "Touchpad" : "Direct touch"}
                </button>
              ))}
            </div>
            <button type="button" className={barBtn} onClick={() => kbRef.current?.focus()}>
              Keyboard
            </button>
            {zoomed && (
              <button
                type="button"
                className={barBtn}
                onClick={() => {
                  view.current = { s: 1, tx: 0, ty: 0 };
                  applyView();
                }}
              >
                Fit screen
              </button>
            )}
          </div>
          <div className="flex items-center gap-2 overflow-x-auto px-2 py-2" aria-label="Special keys">
            {(["ctrl", "alt", "shift"] as const).map((m) => (
              <button
                key={m}
                type="button"
                aria-pressed={mods.has(m)}
                onClick={() => toggleMod(m)}
                className={`${barBtn} ${mods.has(m) ? "border-sidebar-accent bg-sidebar-active text-sidebar-accent" : ""}`}
              >
                {m === "ctrl" ? "Ctrl" : m === "alt" ? "Alt" : "Shift"}
              </button>
            ))}
            {SPECIAL_KEYS.map((k) => (
              <button key={k.label} type="button" className={barBtn} onClick={() => sendAll(keyPress(k.vk, mods))}>
                {k.label}
              </button>
            ))}
          </div>
        </div>
      )}
    </>
  );
}
