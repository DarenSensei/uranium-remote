// The Uranium Remote logo: the owner's green pixel-art flame (public/flame.svg).
// `tile` puts it on the dark rounded square used for the app icon.
export function FlameMark({ size = 28, tile = false }: { size?: number; tile?: boolean }) {
  const flame = (
    <img
      src="/flame.svg"
      alt=""
      aria-hidden="true"
      draggable={false}
      className="pixelated"
      style={{ height: tile ? size * 0.8 : size, width: "auto" }}
    />
  );
  if (!tile) return flame;
  return (
    <span
      aria-hidden="true"
      className="relative inline-flex shrink-0 items-center justify-center overflow-hidden rounded-[22%] bg-[#0a120e] ring-1 ring-white/10"
      style={{ width: size, height: size }}
    >
      <span className="absolute inset-x-[18%] bottom-[8%] top-[40%] rounded-full bg-[#00c846]/35 blur-md" />
      <span className="relative">{flame}</span>
    </span>
  );
}
