/**
 * A saved host's desktop background, 16:9, or a plain tile with its first letter.
 * Dimmed while the PC is offline, so the last known wallpaper still helps find it.
 */
export function DeviceThumb({ name, url, offline }: { name: string; url: string | null; offline: boolean }) {
  return (
    <div className="aspect-video w-full overflow-hidden rounded-md border border-border bg-accent-soft">
      {url ? (
        <img
          src={url}
          alt={`Desktop background of ${name}`}
          className={`h-full w-full object-cover transition-[filter,opacity] duration-200 ${offline ? "opacity-50 grayscale" : ""}`}
          draggable={false}
        />
      ) : (
        <div className="flex h-full w-full items-center justify-center text-2xl font-semibold text-muted" aria-hidden="true">
          {name.slice(0, 1).toUpperCase()}
        </div>
      )}
    </div>
  );
}
