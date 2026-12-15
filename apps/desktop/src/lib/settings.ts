// Mirrors src-tauri/src/settings.rs. The Rust side is the source of truth and validates
// again on save; this copy only gives the user instant feedback.

export type Role = "controller" | "host" | "both";
export type Theme = "system" | "light" | "dark";

export interface Settings {
  schemaVersion: number;
  deviceDisplayName: string;
  role: Role;
  theme: Theme;
  /** Set by the Hosting switch; hosting resumes when the app starts. */
  hostingEnabled: boolean;
  /** Let paired PCs show this PC's desktop background as a thumbnail. */
  shareWallpaper: boolean;
  /** Built-in online servers; changed only through setOnlineServers. */
  useOnlineServers: boolean;
}

export const MAX_DISPLAY_NAME_CHARS = 64;

export const DEFAULT_SETTINGS: Settings = {
  schemaVersion: 1,
  deviceDisplayName: "",
  role: "controller",
  theme: "system",
  hostingEnabled: false,
  shareWallpaper: true,
  useOnlineServers: true,
};

// Matches Rust's char::is_control (Unicode general category Cc).
const CONTROL_CHARS = /\p{Cc}/u;

/** Returns an error message for the user, or null when the name is acceptable. */
export function validateDisplayName(name: string): string | null {
  const trimmed = name.trim();
  if ([...trimmed].length > MAX_DISPLAY_NAME_CHARS) {
    return `Device name must be ${MAX_DISPLAY_NAME_CHARS} characters or fewer.`;
  }
  if (CONTROL_CHARS.test(trimmed)) {
    return "Device name cannot contain control characters.";
  }
  return null;
}
