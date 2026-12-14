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
import { endSession, getAppInfo, getSessionStatus, getSettings, onAppEvent, type SessionInfo } from "./lib/tauri";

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
      <Button variant="danger" onClick={() => void endSession()}>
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
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [lastEnd, setLastEnd] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([getSettings(), getAppInfo()])
      .then(([s, info]) => {
        setSettings(s);
        setVersion(info.version);
      })
      .catch((e) => setLoadError(e instanceof Error ? e.message : String(e)));
    getSessionStatus().then(setSession).catch(() => setSession(null));
    const subs = [
      onAppEvent<SessionInfo>("session-started", (s) => {
        setLastEnd(null);
        setSession(s);
      }),
      onAppEvent<{ reason: string }>("session-ended", (p) => {
        setSession(null);
        setLastEnd(p.reason);
      }),
    ];
    return () => {
      subs.forEach((s) => s.then((un) => un()));
    };
  }, []);

  useEffect(() => applyTheme(settings.theme), [settings.theme]);

  if (session?.role === "controller") {
    return <ViewerPage session={session} />;
  }

  return (
    <AppShell page={page} onNavigate={setPage} version={version}>
      {session?.role === "host" && <HostSessionBanner session={session} />}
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
      {page === "dashboard" && <DashboardPage settings={settings} onNavigate={setPage} />}
      {page === "devices" && <DevicesPage />}
      {page === "sessions" && <SessionsPage />}
      {page === "settings" && <SettingsPage key={JSON.stringify(settings)} settings={settings} version={version} onSaved={setSettings} />}
      <PairingDialog />
      <SessionRequestDialog />
    </AppShell>
  );
}
