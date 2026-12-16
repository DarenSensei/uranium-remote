// Touch gestures for the Android viewer (ADR-009). Turns finger movement on the phone into
// the same mouse events a desktop controller sends. Pure logic, so it can be unit tested.
//
// Touchpad mode (default): the phone screen is a laptop touchpad. One finger moves the
//   pointer, tap = left click, double-tap and drag = drag, long press or two-finger tap =
//   right click, two-finger drag = scroll, pinch = zoom the picture.
// Direct mode: tap where you want to click. Drag = drag with the left button. Long press
//   = right click. Two fingers scroll and zoom as in touchpad mode.

import type { InputEvent } from "./tauri";

export type TouchMode = "touchpad" | "direct";

export interface Pt {
  id: number;
  x: number;
  y: number;
}

export interface GestureSink {
  input(ev: InputEvent): void;
  /** Screen position to remote position (0..1), or null when outside the picture. */
  toRemote(x: number, y: number): { x: number; y: number } | null;
  /** Size of the shown picture in screen pixels, for touchpad speed. */
  shownSize(): { w: number; h: number };
  zoomBy(factor: number, cx: number, cy: number): void;
  panBy(dx: number, dy: number): void;
  /** Runs `fn` after `ms`; returns a cancel function. */
  schedule(fn: () => void, ms: number): () => void;
}

export const TAP_MS = 250;
export const TAP_SLOP_PX = 10;
export const LONG_PRESS_MS = 550;
export const DOUBLE_TAP_MS = 300;
export const PINCH_START_PX = 30;
export const SCROLL_START_PX = 12;
export const SCROLL_STEP_PX = 40;
export const TOUCHPAD_SPEED = 1.6;

type Kind = "idle" | "one" | "drag" | "two" | "pinch" | "scroll" | "done";

type XY = { x: number; y: number };
const dist = (a: XY, b: XY) => Math.hypot(a.x - b.x, a.y - b.y);
const mid = (a: Pt, b: Pt) => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

export class Gestures {
  mode: TouchMode = "touchpad";
  /** Pointer position on the remote screen (0..1), used in touchpad mode. */
  cursor = { x: 0.5, y: 0.5 };

  private kind: Kind = "idle";
  private startAt = 0;
  private start: Pt[] = [];
  private last: Pt[] = [];
  private moved = false;
  private lastTapAt = -Infinity;
  private lastTapPos = { x: 0, y: 0 };
  private dragArmed = false;
  private buttonDown = false;
  private scrollAcc = 0;
  private cancelLong: (() => void) | null = null;

  constructor(private sink: GestureSink) {}

  private click(button: number, at: { x: number; y: number }) {
    this.sink.input({ k: "move", ...at });
    this.sink.input({ k: "button", button, down: true });
    this.sink.input({ k: "button", button, down: false });
  }

  private clearLong() {
    this.cancelLong?.();
    this.cancelLong = null;
  }

  /** Where a one-finger action lands: the touch point (direct) or the pointer (touchpad). */
  private target(p: Pt): { x: number; y: number } | null {
    return this.mode === "direct" ? this.sink.toRemote(p.x, p.y) : this.cursor;
  }

  /** Call with every finger on the screen when one goes down. */
  down(touches: Pt[], now: number) {
    if (touches.length === 1 && (this.kind === "idle" || this.kind === "done")) {
      const p = touches[0];
      this.kind = "one";
      this.startAt = now;
      this.start = [p];
      this.last = [p];
      this.moved = false;
      // Touchpad: a second touch soon after a tap, near it, starts a drag.
      this.dragArmed =
        this.mode === "touchpad" && now - this.lastTapAt < DOUBLE_TAP_MS && dist(p, this.lastTapPos) < 40;
      this.clearLong();
      this.cancelLong = this.sink.schedule(() => {
        if (this.kind === "one" && !this.moved && !this.dragArmed) {
          const at = this.target(p);
          if (at) this.click(2, at);
          this.kind = "done";
        }
      }, LONG_PRESS_MS);
      return;
    }
    if (touches.length === 2) {
      this.clearLong();
      if (this.buttonDown) this.release();
      this.kind = "two";
      this.startAt = now;
      this.start = touches.slice(0, 2);
      this.last = touches.slice(0, 2);
      this.scrollAcc = 0;
      return;
    }
    // Three or more fingers: ignore the rest of this gesture.
    this.clearLong();
    if (this.buttonDown) this.release();
    this.kind = "done";
  }

  move(touches: Pt[]) {
    if (this.kind === "one" || this.kind === "drag") {
      const p = touches[0];
      if (!p) return;
      const prev = this.last[0];
      this.last = [p];
      if (!this.moved && dist(p, this.start[0]) < TAP_SLOP_PX) return;
      this.moved = true;
      this.clearLong();
      if (this.mode === "touchpad") {
        const { w, h } = this.sink.shownSize();
        if (!w || !h) return;
        this.cursor = {
          x: clamp01(this.cursor.x + ((p.x - prev.x) / w) * TOUCHPAD_SPEED),
          y: clamp01(this.cursor.y + ((p.y - prev.y) / h) * TOUCHPAD_SPEED),
        };
        if (this.dragArmed && !this.buttonDown) {
          this.sink.input({ k: "button", button: 0, down: true });
          this.buttonDown = true;
          this.kind = "drag";
        }
        this.sink.input({ k: "move", ...this.cursor });
      } else {
        const at = this.sink.toRemote(p.x, p.y);
        if (!at) return;
        if (!this.buttonDown) {
          const from = this.sink.toRemote(this.start[0].x, this.start[0].y) ?? at;
          this.sink.input({ k: "move", ...from });
          this.sink.input({ k: "button", button: 0, down: true });
          this.buttonDown = true;
          this.kind = "drag";
        }
        this.sink.input({ k: "move", ...at });
      }
      return;
    }
    if (this.kind === "two" || this.kind === "pinch" || this.kind === "scroll") {
      if (touches.length < 2) return;
      const [a, b] = touches;
      const [la, lb] = this.last;
      const [sa, sb] = this.start;
      this.last = [a, b];
      if (this.kind === "two") {
        if (Math.abs(dist(a, b) - dist(sa, sb)) > PINCH_START_PX) this.kind = "pinch";
        else if (dist(mid(a, b), mid(sa, sb)) > SCROLL_START_PX) this.kind = "scroll";
        else return;
      }
      if (this.kind === "pinch") {
        const m = mid(a, b);
        const lm = mid(la, lb);
        const d0 = dist(la, lb);
        if (d0 > 0) this.sink.zoomBy(dist(a, b) / d0, m.x, m.y);
        this.sink.panBy(m.x - lm.x, m.y - lm.y);
      } else {
        // Fingers up = page moves up = scroll down (positive wheel), like a phone.
        this.scrollAcc += mid(la, lb).y - mid(a, b).y;
        while (Math.abs(this.scrollAcc) >= SCROLL_STEP_PX) {
          const dir = Math.sign(this.scrollAcc);
          this.sink.input({ k: "wheel", dx: 0, dy: dir * 120 });
          this.scrollAcc -= dir * SCROLL_STEP_PX;
        }
      }
    }
  }

  /** Call with the fingers still on the screen when one lifts. */
  up(remaining: Pt[], now: number) {
    const quick = now - this.startAt < TAP_MS;
    if (this.kind === "one" && !this.moved) {
      this.clearLong();
      if (quick || this.dragArmed) {
        const at = this.target(this.start[0]);
        if (at) {
          this.click(0, at);
          this.lastTapAt = now;
          this.lastTapPos = { x: this.start[0].x, y: this.start[0].y };
        }
      }
    } else if (this.kind === "two" && quick) {
      // Two-finger tap = right click.
      const m = mid(this.start[0], this.start[1]);
      const at = this.mode === "direct" ? this.sink.toRemote(m.x, m.y) : this.cursor;
      if (at) this.click(2, at);
    }
    if (this.buttonDown) this.release();
    this.clearLong();
    // A two-finger gesture ends when all fingers lift; leftover fingers do nothing.
    this.kind = remaining.length === 0 ? "idle" : "done";
  }

  /** Lets go of a held button, for example when the gesture is cut short. */
  release() {
    if (!this.buttonDown) return;
    this.sink.input({ k: "button", button: 0, down: false });
    this.buttonDown = false;
  }
}
