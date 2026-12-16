import { useEffect, useRef, useState } from "react";
import {
  CHECK_EVERY_MS,
  INITIAL_PRESENCE,
  nextCheckKind,
  type Presence,
  type PresenceState,
} from "./presence";
import { deviceThumbnail, testConnection } from "./tauri";

export interface DevicePresence {
  presence: Presence;
  /** Object URL of the wallpaper thumbnail (fresh, or the copy kept from last time). */
  thumbUrl: string | null;
}

/**
 * Checks each saved host every half minute while the window is visible, and keeps its
 * wallpaper thumbnail up to date. Returns the status and thumbnail per Device ID.
 */
export function useDevicePresence(hostIds: string[]): Record<string, DevicePresence> {
  const [view, setView] = useState<Record<string, DevicePresence>>({});
  const key = hostIds.join(",");
  const idsRef = useRef(hostIds);
  idsRef.current = hostIds;

  useEffect(() => {
    let alive = true;
    const ids = idsRef.current;
    const states = new Map<string, PresenceState>(ids.map((id) => [id, { ...INITIAL_PRESENCE }]));
    const urls = new Map<string, string | null>();
    const busy = new Set<string>();

    const publish = () => {
      if (!alive) return;
      const next: Record<string, DevicePresence> = {};
      for (const id of ids) {
        next[id] = { presence: states.get(id)?.presence ?? "checking", thumbUrl: urls.get(id) ?? null };
      }
      setView(next);
    };

    const setUrl = (id: string, url: string | null) => {
      const old = urls.get(id);
      if (old && old !== url) URL.revokeObjectURL(old);
      urls.set(id, url);
    };

    // Show the copy kept from last time at once, until a fresh one arrives.
    for (const id of ids) {
      deviceThumbnail(id, false)
        .then((u) => {
          if (!alive) {
            if (u) URL.revokeObjectURL(u);
            return;
          }
          if (u && !urls.has(id)) {
            setUrl(id, u);
            publish();
          } else if (u) {
            URL.revokeObjectURL(u);
          }
        })
        .catch(() => {});
    }

    const check = async (id: string) => {
      const s = states.get(id);
      if (!s || busy.has(id)) return;
      busy.add(id);
      try {
        if (nextCheckKind(s, Date.now()) === "wallpaper") {
          const u = await deviceThumbnail(id, true);
          if (!alive) {
            if (u) URL.revokeObjectURL(u);
            return;
          }
          // Online; null means the owner does not share a wallpaper (or has none).
          setUrl(id, u);
          states.set(id, { presence: "online", wallpaperAt: Date.now() });
        } else {
          await testConnection(id);
          states.set(id, { ...s, presence: "online" });
        }
      } catch {
        // Not reachable: keep the last wallpaper, shown dimmed.
        states.set(id, { ...s, presence: "offline" });
      } finally {
        busy.delete(id);
        publish();
      }
    };

    const checkAll = () => {
      if (document.visibilityState === "hidden") return;
      ids.forEach((id) => void check(id));
    };

    publish();
    checkAll();
    const timer = window.setInterval(checkAll, CHECK_EVERY_MS);
    const onVisible = () => {
      if (document.visibilityState === "visible") checkAll();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      alive = false;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
      urls.forEach((u) => u && URL.revokeObjectURL(u));
    };
  }, [key]);

  return view;
}
