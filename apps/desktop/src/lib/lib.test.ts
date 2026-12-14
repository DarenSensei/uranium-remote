import { describe, expect, it } from "vitest";
import { MAX_DISPLAY_NAME_CHARS, validateDisplayName } from "./settings";
import { sampleDevicesEnabled } from "./sampleDevices";

describe("validateDisplayName", () => {
  it("accepts an empty name and a normal name", () => {
    expect(validateDisplayName("")).toBeNull();
    expect(validateDisplayName("Front desk PC")).toBeNull();
  });

  it("ignores surrounding spaces when counting", () => {
    expect(validateDisplayName(`  ${"a".repeat(MAX_DISPLAY_NAME_CHARS)}  `)).toBeNull();
  });

  it("rejects names that are too long", () => {
    expect(validateDisplayName("a".repeat(MAX_DISPLAY_NAME_CHARS + 1))).toMatch(/64 characters/);
  });

  it("rejects control characters", () => {
    expect(validateDisplayName("bad\u0007name")).toMatch(/control characters/);
  });
});

describe("sampleDevicesEnabled", () => {
  it("is off in production even when the flag is set", () => {
    expect(sampleDevicesEnabled({ DEV: false, VITE_SAMPLE_DEVICES: "true" })).toBe(false);
  });

  it("is off in development unless the flag is set", () => {
    expect(sampleDevicesEnabled({ DEV: true })).toBe(false);
    expect(sampleDevicesEnabled({ DEV: true, VITE_SAMPLE_DEVICES: "false" })).toBe(false);
  });

  it("is on only in development with the flag", () => {
    expect(sampleDevicesEnabled({ DEV: true, VITE_SAMPLE_DEVICES: "true" })).toBe(true);
  });
});
