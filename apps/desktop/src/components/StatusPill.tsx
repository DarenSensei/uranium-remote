// Status is always shown as a coloured dot plus a text label, never colour alone.

export type Status = "ok" | "warn" | "danger" | "idle";

const DOT: Record<Status, string> = {
  ok: "bg-ok",
  warn: "bg-warn",
  danger: "bg-danger",
  idle: "bg-idle",
};

export function StatusPill({ status, label }: { status: Status; label: string }) {
  return (
    <span className="inline-flex items-center gap-2 rounded-full border border-border bg-surface-2 px-3 py-0.5 text-xs font-medium text-text">
      <span aria-hidden="true" className={`h-2 w-2 rounded-full ${DOT[status]}`} />
      {label}
    </span>
  );
}
