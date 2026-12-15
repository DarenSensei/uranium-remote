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

// ---------- Sprint 2: hosting, discovery, pairing, trusted devices ----------

import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface HostingStatus {
  enabled: boolean;
  port: number;
  addresses: string[];
  /** False if LAN announcement failed; manual address entry still works. */
  announced: boolean;
}

export interface DiscoveredHost {
  name: string;
  deviceId: string;
  address: string;
}

export type PairResult =
  | { result: "paired"; deviceId: string; name: string }
  | { result: "rejected" }
  | { result: "cancelled" };

export interface TrustedDevice {
  deviceId: string;
  name: string;
  fingerprint: string;
  /** "controller": that PC may ask to support this one. "host": this PC may support that one. */
  role: "controller" | "host";
  pairedAt: number;
  lastAddress?: string | null;
}

/** Sent when a person must answer: "pairing-request" on the host, "pairing-code" on the controller. */
export interface PairingPrompt {
  requestId: number;
  peerName: string;
  peerDeviceId: string;
  peerFingerprint: string;
  code: string;
  expiresInSecs: number;
}

function desktopOnly(): never {
  throw new Error("This works only in the desktop app.");
}

export async function getHostingStatus(): Promise<HostingStatus> {
  if (!inDesktopApp) return { enabled: false, port: 47821, addresses: [], announced: false };
  return invoke<HostingStatus>("hosting_status");
}

export async function setHosting(enabled: boolean): Promise<HostingStatus> {
  if (!inDesktopApp) desktopOnly();
  return invoke<HostingStatus>("set_hosting", { enabled });
}

export async function discoverHosts(): Promise<DiscoveredHost[]> {
  if (!inDesktopApp) return [];
  return invoke<DiscoveredHost[]>("discover_hosts");
}

/** Built-in free online servers (ADR-008). */
export interface OnlineStatus {
  enabled: boolean;
  online: boolean;
  servers: string[];
}

export async function onlineStatus(): Promise<OnlineStatus> {
  if (!inDesktopApp) return { enabled: false, online: false, servers: [] };
  return invoke<OnlineStatus>("online_status");
}

export async function setOnlineServers(enabled: boolean): Promise<OnlineStatus> {
  if (!inDesktopApp) desktopOnly();
  return invoke<OnlineStatus>("set_online_servers", { enabled });
}

/** `password`: the other PC's access password, so it pairs with no one there.
 * Only accepted together with a Device ID (never a bare address). */
export async function pairWithHost(address: string, password?: string): Promise<PairResult> {
  if (!inDesktopApp) desktopOnly();
  return invoke<PairResult>("pair_with_host", { address, password: password || null });
}

export async function answerPairing(requestId: number, approve: boolean): Promise<boolean> {
  if (!inDesktopApp) return false;
  return invoke<boolean>("answer_pairing", { requestId, approve });
}

export async function listTrusted(): Promise<TrustedDevice[]> {
  if (!inDesktopApp) return [];
  return invoke<TrustedDevice[]>("list_trusted");
}

export async function removeTrusted(deviceId: string): Promise<void> {
  if (!inDesktopApp) desktopOnly();
  return invoke<void>("remove_trusted", { deviceId });
}

export async function testConnection(deviceId: string): Promise<void> {
  if (!inDesktopApp) desktopOnly();
  return invoke<void>("test_connection", { deviceId });
}

/** Subscribes to an app event. Returns a no-op unsubscribe outside the desktop app. */
export async function onAppEvent<T>(name: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  if (!inDesktopApp) return () => {};
  return listen<T>(name, (e) => handler(e.payload));
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// ---------- Sprint 3: attended sessions ----------

export interface SessionInfo {
  id: number;
  /** "host": this PC is being supported. "controller": this PC is giving support. */
  role: "host" | "controller";
  peerName: string;
  peerDeviceId: string;
  /** False for view-only sessions. */
  control: boolean;
}

export interface SessionRequestPrompt {
  requestId: number;
  peerName: string;
  peerDeviceId: string;
  control: boolean;
  expiresInSecs: number;
}

export type InputEvent =
  | { k: "move"; x: number; y: number }
  | { k: "button"; button: number; down: boolean }
  | { k: "wheel"; dx: number; dy: number }
  | { k: "key"; vk: number; down: boolean }
  | { k: "text"; text: string };

/** With the host's access password the session starts without the Allow prompt. */
export async function startSession(deviceId: string, control: boolean, password?: string): Promise<SessionInfo> {
  if (!inDesktopApp) desktopOnly();
  return invoke<SessionInfo>("start_session", { deviceId, control, password: password || null });
}

export async function getAutostart(): Promise<boolean> {
  if (!inDesktopApp) return false;
  return invoke<boolean>("get_autostart");
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  if (!inDesktopApp) desktopOnly();
  return invoke<boolean>("set_autostart", { enabled });
}

export async function accessPasswordStatus(): Promise<boolean> {
  if (!inDesktopApp) return false;
  return invoke<boolean>("access_password_status");
}

/** Sets the access password, or removes it with null. Returns whether one is set. */
export async function setAccessPassword(password: string | null): Promise<boolean> {
  if (!inDesktopApp) desktopOnly();
  return invoke<boolean>("set_access_password", { password });
}

/** A paired host's wallpaper thumbnail as an object URL, or null. */
export async function deviceThumbnail(deviceId: string, refresh: boolean): Promise<string | null> {
  if (!inDesktopApp) return null;
  const bytes = await invoke<number[] | null>("device_thumbnail", { deviceId, refresh });
  if (!bytes || bytes.length === 0) return null;
  return URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "image/jpeg" }));
}

export async function viewerOffer(sessionId: number, sdp: string): Promise<string> {
  return invoke<string>("viewer_offer", { sessionId, sdp });
}

export async function viewerInput(sessionId: number, events: InputEvent[]): Promise<void> {
  return invoke<void>("viewer_input", { sessionId, events });
}

export async function endSession(sessionId: number): Promise<void> {
  if (!inDesktopApp) return;
  return invoke<void>("end_session", { sessionId });
}

export async function listSessions(): Promise<SessionInfo[]> {
  if (!inDesktopApp) return [];
  return invoke<SessionInfo[]>("session_status");
}

export interface InternetStatus {
  configured: boolean;
  online: boolean;
  server: string | null;
  hasCode: boolean;
  error: string | null;
}

export async function internetStatus(): Promise<InternetStatus> {
  if (!inDesktopApp) return { configured: false, online: false, server: null, hasCode: false, error: null };
  return invoke<InternetStatus>("internet_status");
}

/** Empty link turns Internet connections off. `code` null keeps the saved access code. */
export async function setInternet(link: string, code: string | null): Promise<InternetStatus> {
  if (!inDesktopApp) desktopOnly();
  return invoke<InternetStatus>("set_internet", { link, code });
}

export interface IceConfig {
  servers: RTCIceServer[];
  /** Developer test switch: video only through the relay. */
  relayOnly: boolean;
}

export async function iceServers(): Promise<IceConfig> {
  if (!inDesktopApp) return { servers: [], relayOnly: false };
  return invoke<IceConfig>("ice_servers");
}