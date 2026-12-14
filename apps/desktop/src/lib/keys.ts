// Maps browser KeyboardEvent.code values to Windows virtual-key codes for remote control.
// Printable characters typed without Ctrl/Alt are sent as text instead (see toInput).

import type { InputEvent } from "./tauri";

const VK: Record<string, number> = {
  Backspace: 0x08, Tab: 0x09, Enter: 0x0d, NumpadEnter: 0x0d, Escape: 0x1b, Space: 0x20,
  PageUp: 0x21, PageDown: 0x22, End: 0x23, Home: 0x24,
  ArrowLeft: 0x25, ArrowUp: 0x26, ArrowRight: 0x27, ArrowDown: 0x28,
  PrintScreen: 0x2c, Insert: 0x2d, Delete: 0x2e, ContextMenu: 0x5d, CapsLock: 0x14,
  ShiftLeft: 0xa0, ShiftRight: 0xa1, ControlLeft: 0xa2, ControlRight: 0xa3, AltLeft: 0xa4, AltRight: 0xa5,
  NumpadMultiply: 0x6a, NumpadAdd: 0x6b, NumpadSubtract: 0x6d, NumpadDecimal: 0x6e, NumpadDivide: 0x6f, NumLock: 0x90,
  Semicolon: 0xba, Equal: 0xbb, Comma: 0xbc, Minus: 0xbd, Period: 0xbe, Slash: 0xbf, Backquote: 0xc0,
  BracketLeft: 0xdb, Backslash: 0xdc, BracketRight: 0xdd, Quote: 0xde,
};

export function codeToVk(code: string): number | null {
  if (code in VK) return VK[code];
  let m = /^Key([A-Z])$/.exec(code);
  if (m) return m[1].charCodeAt(0);
  m = /^Digit([0-9])$/.exec(code);
  if (m) return 0x30 + Number(m[1]);
  m = /^Numpad([0-9])$/.exec(code);
  if (m) return 0x60 + Number(m[1]);
  m = /^F([1-9]|1[0-2])$/.exec(code);
  if (m) return 0x6f + Number(m[1]);
  return null; // Meta (Windows key) and anything unknown are not forwarded
}

/**
 * Turns a key event into remote input. Plain printable characters become text, so the
 * host's keyboard layout does not matter; everything else is sent as virtual keys.
 */
export function toInput(e: { key: string; code: string; ctrlKey: boolean; altKey: boolean; metaKey: boolean }, down: boolean): InputEvent | null {
  const printable = e.key.length === 1 && !e.ctrlKey && !e.altKey && !e.metaKey;
  if (printable) return down ? { k: "text", text: e.key } : null;
  const vk = codeToVk(e.code);
  return vk === null ? null : { k: "key", vk, down };
}

/** Position inside a `object-fit: contain` video, as 0..1 over the video frame, or null if outside. */
export function videoPoint(
  clientX: number,
  clientY: number,
  box: { left: number; top: number; width: number; height: number },
  videoW: number,
  videoH: number,
): { x: number; y: number } | null {
  if (!videoW || !videoH || !box.width || !box.height) return null;
  const scale = Math.min(box.width / videoW, box.height / videoH);
  const w = videoW * scale;
  const h = videoH * scale;
  const left = box.left + (box.width - w) / 2;
  const top = box.top + (box.height - h) / 2;
  const x = (clientX - left) / w;
  const y = (clientY - top) / h;
  if (x < 0 || x > 1 || y < 0 || y > 1) return null;
  return { x, y };
}
