import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { ConnectDialog } from "../components/ConnectDialog";
import { DeviceThumb } from "../components/DeviceThumb";
import { StatusPill } from "../components/StatusPill";
import { PageHeader, type PageId } from "../layout/AppShell";
import { useCallback, useEffect, useState } from "react";
import type { Role, Settings } from "../lib/settings";
import {
  getDeviceIdentity,
  getHostingStatus,
  listTrusted,
  onAppEvent,
  type DeviceIdentity,
  type HostingStatus,
  type TrustedDevice,
} from "../lib/tauri";

const ROLE_LABEL: Record<Role, string> = {
  controller: "Controller (gives support)",
  host: "Host (receives support)",
  both: "Controller and host",
};

/** Saved (paired) PCs as tiles with their desktop background and a Connect button. */
function SavedDevices({ devices, onNavigate }: { devices: TrustedDevice[]; onNavigate: (p: PageId) => void }) {
  const [connect, setConnect] = useState<{ device: TrustedDevice; control: boolean } | null>(null);

  return (
    <Card title="Saved devices" className="mt-4">
      {devices.length === 0 ? (
        <div className="flex items-center justify-between gap-4">
          <p className="text-sm text-muted">No saved devices yet. Connect to a PC once and it is saved here.</p>
          <Button onClick={() => onNavigate("devices")}>Connect to a PC</Button>
        </div>
      ) : (
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-4">
          {devices.map((d) => (
            <li key={d.deviceId} className="flex flex-col gap-2 rounded-lg border border-border p-3">
              <DeviceThumb deviceId={d.deviceId} name={d.name} refresh={d.role === "host"} />
              <div className="min-w-0">
                <p className="truncate text-sm font-medium text-text">{d.name}</p>
                <p className="font-mono text-xs text-muted">{d.deviceId}</p>
              </div>
              {d.role === "host" ? (
                <div className="flex gap-2">
                  <Button onClick={() => setConnect({ device: d, control: true })}>Connect</Button>
                  <Button variant="secondary" onClick={() => setConnect({ device: d, control: false })}>
                    View only
                  </Button>
                </div>
              ) : (
                <p className="text-xs text-muted">Can ask to support this PC</p>
              )}
            </li>
          ))}
        </ul>
      )}
      {connect && <ConnectDialog device={connect.device} control={connect.control} onClose={() => setConnect(null)} />}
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
  const [hosting, setHostingState] = useState<HostingStatus | null>(null);
  useEffect(() => {
    // Accepting connections starts on its own; poll briefly until it is up.
    let n = 0;
    const tick = () => getHostingStatus().then(setHostingState).catch(() => setHostingState(null));
    tick();
    const t = window.setInterval(() => {
      n += 1;
      tick();
      if (n > 30) window.clearInterval(t);
    }, 2000);
    return () => window.clearInterval(t);
  }, []);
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
          <div className="mt-3">
            {hosting?.enabled ? (
              <StatusPill status="ok" label="Ready for connections" />
            ) : (
              <StatusPill status="warn" label="Starting..." />
            )}
          </div>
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
    </>
  );
}
