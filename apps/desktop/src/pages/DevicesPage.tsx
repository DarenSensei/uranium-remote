import { useCallback, useEffect, useState } from "react";
import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { EmptyState } from "../components/EmptyState";
import { StatusPill } from "../components/StatusPill";
import { TextField } from "../components/TextField";
import { PageHeader } from "../layout/AppShell";
import {
  discoverHosts,
  errorText,
  getHostingStatus,
  inDesktopApp,
  listTrusted,
  onAppEvent,
  pairWithHost,
  removeTrusted,
  setHosting,
  startSession,
  testConnection,
  type DiscoveredHost,
  type HostingStatus,
  type TrustedDevice,
} from "../lib/tauri";

type Notice = { kind: "ok" | "error"; text: string } | null;

function NoticeLine({ notice }: { notice: Notice }) {
  if (!notice) return null;
  return (
    <p role="status" className={`mt-3 text-sm ${notice.kind === "ok" ? "text-ok" : "text-danger"}`}>
      {notice.text}
    </p>
  );
}

function HostingCard() {
  const [status, setStatus] = useState<HostingStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice>(null);

  useEffect(() => {
    getHostingStatus().then(setStatus).catch(() => setStatus(null));
  }, []);

  const toggle = async () => {
    if (!status) return;
    setBusy(true);
    setNotice(null);
    try {
      setStatus(await setHosting(!status.enabled));
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const on = status?.enabled ?? false;
  return (
    <Card title="Accept connections on this PC">
      <div className="flex items-center justify-between gap-4">
        <div>
          <StatusPill status={on ? "ok" : "idle"} label={on ? "Accepting pairing requests" : "Off"} />
          <p className="mt-2 text-sm text-muted">
            {on
              ? `Other PCs on this network can find this one and ask to pair. Address: ${
                  status?.addresses.length ? status.addresses.map((a) => `${a}:${status.port}`).join(", ") : `port ${status?.port}`
                }.`
              : "Turn this on when someone needs to pair with this PC. Windows may ask you to allow Uranium Remote through the firewall."}
          </p>
          {on && status && !status.announced && (
            <p className="mt-1 text-xs text-warn">This PC could not announce itself on the network. Others can still pair by typing the address.</p>
          )}
        </div>
        <Button variant={on ? "secondary" : "primary"} onClick={toggle} disabled={busy || !inDesktopApp || !status}>
          {on ? "Stop accepting" : "Start accepting"}
        </Button>
      </div>
      <NoticeLine notice={notice} />
    </Card>
  );
}

function PairCard({ onPaired, trusted }: { onPaired: () => void; trusted: TrustedDevice[] }) {
  const [found, setFound] = useState<DiscoveredHost[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [address, setAddress] = useState("");
  const [pairing, setPairing] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice>(null);

  const search = async () => {
    setSearching(true);
    setNotice(null);
    try {
      setFound(await discoverHosts());
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setSearching(false);
    }
  };

  /** One step, like typing an ID and pressing Connect: pair first if needed, then ask for a session. */
  const pair = async (target: string) => {
    setPairing(target);
    setNotice(null);
    const digits = target.replace(/[\s-]/g, "");
    const known = trusted.find((d) => d.role === "host" && d.deviceId.replace(/\s/g, "") === digits);
    try {
      if (known) {
        setNotice({ kind: "ok", text: `Waiting for the person at ${known.name} to allow the session…` });
        await startSession(known.deviceId, true);
        setNotice(null);
        return;
      }
      const r = await pairWithHost(target);
      if (r.result === "paired") {
        onPaired();
        setNotice({ kind: "ok", text: `Paired with ${r.name}. Waiting for them to allow the session…` });
        await startSession(r.deviceId, true);
        setNotice(null);
      } else if (r.result === "rejected") {
        setNotice({ kind: "error", text: "The other PC did not approve the pairing." });
      } else {
        setNotice({ kind: "error", text: "Pairing was cancelled. Nothing was saved." });
      }
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setPairing(null);
    }
  };

  return (
    <Card title="Connect to another PC">
      <p className="text-sm text-muted">
        The other PC must have "Accept connections" turned on. The first time, both screens show a 6-digit code to
        compare; after that, the person there only needs to allow each session.
      </p>
      <div className="mt-4 flex items-center gap-3">
        <Button variant="secondary" onClick={search} disabled={searching || !inDesktopApp}>
          {searching ? "Searching…" : "Find PCs on this network"}
        </Button>
      </div>
      {found && (
        <ul className="mt-3 divide-y divide-border rounded-md border border-border">
          {found.length === 0 && <li className="px-4 py-3 text-sm text-muted">No PCs found. You can type the address instead.</li>}
          {found.map((h) => (
            <li key={h.deviceId} className="flex items-center justify-between px-4 py-3 text-sm">
              <span>
                <span className="font-medium text-text">{h.name}</span>{" "}
                <span className="text-muted">ID {h.deviceId} · {h.address}</span>
              </span>
              <Button onClick={() => pair(h.address)} disabled={pairing !== null}>
                {pairing === h.address ? "Connecting…" : "Connect"}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="mt-4 flex items-start gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (address.trim()) void pair(address.trim());
        }}
      >
        <TextField
          className="w-72"
          label="Or type its Device ID or IP address"
          hint="Shown on the other PC's Dashboard, for example 594 515 446"
          value={address}
          onChange={(e) => setAddress(e.target.value)}
          spellCheck={false}
        />
        <Button type="submit" disabled={!address.trim() || pairing !== null || !inDesktopApp} className="mt-6">
          {pairing === address.trim() ? "Connecting…" : "Connect"}
        </Button>
      </form>
      <NoticeLine notice={notice} />
    </Card>
  );
}

function TrustedList({ devices, onChanged }: { devices: TrustedDevice[]; onChanged: () => void }) {
  const [confirming, setConfirming] = useState<string | null>(null);
  const [checking, setChecking] = useState<string | null>(null);
  const [connecting, setConnecting] = useState<string | null>(null);

  const connect = async (d: TrustedDevice, control: boolean) => {
    setConnecting(d.deviceId);
    setNotice({ kind: "ok", text: `Waiting for the person at ${d.name} to allow the session…` });
    try {
      await startSession(d.deviceId, control);
      setNotice(null); // the viewer opens on its own
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setConnecting(null);
    }
  };
  const [notice, setNotice] = useState<Notice>(null);

  const remove = async (d: TrustedDevice) => {
    setNotice(null);
    try {
      await removeTrusted(d.deviceId);
      setNotice({ kind: "ok", text: `${d.name} was removed. It can no longer connect without pairing again.` });
      onChanged();
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setConfirming(null);
    }
  };

  const check = async (d: TrustedDevice) => {
    setChecking(d.deviceId);
    setNotice(null);
    try {
      await testConnection(d.deviceId);
      setNotice({ kind: "ok", text: `${d.name} accepted this PC without a new code.` });
    } catch (e) {
      setNotice({ kind: "error", text: errorText(e) });
    } finally {
      setChecking(null);
    }
  };

  if (devices.length === 0) {
    return (
      <EmptyState
        title="No devices paired yet"
        body="Pair with another PC above. Paired PCs appear here, and you can remove any of them at any time."
      />
    );
  }

  return (
    <Card title="Paired devices">
      <table className="w-full text-left text-sm">
        <thead className="text-muted">
          <tr>
            <th scope="col" className="py-2 pr-4 font-medium">Name</th>
            <th scope="col" className="py-2 pr-4 font-medium">Device ID</th>
            <th scope="col" className="py-2 pr-4 font-medium">Relationship</th>
            <th scope="col" className="py-2 pr-4 font-medium">Paired</th>
            <th scope="col" className="py-2 font-medium"><span className="sr-only">Actions</span></th>
          </tr>
        </thead>
        <tbody>
          {devices.map((d) => (
            <tr key={d.deviceId} className="border-t border-border align-middle">
              <td className="py-3 pr-4 text-text">{d.name}</td>
              <td className="py-3 pr-4 font-mono text-text">{d.deviceId}</td>
              <td className="py-3 pr-4 text-muted">{d.role === "host" ? "You can support it" : "It can ask to support this PC"}</td>
              <td className="py-3 pr-4 text-muted">{new Date(d.pairedAt * 1000).toLocaleDateString()}</td>
              <td className="py-3 text-right">
                {confirming === d.deviceId ? (
                  <span className="inline-flex items-center gap-2">
                    <span className="text-xs text-text">Remove {d.name}?</span>
                    <Button variant="danger" onClick={() => remove(d)}>Remove {d.name}</Button>
                    <Button variant="ghost" onClick={() => setConfirming(null)}>Keep</Button>
                  </span>
                ) : (
                  <span className="inline-flex gap-2">
                    {d.role === "host" && (
                      <>
                        <Button onClick={() => connect(d, true)} disabled={connecting !== null}>
                          {connecting === d.deviceId ? "Waiting…" : "Connect"}
                        </Button>
                        <Button variant="secondary" onClick={() => connect(d, false)} disabled={connecting !== null}>
                          View only
                        </Button>
                        <Button variant="ghost" onClick={() => check(d)} disabled={checking !== null}>
                          {checking === d.deviceId ? "Checking…" : "Check"}
                        </Button>
                      </>
                    )}
                    <Button variant="ghost" onClick={() => setConfirming(d.deviceId)}>Remove</Button>
                  </span>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <NoticeLine notice={notice} />
    </Card>
  );
}

export function DevicesPage() {
  const [devices, setDevices] = useState<TrustedDevice[]>([]);
  const refresh = useCallback(() => {
    listTrusted().then(setDevices).catch(() => setDevices([]));
  }, []);

  useEffect(() => {
    refresh();
    const sub = onAppEvent("trusted-changed", refresh);
    return () => {
      sub.then((un) => un());
    };
  }, [refresh]);

  return (
    <>
      <PageHeader title="Devices" description="Pair with other PCs and manage the ones you trust." />
      {!inDesktopApp && (
        <p className="mb-4 text-sm text-warn">Pairing works only in the desktop app. This browser preview shows the layout.</p>
      )}
      <div className="grid grid-cols-2 gap-4">
        <HostingCard />
        <PairCard onPaired={refresh} trusted={devices} />
      </div>
      <div className="mt-4">
        <TrustedList devices={devices} onChanged={refresh} />
      </div>
    </>
  );
}
