import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { StatusPill } from "../components/StatusPill";
import { PageHeader, type PageId } from "../layout/AppShell";
import { useEffect, useState } from "react";
import type { Role, Settings } from "../lib/settings";
import { getDeviceIdentity, listTrusted, type DeviceIdentity } from "../lib/tauri";

const ROLE_LABEL: Record<Role, string> = {
  controller: "Controller (gives support)",
  host: "Host (receives support)",
  both: "Controller and host",
};

export function DashboardPage({ settings, onNavigate }: { settings: Settings; onNavigate: (p: PageId) => void }) {
  const name = settings.deviceDisplayName || "Not named yet";
  const [identity, setIdentity] = useState<DeviceIdentity | null>(null);
  const [paired, setPaired] = useState(0);
  useEffect(() => {
    getDeviceIdentity().then(setIdentity).catch(() => setIdentity(null));
    listTrusted().then((d) => setPaired(d.length)).catch(() => setPaired(0));
  }, []);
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
          <StatusPill status="idle" label="Not connected" />
          <p className="mt-3 text-sm text-muted">Remote sessions are not available in this version.</p>
        </Card>
        <Card title="Paired devices">
          <p className="text-lg font-semibold text-text">{paired}</p>
          <p className="mt-1 text-sm text-muted">Pair and manage PCs on the Devices page.</p>
        </Card>
      </div>
      <Card title="Get started" className="mt-4">
        <div className="flex gap-3">
          <Button onClick={() => onNavigate("settings")}>Name this device</Button>
          <Button variant="secondary" onClick={() => onNavigate("devices")}>View devices</Button>
        </div>
      </Card>
    </>
  );
}
