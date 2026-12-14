import type { ReactNode } from "react";
import { UraniumMark } from "../components/UraniumMark";

export type PageId = "dashboard" | "devices" | "sessions" | "settings";

const NAV: { id: PageId; label: string }[] = [
  { id: "dashboard", label: "Dashboard" },
  { id: "devices", label: "Devices" },
  { id: "sessions", label: "Sessions" },
  { id: "settings", label: "Settings" },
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
      <aside className="flex w-56 shrink-0 flex-col border-r border-border bg-surface">
        <div className="flex items-center gap-3 px-5 py-5">
          <UraniumMark />
          <span className="text-base font-semibold tracking-tight text-text">Uranium Remote</span>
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
                className={`rounded-md px-3 py-2 text-left text-sm font-medium transition-colors ${
                  active ? "bg-accent-soft text-text" : "text-muted hover:bg-surface-2 hover:text-text"
                }`}
              >
                {item.label}
              </button>
            );
          })}
        </nav>
        <p className="px-5 py-4 text-xs text-muted">Version {version}</p>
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
      <h1 className="text-2xl font-semibold tracking-tight text-text">{title}</h1>
      <p className="mt-1 text-sm text-muted">{description}</p>
    </header>
  );
}
