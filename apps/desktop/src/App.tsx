import { useEffect, useState } from "react";
import { AppShell, type PageId } from "./layout/AppShell";
import { Button } from "./components/Button";
import { PairingDialog } from "./components/PairingDialog";
import { SessionRequestDialog } from "./components/SessionRequestDialog";
import { DashboardPage } from "./pages/DashboardPage";
import { DevicesPage } from "./pages/DevicesPage";
import { SessionsPage } from "./pages/SessionsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { ViewerPage } from "./pages/ViewerPage";
import { DEFAULT_SETTINGS, type Settings, type Theme } from "./lib/settings";
import { endSession, getAppInfo, getSettings, listSessions, onAppEvent, type SessionInfo } from "./lib/tauri";

function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
}

/** Shown on the supported PC for the whole session. */
function HostSessionBanner({ session }: { session: SessionInfo }) {
  return (
    <div role="status" className="mb-6 flex items-center justify-between gap-4 rounded-lg border border-warn bg-surface px-4 py-3">
      <p className="text-sm text-text">
        <span className="mr-2 inline-block h-2 w-2 rounded-full bg-warn" aria-hidden="true" />
        <strong>{session.peerName}</strong> is {session.control ? "viewing and controlling" : "viewing"} this PC.
      </p>
      <Button variant="danger" onClick={() => void endSession(session.id)}>
        End session
      </Button>
    </div>
  );
}

export default function App() {
  const [page, setPage] = useState<PageId>("dashboard");
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [version, setVersion] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [lastEnd, setLastEnd] = useState<string | null>(null);
  /** Which tab is shown: 0 = the app itself, otherwise a viewer session id. */
  const [tab, setTab] = useState(0);

  useEffect(() => {
    Promise.all([getSettings(), getAppInfo()])
      .then(([s, info]) => {
        setSettings(s);
        setVersion(info.version);
      })
      .catch((e) => setLoadError(e instanceof Error ? e.message : String(e)));
    listSessions().then(setSessions).catch(() => setSessions([]));
    const subs = [
      onAppEvent<SessionInfo>("session-started", (s) => {
        setLastEnd(null);
        setSessions((cur) => [...cur.filter((c) => c.id !== s.id), s]);
        if (s.role === "controller") setTab(s.id);
      }),
      onAppEvent<{ id: number; reason: string }>("session-ended", (p) => {
        setSessions((cur) => cur.filter((c) => c.id !== p.id));
        setTab((t) => (t === p.id ? 0 : t));
        setLastEnd(p.reason);
      }),
    ];
    return () => {
      subs.forEach((s) => s.then((un) => un()));
    };
  }, []);

  useEffect(() => applyTheme(settings.theme), [settings.theme]);

  const viewers = sessions.filter((s) => s.role === "controller");
  const hosted = sessions.filter((s) => s.role === "host");
  const shownTab = viewers.some((v) => v.id === tab) ? tab : 0;

  const shell = (
    <AppShell page={page} onNavigate={setPage} version={version}>
      {hosted.map((s) => (
        <HostSessionBanner key={s.id} session={s} />
      ))}
      {lastEnd && (
        <p role="status" className="mb-4 rounded-md border border-border px-4 py-2 text-sm text-muted">
          The session ended: {lastEnd}.{" "}
          <button type="button" className="underline" onClick={() => setLastEnd(null)}>
            Dismiss
          </button>
        </p>
      )}
      {loadError && (
        <p role="alert" className="mb-4 rounded-md border border-danger px-4 py-2 text-sm text-danger">
          Settings could not be loaded, so defaults are shown. {loadError}
        </p>
      )}
      {page === "dashboard" && <DashboardPage settings={settings} activeSessions={sessions.length} onNavigate={setPage} />}
      {page === "devices" && <DevicesPage />}
      {page === "sessions" && <SessionsPage />}
      {page === "settings" && <SettingsPage key={JSON.stringify(settings)} settings={settings} version={version} onSaved={setSettings} />}
      <PairingDialog />
      <SessionRequestDialog />
    </AppShell>
  );

  if (viewers.length === 0) return shell;

  return (
    <div className="flex h-full flex-col">
      <nav aria-label="Sessions" className="flex shrink-0 gap-1 border-b border-border bg-surface-2 px-2 pt-1">
        {[{ id: 0, label: "Uranium Remote" }, ...viewers.map((v) => ({ id: v.id, label: v.peerName }))].map((t) => (
          <button
            key={t.id}
            type="button"
            aria-current={shownTab === t.id ? "page" : undefined}
            onClick={() => setTab(t.id)}
            className={`rounded-t-md px-4 py-1.5 text-sm ${shownTab === t.id ? "bg-surface font-semibold text-text" : "text-muted hover:text-text"}`}
          >
            {t.label}
          </button>
        ))}
      </nav>
      <div className="min-h-0 flex-1">
        <div className={shownTab === 0 ? "h-full" : "hidden"}>{shell}</div>
        {viewers.map((v) => (
          <ViewerPage key={v.id} session={v} visible={shownTab === v.id} />
        ))}
      </div>
    </div>
  );
}
