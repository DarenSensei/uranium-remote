import { describe, expect, it } from "vitest";
import { Gestures, LONG_PRESS_MS, type GestureSink, type Pt } from "./touch";
import { fromBeforeInput, keyPress, typed } from "./keybar";
import type { InputEvent } from "./tauri";

function setup(mode: "touchpad" | "direct" = "touchpad") {
  const out: InputEvent[] = [];
  const timers: { at: number; fn: () => void; live: boolean }[] = [];
  const zoom: number[] = [];
  const sink: GestureSink = {
    input: (e) => out.push(e),
    // A 1000 x 500 picture at the top-left of the screen.
    toRemote: (x, y) => (x < 0 || x > 1000 || y < 0 || y > 500 ? null : { x: x / 1000, y: y / 500 }),
    shownSize: () => ({ w: 1000, h: 500 }),
    zoomBy: (f) => zoom.push(f),
    panBy: () => {},
    schedule: (fn, ms) => {
      const t = { at: ms, fn, live: true };
      timers.push(t);
      return () => (t.live = false);
    },
  };
  const g = new Gestures(sink);
  g.mode = mode;
  const fire = () => timers.filter((t) => t.live).forEach((t) => ((t.live = false), t.fn()));
  return { g, out, fire, zoom };
}

const p = (x: number, y: number, id = 1): Pt => ({ id, x, y });
const kinds = (out: InputEvent[]) => out.map((e) => (e.k === "button" ? `${e.button}${e.down ? "v" : "^"}` : e.k));

describe("touchpad mode", () => {
  it("tap clicks at the pointer, not at the finger", () => {
    const { g, out } = setup();
    g.down([p(900, 400)], 0);
    g.up([], 100);
    expect(kinds(out)).toEqual(["move", "0v", "0^"]);
    expect(out[0]).toEqual({ k: "move", x: 0.5, y: 0.5 });
  });

  it("dragging one finger moves the pointer relative to where it was", () => {
    const { g, out } = setup();
    g.down([p(100, 100)], 0);
    g.move([p(120, 100)]);
    g.move([p(220, 100)]);
    g.up([], 400);
    const last = out.filter((e) => e.k === "move").pop()!;
    expect(last.k === "move" && last.x).toBeCloseTo(0.5 + (120 / 1000) * 1.6);
    expect(kinds(out)).not.toContain("0v");
  });

  it("double-tap and drag holds the left button", () => {
    const { g, out } = setup();
    g.down([p(100, 100)], 0);
    g.up([], 100);
    g.down([p(105, 100)], 200);
    g.move([p(200, 100)]);
    g.up([], 600);
    expect(kinds(out)).toEqual(["move", "0v", "0^", "0v", "move", "0^"]);
  });

  it("long press right-clicks", () => {
    const { g, out, fire } = setup();
    g.down([p(100, 100)], 0);
    fire();
    g.up([], LONG_PRESS_MS + 10);
    expect(kinds(out)).toEqual(["move", "2v", "2^"]);
  });

  it("two-finger tap right-clicks", () => {
    const { g, out } = setup();
    g.down([p(100, 100)], 0);
    g.down([p(100, 100), p(200, 100, 2)], 10);
    g.up([p(200, 100, 2)], 100);
    g.up([], 110);
    expect(kinds(out)).toEqual(["move", "2v", "2^"]);
  });

  it("two-finger drag up scrolls down", () => {
    const { g, out } = setup();
    g.down([p(100, 300), p(200, 300, 2)], 0);
    g.move([p(100, 280), p(200, 280, 2)]);
    g.move([p(100, 200), p(200, 200, 2)]);
    g.up([], 500);
    const wheels = out.filter((e) => e.k === "wheel");
    expect(wheels.length).toBe(2);
    expect(wheels.every((w) => w.k === "wheel" && w.dy === 120)).toBe(true);
  });

  it("pinch zooms and sends nothing to the PC", () => {
    const { g, out, zoom } = setup();
    g.down([p(100, 100), p(200, 100, 2)], 0);
    g.move([p(50, 100), p(250, 100, 2)]);
    g.up([], 500);
    expect(out).toEqual([]);
    expect(zoom[0]).toBeCloseTo(2);
  });
});

describe("direct mode", () => {
  it("tap clicks where the finger is", () => {
    const { g, out } = setup("direct");
    g.down([p(250, 125)], 0);
    g.up([], 100);
    expect(out[0]).toEqual({ k: "move", x: 0.25, y: 0.25 });
    expect(kinds(out)).toEqual(["move", "0v", "0^"]);
  });

  it("drag presses at the start point and releases at the end", () => {
    const { g, out } = setup("direct");
    g.down([p(100, 100)], 0);
    g.move([p(300, 100)]);
    g.up([], 400);
    expect(kinds(out)).toEqual(["move", "0v", "move", "0^"]);
    expect(out[0]).toEqual({ k: "move", x: 0.1, y: 0.2 });
  });

  it("taps outside the picture do nothing", () => {
    const { g, out } = setup("direct");
    g.down([p(1200, 100)], 0);
    g.up([], 100);
    expect(out).toEqual([]);
  });
});

describe("special keys", () => {
  it("wraps a key in sticky modifiers", () => {
    expect(keyPress(0x09, ["alt"])).toEqual([
      { k: "key", vk: 0xa4, down: true },
      { k: "key", vk: 0x09, down: true },
      { k: "key", vk: 0x09, down: false },
      { k: "key", vk: 0xa4, down: false },
    ]);
  });

  it("turns Ctrl + a letter into a shortcut and plain letters into text", () => {
    expect(typed("c", ["ctrl"])[1]).toEqual({ k: "key", vk: 0x43, down: true });
    expect(typed("hello", [])).toEqual([{ k: "text", text: "hello" }]);
  });

  it("maps soft-keyboard backspace and enter", () => {
    expect(fromBeforeInput("deleteContentBackward", null, [])[0]).toEqual({ k: "key", vk: 0x08, down: true });
    expect(fromBeforeInput("insertLineBreak", null, [])[0]).toEqual({ k: "key", vk: 0x0d, down: true });
    expect(fromBeforeInput("insertText", "é", [])).toEqual([{ k: "text", text: "é" }]);
  });
});
