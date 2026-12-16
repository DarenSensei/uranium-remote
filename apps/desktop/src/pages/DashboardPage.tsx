import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { ConnectDialog } from "../components/ConnectDialog";
import { DeviceThumb } from "../components/DeviceThumb";
import { Icon } from "../components/Icon";
import { StatusPill } from "../components/StatusPill";
import { PageHeader, type PageId } from "../layout/AppShell";
import { useCallback, useEffect, useMemo, useState } from "react";
import { PRESENCE_LABEL, type Presence } from "../lib/presence";
import type { Role, Settings } from "../lib/settings";
import { useDevicePresence } from "../lib/useDevicePresence";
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

/** Copies the Device ID so it can be read out or sent to the person giving support. */
function CopyIdButton({ id }: { id: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      variant="secondary"
      onClick={() => {
        void navigator.clipboard
          .writeText(id)
          .then(() => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 2000);
          })
          .catch(() => setCopied(false));
      }}
    >
      <Icon name="copy" size={16} />
      {copied ? "Copied" : "Copy ID"}
    </Button>
  );
}

const PRESENCE_STATUS: Record<Presence, "ok" | "idle" | "warn"> = {
  online: "ok",
  offline: "idle",
  checking: "warn",
};

/** Saved (paired) PCs as tiles with their status, desktop background and a Connect button. */
function SavedDevices({ devices, onNavigate }: { devices: TrustedDevice[]; onNavigate: (p: PageId) => void }) {
  const [connect, setConnect] = useState<{ device: TrustedDevice; control: boolean } | null>(null);
  const hostIds = useMemo(() => devices.filter((d) => d.role === "host").map((d) => d.deviceId), [devices]);
  const presence = useDevicePresence(hostIds);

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
            <li key={d.deviceId} className="flex flex-col gap-2 rounded-xl border border-border bg-surface-2/40 p-3 transition-colors hover:border-accent">
              <DeviceThumb
                name={d.name}
                url={presence[d.deviceId]?.thumbUrl ?? null}
                offline={presence[d.deviceId]?.presence === "offline"}
              />
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <p className="truncate text-sm font-medium text-text">{d.name}</p>
                  <p className="font-mono text-xs text-muted">{d.deviceId}</p>
                </div>
                {d.role === "host" && (
                  <StatusPill
                    status={PRESENCE_STATUS[presence[d.deviceId]?.presence ?? "checking"]}
                    label={PRESENCE_LABEL[presence[d.deviceId]?.presence ?? "checking"]}
                  />
                )}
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
      <section className="relative overflow-hidden rounded-2xl border border-border bg-surface p-6">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute -right-16 -top-24 h-72 w-72 rounded-full bg-accent opacity-10 blur-3xl"
        />
        <div className="relative flex items-start justify-between gap-6">
          <div className="min-w-0">
            <p className="text-xs font-semibold uppercase tracking-wider text-muted">This device</p>
            <p className="mt-1 truncate text-xl font-semibold text-text">{name}</p>
            <p className="text-sm text-muted">{ROLE_LABEL[settings.role]}</p>
          </div>
          {hosting?.enabled ? (
            <StatusPill status="ok" label="Ready for connections" />
          ) : (
            <StatusPill status="warn" label="Starting..." />
          )}
        </div>
        <div className="relative mt-6 flex items-end justify-between gap-6">
          <div>
            <p className="text-xs font-medium text-muted">Device ID</p>
            <p className="mt-1 font-mono text-4xl font-semibold tracking-wider text-accent">
              {identity?.deviceId ?? "--- --- ---"}
            </p>
            {!identity && <p className="mt-1 text-xs text-muted">Available in the desktop app</p>}
          </div>
          {identity && <CopyIdButton id={identity.deviceId} />}
        </div>
        {identity && (
          <p className="relative mt-4 border-t border-border pt-3 text-xs text-muted">
            Fingerprint <span className="ml-2 font-mono text-text">{identity.fingerprint}</span>
          </p>
        )}
      </section>
      <div className="mt-4 grid grid-cols-2 gap-4">
        <Card title="Remote sessions">
          <div className="flex items-center justify-between gap-3">
            <p className="text-3xl font-semibold text-text">{activeSessions}</p>
            {activeSessions > 0 ? (
              <StatusPill status="ok" label={`${activeSessions} active`} />
            ) : (
              <StatusPill status="idle" label="Not connected" />
            )}
          </div>
          <p className="mt-2 text-sm text-muted">Up to 10 sessions can run at once. Each opens in its own tab.</p>
        </Card>
        <Card title="Paired devices">
          <div className="flex items-center justify-between gap-3">
            <p className="text-3xl font-semibold text-text">{devices.length}</p>
            <Button variant="secondary" onClick={() => onNavigate("devices")}>
              Manage devices
            </Button>
          </div>
          <p className="mt-2 text-sm text-muted">Pair, connect to and remove PCs on the Devices page.</p>
        </Card>
      </div>
      <SavedDevices devices={devices} onNavigate={onNavigate} />
    </>
  );
}
