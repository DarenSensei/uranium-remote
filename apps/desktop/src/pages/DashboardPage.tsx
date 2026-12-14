import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { StatusPill } from "../components/StatusPill";
import { PageHeader, type PageId } from "../layout/AppShell";
import type { Role, Settings } from "../lib/settings";

const ROLE_LABEL: Record<Role, string> = {
  controller: "Controller (gives support)",
  host: "Host (receives support)",
  both: "Controller and host",
};

export function DashboardPage({ settings, onNavigate }: { settings: Settings; onNavigate: (p: PageId) => void }) {
  const name = settings.deviceDisplayName || "Not named yet";
  return (
    <>
      <PageHeader title="Dashboard" description="An overview of this computer and its remote-support status." />
      <div className="grid grid-cols-3 gap-4">
        <Card title="This device">
          <p className="text-lg font-semibold text-text">{name}</p>
          <p className="mt-1 text-sm text-muted">{ROLE_LABEL[settings.role]}</p>
        </Card>
        <Card title="Remote sessions">
          <StatusPill status="idle" label="Not connected" />
          <p className="mt-3 text-sm text-muted">Remote sessions are not available in this version.</p>
        </Card>
        <Card title="Paired devices">
          <p className="text-lg font-semibold text-text">0</p>
          <p className="mt-1 text-sm text-muted">Pairing is added in a later release.</p>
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
