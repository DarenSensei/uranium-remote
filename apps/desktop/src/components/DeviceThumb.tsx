import { useEffect, useState } from "react";
import { deviceThumbnail } from "../lib/tauri";

/**
 * A saved host's desktop background, 16:9. Shows the kept copy at once, then asks the
 * host for a fresh one if `refresh` is set. Falls back to a plain tile.
 */
export function DeviceThumb({ deviceId, name, refresh }: { deviceId: string; name: string; refresh: boolean }) {
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    let fresh = false;
    const made: string[] = [];
    deviceThumbnail(deviceId, false)
      .then((u) => {
        if (u) made.push(u);
        if (alive && u && !fresh) setUrl(u);
      })
      .catch(() => {});
    if (refresh) {
      deviceThumbnail(deviceId, true)
        .then((u) => {
          fresh = true;
          if (u) made.push(u);
          if (alive) setUrl(u);
        })
        .catch(() => {}); // offline: keep the kept copy
    }
    return () => {
      alive = false;
      made.forEach((u) => URL.revokeObjectURL(u));
    };
  }, [deviceId, refresh]);

  return (
    <div className="aspect-video w-full overflow-hidden rounded-md border border-border bg-accent-soft">
      {url ? (
        <img src={url} alt={`Desktop background of ${name}`} className="h-full w-full object-cover" draggable={false} />
      ) : (
        <div className="flex h-full w-full items-center justify-center text-2xl font-semibold text-muted" aria-hidden="true">
          {name.slice(0, 1).toUpperCase()}
        </div>
      )}
    </div>
  );
}
