import { useEffect, useRef, useState, type FormEvent } from "react";
import { Button } from "./Button";
import { TextField } from "./TextField";
import { errorText, startSession, type TrustedDevice } from "../lib/tauri";

/**
 * Connect to a saved PC. With that PC's access password the session starts at once;
 * without one, the person there is asked to allow it.
 */
export function ConnectDialog({
  device,
  control,
  onClose,
}: {
  device: TrustedDevice;
  control: boolean;
  onClose: () => void;
}) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const field = useRef<HTMLDivElement>(null);

  useEffect(() => {
    field.current?.querySelector("input")?.focus();
  }, []);

  async function connect(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await startSession(device.deviceId, control, password);
      setPassword("");
      onClose(); // the viewer opens in its own tab
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/50 p-6">
      <form
        role="dialog"
        aria-modal="true"
        aria-labelledby="connect-title"
        onSubmit={connect}
        onKeyDown={(e) => {
          if (e.key === "Escape" && !busy) onClose();
        }}
        className="w-full max-w-md rounded-lg border border-border bg-surface p-6 shadow-lg"
      >
        <h2 id="connect-title" className="text-lg font-semibold text-text">
          {control ? "Connect to" : "View"} {device.name}
        </h2>
        <p className="mt-1 font-mono text-xs text-muted">{device.deviceId}</p>
        <div ref={field} className="mt-4">
          <TextField
            label="Access password (optional)"
            type="password"
            autoComplete="off"
            value={password}
            maxLength={128}
            onChange={(e) => setPassword(e.target.value)}
            hint="With the password set on that PC, the session starts without anyone pressing Allow. Leave it empty to ask the person there."
            error={error}
          />
        </div>
        {busy && (
          <p role="status" className="mt-3 text-sm text-muted">
            {password ? "Checking the password..." : `Waiting for the person at ${device.name} to allow the session...`}
          </p>
        )}
        <div className="mt-6 flex justify-end gap-3">
          <Button type="button" variant="secondary" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button type="submit" disabled={busy}>
            {password ? "Connect with password" : "Ask to connect"}
          </Button>
        </div>
      </form>
    </div>
  );
}
