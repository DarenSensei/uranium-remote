// Typed wrappers around the Rust commands. Every command the UI can call is listed here
// and must also be granted in src-tauri/capabilities/default.json.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { DEFAULT_SETTINGS, type Settings } from "./settings";

export interface AppInfo {
  name: string;
  version: string;
}

/** True inside the desktop app; false when the UI runs in a plain browser via `npm run dev`. */
export const inDesktopApp = isTauri();

export async function getAppInfo(): Promise<AppInfo> {
  if (!inDesktopApp) return { name: "Uranium Remote", version: "browser preview" };
  return invoke<AppInfo>("app_info");
}

export async function getSettings(): Promise<Settings> {
  if (!inDesktopApp) return { ...DEFAULT_SETTINGS };
  return invoke<Settings>("get_settings");
}

export async function saveSettings(newSettings: Settings): Promise<Settings> {
  if (!inDesktopApp) {
    throw new Error("Settings can only be saved in the desktop app.");
  }
  return invoke<Settings>("save_settings", { newSettings });
}

export interface DeviceIdentity {
  /** 9-digit ID for people to read. An identifier only, never a password. */
  deviceId: string;
  /** Short key fingerprint for comparing devices by eye. */
  fingerprint: string;
}

export async function getDeviceIdentity(): Promise<DeviceIdentity | null> {
  if (!inDesktopApp) return null;
  return invoke<DeviceIdentity>("device_identity");
}
