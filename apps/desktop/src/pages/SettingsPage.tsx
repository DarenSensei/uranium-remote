import { useState, type FormEvent } from "react";
import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { TextField } from "../components/TextField";
import { PageHeader } from "../layout/AppShell";
import { MAX_DISPLAY_NAME_CHARS, validateDisplayName, type Role, type Settings, type Theme } from "../lib/settings";
import { inDesktopApp, saveSettings } from "../lib/tauri";

const ROLES: { value: Role; label: string; hint: string }[] = [
  { value: "controller", label: "Controller", hint: "This computer gives support to others." },
  { value: "host", label: "Host", hint: "This computer receives support." },
  { value: "both", label: "Both", hint: "This computer can do either." },
];

const THEMES: { value: Theme; label: string }[] = [
  { value: "system", label: "Match Windows" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

interface SettingsPageProps {
  settings: Settings;
  version: string;
  onSaved: (s: Settings) => void;
}

export function SettingsPage({ settings, version, onSaved }: SettingsPageProps) {
  const [draft, setDraft] = useState<Settings>(settings);
  const [nameError, setNameError] = useState<string | null>(null);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [saving, setSaving] = useState(false);

  const dirty = JSON.stringify(draft) !== JSON.stringify(settings);

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const err = validateDisplayName(draft.deviceDisplayName);
    setNameError(err);
    if (err) return;
    setSaving(true);
    setMessage(null);
    try {
      const saved = await saveSettings(draft);
      setDraft(saved);
      onSaved(saved);
      setMessage({ kind: "ok", text: "Settings saved." });
    } catch (error) {
      setMessage({ kind: "error", text: error instanceof Error ? error.message : String(error) });
    } finally {
      setSaving(false);
    }
  }

  return (
    <>
      <PageHeader title="Settings" description="Settings are stored only on this computer. No passwords or keys are kept here." />
      <form onSubmit={handleSubmit} className="flex flex-col gap-4">
        <Card title="Device">
          <TextField
            label="Device name"
            hint={`Shown to people you pair with. Up to ${MAX_DISPLAY_NAME_CHARS} characters.`}
            error={nameError}
            value={draft.deviceDisplayName}
            maxLength={MAX_DISPLAY_NAME_CHARS + 8}
            placeholder="For example, Workshop PC"
            onChange={(e) => {
              setDraft({ ...draft, deviceDisplayName: e.target.value });
              if (nameError) setNameError(null);
            }}
            onBlur={() => setNameError(validateDisplayName(draft.deviceDisplayName))}
            className="max-w-md"
          />
          <fieldset className="mt-5">
            <legend className="text-sm font-medium text-text">Role</legend>
            <div className="mt-2 flex flex-col gap-2">
              {ROLES.map((r) => (
                <label key={r.value} className="flex items-start gap-3 text-sm">
                  <input
                    type="radio"
                    name="role"
                    value={r.value}
                    checked={draft.role === r.value}
                    onChange={() => setDraft({ ...draft, role: r.value })}
                    className="mt-1 accent-[var(--ur-accent)]"
                  />
                  <span>
                    <span className="font-medium text-text">{r.label}</span>
                    <span className="block text-muted">{r.hint}</span>
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
        </Card>

        <Card title="Appearance">
          <fieldset>
            <legend className="sr-only">Theme</legend>
            <div className="inline-flex rounded-md border border-border p-1">
              {THEMES.map((t) => (
                <label
                  key={t.value}
                  className={`cursor-pointer rounded px-3 py-1.5 text-sm font-medium has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-focus ${
                    draft.theme === t.value ? "bg-accent-soft text-text" : "text-muted hover:text-text"
                  }`}
                >
                  <input
                    type="radio"
                    name="theme"
                    value={t.value}
                    checked={draft.theme === t.value}
                    onChange={() => setDraft({ ...draft, theme: t.value })}
                    className="sr-only"
                  />
                  {t.label}
                </label>
              ))}
            </div>
          </fieldset>
        </Card>

        <div className="flex items-center gap-4">
          <Button type="submit" disabled={!dirty || saving || !inDesktopApp}>
            {saving ? "Saving..." : "Save settings"}
          </Button>
          {!inDesktopApp && <span className="text-sm text-muted">Saving works in the desktop app only.</span>}
          {message && (
            <span role="status" className={`text-sm ${message.kind === "ok" ? "text-ok" : "text-danger"}`}>
              {message.text}
            </span>
          )}
        </div>
      </form>

      <Card title="About" className="mt-8">
        <p className="text-sm text-text">Uranium Remote {version}</p>
        <p className="mt-1 text-sm text-muted">Private Windows remote support. Remote sessions are not enabled in this version.</p>
      </Card>
    </>
  );
}
