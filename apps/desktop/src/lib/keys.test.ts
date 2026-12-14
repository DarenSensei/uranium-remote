import { describe, expect, it } from "vitest";
import { codeToVk, toInput, videoPoint } from "./keys";

const ev = (key: string, code: string, mods: Partial<{ ctrlKey: boolean; altKey: boolean; metaKey: boolean }> = {}) => ({
  key,
  code,
  ctrlKey: false,
  altKey: false,
  metaKey: false,
  ...mods,
});

describe("key mapping", () => {
  it("maps letters, digits, function keys and named keys", () => {
    expect(codeToVk("KeyA")).toBe(0x41);
    expect(codeToVk("Digit7")).toBe(0x37);
    expect(codeToVk("F12")).toBe(0x7b);
    expect(codeToVk("Enter")).toBe(0x0d);
    expect(codeToVk("ArrowDown")).toBe(0x28);
  });

  it("never forwards the Windows key", () => {
    expect(codeToVk("MetaLeft")).toBeNull();
    expect(toInput(ev("Meta", "MetaLeft"), true)).toBeNull();
  });

  it("sends plain characters as text, shortcuts as keys", () => {
    expect(toInput(ev("ñ", "Semicolon"), true)).toEqual({ k: "text", text: "ñ" });
    expect(toInput(ev("ñ", "Semicolon"), false)).toBeNull();
    expect(toInput(ev("c", "KeyC", { ctrlKey: true }), true)).toEqual({ k: "key", vk: 0x43, down: true });
    expect(toInput(ev("Backspace", "Backspace"), false)).toEqual({ k: "key", vk: 0x08, down: false });
  });
});

describe("videoPoint", () => {
  const box = { left: 0, top: 0, width: 1000, height: 1000 };
  it("accounts for letterboxing", () => {
    // 1920x1080 in a 1000x1000 box: 1000x562.5, centred vertically.
    const c = videoPoint(500, 500, box, 1920, 1080);
    expect(c?.x).toBeCloseTo(0.5, 5);
    expect(c?.y).toBeCloseTo(0.5, 5);
    expect(videoPoint(500, 100, box, 1920, 1080)).toBeNull();
    const p = videoPoint(0, 218.75, box, 1920, 1080);
    expect(p?.x).toBeCloseTo(0, 5);
    expect(p?.y).toBeCloseTo(0, 5);
  });
});
