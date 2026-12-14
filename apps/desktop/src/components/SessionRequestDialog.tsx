import { useEffect, useRef, useState } from "react";
import { Button } from "./Button";
import { answerPairing, onAppEvent, type SessionRequestPrompt } from "../lib/tauri";

/**
 * Asks the person at this PC whether a paired PC may start a session. Shown for every
 * session. Focus starts on Deny; Escape denies; no answer within the limit denies.
 */
export function SessionRequestDialog() {
  const [prompt, setPrompt] = useState<SessionRequestPrompt | null>(null);
  const [secondsLeft, setSecondsLeft] = useState(0);
  const denyButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const subs = [
      onAppEvent<SessionRequestPrompt>("session-request", setPrompt),
      onAppEvent<{ requestId: number }>("pairing-closed", (p) =>
        setPrompt((cur) => (cur && cur.requestId === p.requestId ? null : cur)),
      ),
    ];
    return () => {
      subs.forEach((s) => s.then((un) => un()));
    };
  }, []);

  useEffect(() => {
    if (!prompt) return;
    denyButton.current?.focus();
    const started = Date.now();
    setSecondsLeft(prompt.expiresInSecs);
    const timer = window.setInterval(() => {
      const left = prompt.expiresInSecs - Math.floor((Date.now() - started) / 1000);
      if (left <= 0) setPrompt(null);
      else setSecondsLeft(left);
    }, 500);
    return () => window.clearInterval(timer);
  }, [prompt]);

  if (!prompt) return null;

  const answer = (allow: boolean) => {
    void answerPairing(prompt.requestId, allow);
    setPrompt(null);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-6">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="session-title"
        aria-describedby="session-body"
        className="w-full max-w-md rounded-lg border border-border bg-surface p-6 shadow-lg"
        onKeyDown={(e) => {
          if (e.key === "Escape") answer(false);
        }}
      >
        <h2 id="session-title" className="text-lg font-semibold text-text">
          {prompt.peerName} wants to {prompt.control ? "view and control" : "view"} this PC
        </h2>
        <div id="session-body" className="mt-3 space-y-3 text-sm text-text">
          <p className="text-muted">Device ID {prompt.peerDeviceId}</p>
          <p>
            If you allow it, they will see your screen
            {prompt.control ? " and can use the mouse and keyboard on this PC" : ""}. A banner stays on this PC during
            the session, and you can end it at any time.
          </p>
          <p className="text-xs text-muted">Denied automatically in {secondsLeft} s.</p>
        </div>
        <div className="mt-6 flex justify-end gap-3">
          <Button ref={denyButton} variant="secondary" onClick={() => answer(false)}>
            Deny
          </Button>
          <Button onClick={() => answer(true)}>{prompt.control ? "Allow view and control" : "Allow viewing"}</Button>
        </div>
      </div>
    </div>
  );
}
