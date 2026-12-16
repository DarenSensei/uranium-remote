// Special keys for the phone viewer (ADR-009). Phone keyboards have no Ctrl, Alt, Esc,
// arrows or function keys, so the viewer shows them as buttons. Ctrl, Alt and Shift are
// "sticky": tap one, then the next key or letter is sent with it held.

import type { InputEvent } from "./tauri";

export type Modifier = "ctrl" | "alt" | "shift";

export const MOD_VK: Record<Modifier, number> = { ctrl: 0xa2, alt: 0xa4, shift: 0xa0 };

export const SPECIAL_KEYS: { label: string; vk: number }[] = [
  { label: "Esc", vk: 0x1b },
  { label: "Tab", vk: 0x09 },
  { label: "←", vk: 0x25 },
  { label: "↑", vk: 0x26 },
  { label: "↓", vk: 0x28 },
  { label: "→", vk: 0x27 },
  { label: "Home", vk: 0x24 },
  { label: "End", vk: 0x23 },
  { label: "PgUp", vk: 0x21 },
  { label: "PgDn", vk: 0x22 },
  { label: "Del", vk: 0x2e },
  ...Array.from({ length: 12 }, (_, i) => ({ label: `F${i + 1}`, vk: 0x70 + i })),
];

/** A key pressed and released, wrapped in the held modifiers. */
export function keyPress(vk: number, mods: Iterable<Modifier>): InputEvent[] {
  const m = [...new Set(mods)];
  return [
    ...m.map((x): InputEvent => ({ k: "key", vk: MOD_VK[x], down: true })),
    { k: "key", vk, down: true },
    { k: "key", vk, down: false },
    ...m.reverse().map((x): InputEvent => ({ k: "key", vk: MOD_VK[x], down: false })),
  ];
}

/**
 * Text typed on the phone keyboard. Without modifiers it goes as text, so the PC's
 * keyboard layout does not matter. With Ctrl or Alt, a single letter or digit becomes a
 * shortcut such as Ctrl+C; anything else is sent as plain text.
 */
export function typed(text: string, mods: Iterable<Modifier>): InputEvent[] {
  const m = [...new Set(mods)];
  if (m.length === 0 || text.length !== 1) return text ? [{ k: "text", text }] : [];
  const c = text.toUpperCase();
  if (!/^[A-Z0-9]$/.test(c)) return [{ k: "text", text }];
  return keyPress(c.charCodeAt(0), m);
}

/**
 * Maps an Android soft-keyboard `beforeinput` event to remote input. Soft keyboards often
 * report every key as code 229, so `inputType` is used instead of key codes.
 */
export function fromBeforeInput(inputType: string, data: string | null, mods: Iterable<Modifier>): InputEvent[] {
  switch (inputType) {
    case "insertText":
    case "insertReplacementText":
    case "insertCompositionText":
      return typed(data ?? "", mods);
    case "insertLineBreak":
    case "insertParagraph":
      return keyPress(0x0d, mods);
    case "deleteContentBackward":
      return keyPress(0x08, mods);
    case "deleteContentForward":
      return keyPress(0x2e, mods);
    default:
      return [];
  }
}
