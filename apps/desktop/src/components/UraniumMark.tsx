// Original Uranium Remote mark: a "U" under a single dot, inside a soft ring.
export function UraniumMark({ size = 28 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 1024 1024" aria-hidden="true">
      <rect width="1024" height="1024" rx="224" fill="#0f1a14" />
      <circle cx="512" cy="512" r="300" fill="none" stroke="#a3e635" strokeWidth="40" strokeOpacity="0.35" />
      <path d="M352 330v190a160 160 0 0 0 320 0V330" fill="none" stroke="#a3e635" strokeWidth="92" strokeLinecap="round" />
      <circle cx="512" cy="212" r="46" fill="#a3e635" />
    </svg>
  );
}
