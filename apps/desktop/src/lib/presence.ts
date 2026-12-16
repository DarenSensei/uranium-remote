// Online/offline status and wallpaper refresh for saved devices on the Dashboard.
//
// A saved host counts as online when this PC can open its paired, encrypted connection
// to it (LAN first, then the Internet path). Nothing is sent but the handshake, so a
// check shares no screen content. The wallpaper thumbnail is asked for less often, and
// only arrives if the owner of that PC leaves "Share my wallpaper" on in Settings.

export type Presence = "checking" | "online" | "offline";

export interface PresenceState {
  presence: Presence;
  /** When the wallpaper was last asked for successfully (ms since epoch), or null. */
  wallpaperAt: number | null;
}

/** How often each saved host is checked while the Dashboard is open and visible. */
export const CHECK_EVERY_MS = 30_000;
/** How often an online host is asked for its wallpaper again. */
export const WALLPAPER_EVERY_MS = 10 * 60_000;

export const INITIAL_PRESENCE: PresenceState = { presence: "checking", wallpaperAt: null };

/**
 * What the next check of a host should do: "wallpaper" asks for the thumbnail (which also
 * tells us it is online), "ping" only opens the connection. The wallpaper is asked for
 * the first time, whenever the host was not known to be online, and when it is stale.
 */
export function nextCheckKind(s: PresenceState, now: number): "wallpaper" | "ping" {
  if (s.presence !== "online" || s.wallpaperAt === null) return "wallpaper";
  return now - s.wallpaperAt >= WALLPAPER_EVERY_MS ? "wallpaper" : "ping";
}

export const PRESENCE_LABEL: Record<Presence, string> = {
  checking: "Checking...",
  online: "Online",
  offline: "Offline",
};
