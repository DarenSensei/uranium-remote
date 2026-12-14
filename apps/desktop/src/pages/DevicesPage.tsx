import { EmptyState } from "../components/EmptyState";
import { StatusPill } from "../components/StatusPill";
import { PageHeader } from "../layout/AppShell";
import { SAMPLE_DEVICES, sampleDevicesEnabled } from "../lib/sampleDevices";

// `import.meta.env.DEV` is replaced with `false` in release builds, so this whole
// expression folds to false and the sample data is left out of the bundle.
const SHOW_SAMPLES = import.meta.env.DEV && sampleDevicesEnabled(import.meta.env);

export function DevicesPage() {
  const devices = SHOW_SAMPLES ? SAMPLE_DEVICES : [];
  return (
    <>
      <PageHeader title="Devices" description="Computers paired with this one appear here." />
      {devices.length === 0 ? (
        <EmptyState
          title="No devices paired yet"
          body="Secure pairing arrives in the next release. Once a computer is paired with this one, it will be listed here with its status."
        />
      ) : (
        <div className="rounded-lg border border-warn bg-surface">
          <p className="border-b border-border px-4 py-2 text-xs font-semibold text-warn">
            Sample data (development build only). These are not real devices.
          </p>
          <table className="w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th scope="col" className="px-4 py-2 font-medium">Name</th>
                <th scope="col" className="px-4 py-2 font-medium">Status</th>
                <th scope="col" className="px-4 py-2 font-medium">Last seen</th>
              </tr>
            </thead>
            <tbody>
              {devices.map((d) => (
                <tr key={d.id} className="border-t border-border">
                  <td className="px-4 py-3 text-text">{d.name}</td>
                  <td className="px-4 py-3">
                    <StatusPill status={d.status === "online" ? "ok" : "idle"} label={d.status === "online" ? "Online" : "Offline"} />
                  </td>
                  <td className="px-4 py-3 text-muted">{d.lastSeen}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}
