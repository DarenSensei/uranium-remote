// Which device the UI runs on. The Android app (ADR-009) reuses this UI with a phone
// layout and touch controls. In a plain browser, add ?phone=1 to preview the phone layout.

function detectPhone(): boolean {
  if (typeof navigator === "undefined") return false;
  if (/Android/i.test(navigator.userAgent)) return true;
  return typeof location !== "undefined" && new URLSearchParams(location.search).has("phone");
}

/** True in the Android app. The phone controls PCs; it does not accept connections. */
export const isPhone = detectPhone();
