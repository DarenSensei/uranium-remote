import { useEffect, useState } from "react";
import { AppShell, type PageId } from "./layout/AppShell";
import { PairingDialog } from "./components/PairingDialog";
import { DashboardPage } from "./pages/DashboardPage";
import { DevicesPage } from "./pages/DevicesPage";
import { SessionsPage } from "./pages/SessionsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { DEFAULT_SETTINGS, type Settings, type Theme } from "./lib/settings";
import { getAppInfo, getSettings } from "./lib/tauri";

function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
}

export default function App() {
  const [page, setPage] = useState<PageId>("dashboard");
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [version, setVersion] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    Promise.all([getSettings(), getAppInfo()])
      .then(([s, info]) => {
        setSettings(s);
        setVersion(info.version);
      })
      .catch((e) => setLoadError(e instanceof Error ? e.message : String(e)));
  }, []);

  useEffect(() => applyTheme(settings.theme), [settings.theme]);

  return (
    <AppShell page={page} onNavigate={setPage} version={version}>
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
    </AppShell>
  );
}
