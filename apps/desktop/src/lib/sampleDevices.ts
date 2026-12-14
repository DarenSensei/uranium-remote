// Development-only sample data for the device list (UR-S1-09).
// Shown only when running `npm run tauri dev` with VITE_SAMPLE_DEVICES=true.
// Release builds never show it: Vite sets DEV to false and the data is dropped.

export interface DeviceRow {
  id: string;
  name: string;
  status: "online" | "offline";
  lastSeen: string;
}

interface EnvLike {
  DEV: boolean;
  VITE_SAMPLE_DEVICES?: string;
}

export function sampleDevicesEnabled(env: EnvLike): boolean {
  return env.DEV === true && env.VITE_SAMPLE_DEVICES === "true";
}

export const SAMPLE_DEVICES: DeviceRow[] = [
  { id: "sample-1", name: "SAMPLE Workshop PC", status: "online", lastSeen: "Sample data" },
  { id: "sample-2", name: "SAMPLE Front desk laptop", status: "offline", lastSeen: "Sample data" },
];
