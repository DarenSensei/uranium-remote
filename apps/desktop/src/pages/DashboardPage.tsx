import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { StatusPill } from "../components/StatusPill";
import { PageHeader, type PageId } from "../layout/AppShell";
import { useCallback, useEffect, useState } from "react";
import type { Role, Settings } from "../lib/settings";
import {
  errorText,
  getDeviceIdentity,
  listTrusted,
  onAppEvent,
  startSession,
  type DeviceIdentity,
  type TrustedDevice,
} from "../lib/tauri";

const ROLE_LABEL: Record<Role, string> = {
  controller: "Controller (gives support)",
  host: "Host (receives support)",
  both: "Controller and host",
};

/** Saved (paired) PCs with a one-click Connect for the ones this PC can support. */
function SavedDevices({ devices, onNavigate }: { devices: TrustedDevice[]; onNavigate: (p: PageId) => void }) {
  const [connecting, setConnecting] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  const connect = async (d: TrustedDevice, control: boolean) => {
    setConnecting(d.deviceId);
    setNotice({ kind: "ok", text: `Waiting for the person at ${d.name} to allow the session.` });
    try {
      await startSession(d.deviceId, control);
      setNotice(null); // the viewer opens on its own
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setConnecting(null);
    }
  };

  return (
    <Card title="Saved devices" className="mt-4">
      {devices.length === 0 ? (
        <div className="flex items-center justify-between gap-4">
          <p className="text-sm text-muted">No saved devices yet. Connect to a PC once and it is saved here.</p>
          <Button onClick={() => onNavigate("devices")}>Connect to a PC</Button>
        </div>
      ) : (
        <ul className="divide-y divide-border">
          {devices.map((d) => (
            <li key={d.deviceId} className="flex items-center gap-4 py-2">
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium text-text">{d.name}</p>
                <p className="font-mono text-xs text-muted">{d.deviceId}</p>
              </div>
              {d.role === "host" ? (
                <span className="inline-flex gap-2">
                  <Button onClick={() => connect(d, true)} disabled={connecting !== null}>
                    {connecting === d.deviceId ? "Waiting..." : "Connect"}
                  </Button>
                  <Button variant="secondary" onClick={() => connect(d, false)} disabled={connecting !== null}>
                    View only
                  </Button>
                </span>
              ) : (
                <span className="text-xs text-muted">Can ask to support this PC</span>
              )}
            </li>
          ))}
        </ul>
      )}
      {notice && (
        <p role="status" className={`mt-3 text-sm ${notice.kind === "error" ? "text-danger" : "text-muted"}`}>
          {notice.text}
        </p>
      )}
    </Card>
  );
}

export function DashboardPage({
  settings,
  activeSessions,
  onNavigate,
}: {
  settings: Settings;
  activeSessions: number;
  onNavigate: (p: PageId) => void;
}) {
  const name = settings.deviceDisplayName || "Not named yet";
  const [identity, setIdentity] = useState<DeviceIdentity | null>(null);
  const [devices, setDevices] = useState<TrustedDevice[]>([]);
  const refresh = useCallback(() => {
    listTrusted().then(setDevices).catch(() => setDevices([]));
  }, []);
  useEffect(() => {
    getDeviceIdentity().then(setIdentity).catch(() => setIdentity(null));
    refresh();
    const sub = onAppEvent("trusted-changed", refresh);
    return () => {
      sub.then((un) => un());
    };
  }, [refresh]);
  return (
    <>
      <PageHeader title="Dashboard" description="An overview of this computer and its remote-support status." />
      <div className="grid grid-cols-3 gap-4">
        <Card title="This device">
          <p className="text-lg font-semibold text-text">{name}</p>
          <p className="mt-1 text-sm text-muted">{ROLE_LABEL[settings.role]}</p>
          <dl className="mt-3 space-y-1 text-sm">
            <div className="flex gap-2">
              <dt className="text-muted">Device ID</dt>
              <dd className="font-mono text-text">{identity?.deviceId ?? "Available in the desktop app"}</dd>
            </div>
            {identity && (
              <div className="flex gap-2">
                <dt className="text-muted">Fingerprint</dt>
                <dd className="font-mono text-xs leading-5 text-text">{identity.fingerprint}</dd>
              </div>
            )}
          </dl>
        </Card>
        <Card title="Remote sessions">
          {activeSessions > 0 ? (
            <StatusPill status="ok" label={`${activeSessions} active`} />
          ) : (
            <StatusPill status="idle" label="Not connected" />
          )}
          <p className="mt-3 text-sm text-muted">Up to 10 sessions can run at once. Each opens in its own tab.</p>
        </Card>
        <Card title="Paired devices">
          <p className="text-lg font-semibold text-text">{devices.length}</p>
          <p className="mt-1 text-sm text-muted">Pair and manage PCs on the Devices page.</p>
        </Card>
      </div>
      <SavedDevices devices={devices} onNavigate={onNavigate} />
      <Card title="Get started" className="mt-4">
        <div className="flex gap-3">
          <Button onClick={() => onNavigate("settings")}>Name this device</Button>
          <Button variant="secondary" onClick={() => onNavigate("devices")}>View devices</Button>
        </div>
      </Card>
    </>
  );
}
