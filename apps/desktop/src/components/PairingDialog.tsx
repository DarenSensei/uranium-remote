import { useEffect, useRef, useState } from "react";
import { Button } from "./Button";
import { answerPairing, onAppEvent, type PairingPrompt } from "../lib/tauri";

type Prompt = PairingPrompt & { side: "host" | "controller" };

/**
 * Shows pairing questions from the Rust side and sends back the person's answer.
 * Host: "Approve this computer?" Controller: "Does the code match?"
 * Nothing is approved unless the person presses the approve button.
 */
export function PairingDialog() {
  const [prompt, setPrompt] = useState<Prompt | null>(null);
  const [secondsLeft, setSecondsLeft] = useState(0);
  const safeButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const subs = [
      onAppEvent<PairingPrompt>("pairing-request", (p) => setPrompt({ ...p, side: "host" })),
      onAppEvent<PairingPrompt>("pairing-code", (p) => setPrompt({ ...p, side: "controller" })),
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
    setSecondsLeft(prompt.expiresInSecs);
    safeButton.current?.focus();
    const started = Date.now();
    const timer = window.setInterval(() => {
      const left = prompt.expiresInSecs - Math.floor((Date.now() - started) / 1000);
      if (left <= 0) {
        setPrompt(null);
      } else {
        setSecondsLeft(left);
      }
    }, 500);
    return () => window.clearInterval(timer);
  }, [prompt]);

  if (!prompt) return null;

  const answer = (approve: boolean) => {
    void answerPairing(prompt.requestId, approve);
    setPrompt(null);
  };

  const isHost = prompt.side === "host";
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-6">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="pairing-title"
        aria-describedby="pairing-body"
        className="w-full max-w-md rounded-lg border border-border bg-surface p-6 shadow-lg"
        onKeyDown={(e) => {
          if (e.key === "Escape") answer(false);
        }}
      >
        <h2 id="pairing-title" className="text-lg font-semibold text-text">
          {isHost ? "A computer wants to pair with this one" : "Check the code on the other computer"}
        </h2>
        <div id="pairing-body" className="mt-3 space-y-3 text-sm text-text">
          <p>
            <span className="font-semibold">{prompt.peerName}</span>{" "}
            <span className="text-muted">(ID {prompt.peerDeviceId})</span>
          </p>
          <div className="rounded-md border border-border bg-surface-2 py-4 text-center">
            <p className="text-xs text-muted">Pairing code</p>
            <p className="font-mono text-3xl font-semibold tracking-widest text-text">{prompt.code}</p>
          </div>
          {isHost ? (
            <p>
              Approve only if you expected this, you know who is asking, and the code on their screen is exactly the
              same. Pairing lets that computer <strong>ask</strong> to connect later. You will still be asked to approve
              every session.
            </p>
          ) : (
            <p>
              The other computer shows a code too. Confirm only if both codes are exactly the same. If they differ,
              someone may be intercepting the connection.
            </p>
          )}
          <p className="text-xs text-muted">Closes automatically in {secondsLeft} s.</p>
        </div>
        <div className="mt-6 flex justify-end gap-3">
          <Button ref={safeButton} variant="secondary" onClick={() => answer(false)}>
            {isHost ? "Reject" : "Codes differ, cancel"}
          </Button>
          <Button onClick={() => answer(true)}>{isHost ? "Approve pairing" : "Codes match"}</Button>
        </div>
      </div>
    </div>
  );
}
