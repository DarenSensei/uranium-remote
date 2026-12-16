import { isPhone } from "../lib/platform";
import { useEffect, useState, type FormEvent } from "react";
import { Button } from "../components/Button";
import { Card } from "../components/Card";
import { StatusPill } from "../components/StatusPill";
import { TextField } from "../components/TextField";
import { PageHeader } from "../layout/AppShell";
import { MAX_DISPLAY_NAME_CHARS, validateDisplayName, type Role, type Settings, type Theme } from "../lib/settings";
import {
  accessPasswordStatus,
  errorText,
  getAutostart,
  inDesktopApp,
  internetStatus,
  onlineStatus,
  saveSettings,
  setInternet,
  setOnlineServers,
  type InternetStatus,
  type OnlineStatus,
  setAccessPassword,
  setAutostart,
} from "../lib/tauri";

type Note = { kind: "ok" | "error"; text: string } | null;

function NoteLine({ note }: { note: Note }) {
  if (!note) return null;
  return (
    <p role="status" className={`mt-3 text-sm ${note.kind === "ok" ? "text-ok" : "text-danger"}`}>
      {note.text}
    </p>
  );
}

/** Run at Windows sign-in. Saved straight away, separately from the form below. */
function StartupCard() {
  const [on, setOn] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);
  useEffect(() => {
    getAutostart().then(setOn).catch(() => setOn(false));
  }, []);
  const toggle = async (want: boolean) => {
    setBusy(true);
    setNote(null);
    try {
      setOn(await setAutostart(want));
    } catch (e) {
      setNote({ kind: "error", text: errorText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title="Startup">
      <label className="flex items-start gap-3 text-sm">
        <input
          type="checkbox"
          checked={on}
          disabled={busy || !inDesktopApp}
          onChange={(e) => void toggle(e.target.checked)}
          className="mt-1 accent-[var(--ur-accent)]"
        />
        <span>
          <span className="font-medium text-text">Run Uranium Remote when I sign in to Windows</span>
          <span className="block text-muted">
            It opens minimised in the taskbar and is ready for connections straight away, so paired PCs can reach
            this PC. You can also turn this off in Task Manager, Startup apps.
          </span>
        </span>
      </label>
      <NoteLine note={note} />
    </Card>
  );
}

/** Reaching PCs outside this network: built-in free online servers (ADR-008), and
 * optionally the owner's own connection server (ADR-007). */
function InternetCard() {
  const [online, setOnline] = useState<OnlineStatus | null>(null);
  const [status, setStatus] = useState<InternetStatus | null>(null);
  const [link, setLink] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<Note>(null);

  useEffect(() => {
    const tick = () => {
      internetStatus().then(setStatus).catch(() => setStatus(null));
      onlineStatus().then(setOnline).catch(() => setOnline(null));
    };
    tick();
    const t = window.setInterval(tick, 3000);
    return () => window.clearInterval(t);
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setNote(null);
    try {
      setStatus(await setInternet(link, code || null));
      setLink("");
      setCode("");
      setNote({ kind: "ok", text: link.trim() ? "Saved. Connecting to the server..." : "Your own server was removed." });
    } catch (err) {
      setNote({ kind: "error", text: errorText(err) });
    } finally {
      setBusy(false);
    }
  };
  const turnOff = async () => {
    setBusy(true);
    try {
      setStatus(await setInternet("", null));
      setNote({ kind: "ok", text: "Your own server was removed. The built-in online servers still work if they are on." });
    } catch (err) {
      setNote({ kind: "error", text: errorText(err) });
    } finally {
      setBusy(false);
    }
  };

  const toggleOnline = async (want: boolean) => {
    setBusy(true);
    setNote(null);
    try {
      setOnline(await setOnlineServers(want));
    } catch (err) {
      setNote({ kind: "error", text: errorText(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Internet">
      <label className="flex items-start gap-3 text-sm">
        <input
          type="checkbox"
          checked={online?.enabled ?? false}
          disabled={busy || !inDesktopApp}
          onChange={(e) => void toggleOnline(e.target.checked)}
          className="mt-1 accent-[var(--ur-accent)]"
        />
        <span>
          <span className="font-medium text-text">Connect over the Internet with the built-in online servers</span>
          <span className="block text-muted">
            No setup. Free public servers help the two PCs find each other; screens, mouse and keyboard go directly
            between them and stay end-to-end encrypted. Some strict networks block direct connections: for those,
            add your own server below.
          </span>
        </span>
      </label>
      <div className="mt-3 flex flex-wrap items-center gap-3">
        {!online?.enabled ? (
          <StatusPill status="idle" label="Built-in servers off" />
        ) : online.online ? (
          <StatusPill status="ok" label="Online" />
        ) : (
          <StatusPill status="warn" label="Connecting to the online servers..." />
        )}
        {status?.configured &&
          (status.online ? (
            <StatusPill status="ok" label={`Own server: ${status.server}`} />
          ) : (
            <StatusPill status="warn" label={`Connecting to ${status.server}...`} />
          ))}
      </div>
      {status?.configured && !status.online && status.error && <p className="mt-2 text-sm text-danger">{status.error}</p>}
      <details className="mt-4" open={status?.configured || undefined}>
        <summary className="cursor-pointer text-sm font-medium text-text">Your own connection server (optional)</summary>
      <p className="mt-2 text-sm text-muted">
        For networks where a direct connection is not possible, paste the server link and access code from your own
        Uranium Remote connection server. It adds a video relay. The server only introduces the two PCs.
      </p>
      <form onSubmit={save} className="mt-4 flex flex-wrap items-end gap-3">
        <TextField
          label="Server link"
          value={link}
          placeholder={status?.configured ? "Leave empty to keep the current server" : "uranium://HOST:47900#..."}
          onChange={(e) => setLink(e.target.value)}
          className="w-[28rem] max-w-full"
          spellCheck={false}
        />
        <TextField
          label="Access code"
          type="password"
          autoComplete="off"
          value={code}
          placeholder={status?.hasCode ? "Saved" : ""}
          onChange={(e) => setCode(e.target.value)}
          className="w-56"
        />
        <Button type="submit" disabled={busy || !inDesktopApp || !link.trim()}>
          Save
        </Button>
        {status?.configured && (
          <Button type="button" variant="secondary" onClick={() => void turnOff()} disabled={busy}>
            Turn off
          </Button>
        )}
      </form>
      </details>
      <NoteLine note={note} />
    </Card>
  );
}

/** Owner-set password that lets paired PCs connect without the Allow prompt. */
function AccessPasswordCard() {
  const [isSet, setIsSet] = useState(false);
  const [pw, setPw] = useState("");
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [note, setNote] = useState<Note>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    accessPasswordStatus().then(setIsSet).catch(() => setIsSet(false));
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setNote(null);
    if ([...pw].length < 8) return setError("Use at least 8 characters.");
    if (pw !== confirm) return setError("The two passwords do not match.");
    setError(null);
    setBusy(true);
    try {
      setIsSet(await setAccessPassword(pw));
      setPw("");
      setConfirm("");
      setNote({ kind: "ok", text: "Access password saved. PCs that enter it with this Device ID can pair and connect without you pressing Allow." });
    } catch (err) {
      setNote({ kind: "error", text: errorText(err) });
    } finally {
      setBusy(false);
    }
  };
  const remove = async () => {
    setBusy(true);
    setNote(null);
    try {
      setIsSet(await setAccessPassword(null));
      setNote({ kind: "ok", text: "Access password removed. Every session now needs you to press Allow." });
    } catch (err) {
      setNote({ kind: "error", text: errorText(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title="Access password">
      <p className="text-sm text-text">
        Status: <span className="font-medium">{isSet ? "Password set" : "Off (every session needs Allow)"}</span>
      </p>
      <p className="mt-1 text-sm text-muted">
        Only PCs already paired with this one can use the password. A banner still shows on this PC during every
        session, and each one is recorded in the activity log. The password is stored only as a protected hash.
      </p>
      <form onSubmit={save} className="mt-4 flex flex-wrap items-end gap-3">
        <TextField
          label={isSet ? "New password" : "Password"}
          type="password"
          autoComplete="new-password"
          value={pw}
          maxLength={128}
          onChange={(e) => {
            setPw(e.target.value);
            if (error) setError(null);
          }}
          error={error}
          className="w-64"
        />
        <TextField
          label="Confirm password"
          type="password"
          autoComplete="new-password"
          value={confirm}
          maxLength={128}
          onChange={(e) => setConfirm(e.target.value)}
          className="w-64"
        />
        <Button type="submit" disabled={busy || !pw || !inDesktopApp}>
          {isSet ? "Change password" : "Set password"}
        </Button>
        {isSet && (
          <Button type="button" variant="danger" onClick={() => void remove()} disabled={busy}>
            Remove password
          </Button>
        )}
      </form>
      <NoteLine note={note} />
    </Card>
  );
}

const ROLES: { value: Role; label: string; hint: string }[] = [
  { value: "controller", label: "Controller", hint: "This computer gives support to others." },
  { value: "host", label: "Host", hint: "This computer receives support." },
  { value: "both", label: "Both", hint: "This computer can do either." },
];

const THEMES: { value: Theme; label: string }[] = [
  { value: "system", label: isPhone ? "Match phone" : "Match Windows" },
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
      <PageHeader title="Settings" description="Settings are stored only on this device. Passwords and keys are kept only in protected storage." />
      <div className="mb-4 flex flex-col gap-4">
        {/* A phone only connects to PCs (ADR-009), so host-only settings are left out. */}
        {!isPhone && <AccessPasswordCard />}
        <InternetCard />
        {!isPhone && <StartupCard />}
      </div>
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
          <fieldset className={isPhone ? "hidden" : "mt-5"}>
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

        {!isPhone && <Card title="Privacy">
          <label className="flex items-start gap-3 text-sm">
            <input
              type="checkbox"
              checked={draft.shareWallpaper}
              onChange={(e) => setDraft({ ...draft, shareWallpaper: e.target.checked })}
              className="mt-1 accent-[var(--ur-accent)]"
            />
            <span>
              <span className="font-medium text-text">Show my desktop background to paired PCs</span>
              <span className="block text-muted">
                Paired PCs see a small picture of this PC's background image on their Dashboard. Never a screenshot.
              </span>
            </span>
          </label>
        </Card>}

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
        <p className="mt-1 text-sm text-muted">Private Windows remote support for your own PCs and customers.</p>
        {isPhone && <p className="mt-1 text-sm text-muted">This phone can connect to PCs. PCs cannot connect to this phone.</p>}
      </Card>
    </>
  );
}
