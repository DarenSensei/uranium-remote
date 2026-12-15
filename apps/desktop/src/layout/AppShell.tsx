import type { ReactNode } from "react";
import { FlameMark } from "../components/FlameMark";
import { Icon, type IconName } from "../components/Icon";

export type PageId = "dashboard" | "devices" | "sessions" | "settings";

const NAV: { id: PageId; label: string; icon: IconName }[] = [
  { id: "dashboard", label: "Dashboard", icon: "dashboard" },
  { id: "devices", label: "Devices", icon: "devices" },
  { id: "sessions", label: "Sessions", icon: "sessions" },
  { id: "settings", label: "Settings", icon: "settings" },
];

interface AppShellProps {
  page: PageId;
  onNavigate: (page: PageId) => void;
  version: string;
  children: ReactNode;
}

export function AppShell({ page, onNavigate, version, children }: AppShellProps) {
  return (
    <div className="flex h-full min-w-[1024px]">
      <aside className="flex w-60 shrink-0 flex-col bg-sidebar text-sidebar-text">
        <div className="flex items-center gap-3 px-5 pb-6 pt-6">
          <FlameMark size={44} tile />
          <div className="leading-tight">
            <p className="text-[15px] font-bold tracking-[0.18em] text-sidebar-text">URANIUM</p>
            <p className="text-[11px] font-semibold uppercase tracking-[0.32em] text-sidebar-accent">Remote</p>
          </div>
        </div>
        <nav aria-label="Main" className="flex flex-1 flex-col gap-1 px-3">
          {NAV.map((item) => {
            const active = item.id === page;
            return (
              <button
                key={item.id}
                type="button"
                aria-current={active ? "page" : undefined}
                onClick={() => onNavigate(item.id)}
                className={`relative flex items-center gap-3 rounded-lg px-3 py-2.5 text-left text-sm font-medium transition-colors ${
                  active
                    ? "bg-sidebar-active text-sidebar-text"
                    : "text-sidebar-muted hover:bg-white/5 hover:text-sidebar-text"
                }`}
              >
                {active && (
                  <span aria-hidden="true" className="absolute -left-3 top-2 bottom-2 w-1 rounded-r bg-sidebar-accent" />
                )}
                <Icon name={item.icon} className={active ? "text-sidebar-accent" : ""} />
                {item.label}
              </button>
            );
          })}
        </nav>
        <div className="mx-3 mb-4 rounded-lg border border-white/10 px-3 py-3">
          <p className="flex items-center gap-2 text-xs font-medium text-sidebar-text">
            <Icon name="shield" size={16} className="text-sidebar-accent" />
            Private by design
          </p>
          <p className="mt-1 text-[11px] leading-4 text-sidebar-muted">
            A banner shows every session on the PC being supported. Nothing is recorded.
          </p>
        </div>
        <p className="px-5 pb-4 text-[11px] text-sidebar-muted">Version {version}</p>
      </aside>
      <main className="flex-1 overflow-y-auto">
        <div className="mx-auto max-w-5xl px-8 py-8">{children}</div>
      </main>
    </div>
  );
}

export function PageHeader({ title, description }: { title: string; description: string }) {
  return (
    <header className="mb-6">
      <h1 className="text-2xl font-bold tracking-tight text-text">{title}</h1>
      <p className="mt-1 text-sm text-muted">{description}</p>
    </header>
  );
}
