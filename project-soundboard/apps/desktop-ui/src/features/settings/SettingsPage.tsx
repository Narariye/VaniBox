import { useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import { useLangStore, useT, type AppLang } from "../../lib/i18n";
import {
  useThemeStore,
  type ColorMode,
  type UiStyle,
} from "../../lib/theme";
import { Icons } from "../../components/Icons";
import type { BackupEntry } from "../../types";

const STYLES: { id: UiStyle; label: string; desc: string }[] = [
  {
    id: "signal",
    label: "Studio Signal",
    desc: "Precision audio console with crisp 1px borders and monospace readouts.",
  },
  {
    id: "glass",
    label: "Frosted Aurora Glass",
    desc: "Translucent glassmorphic panels layered over subtle aurora highlights.",
  },
  {
    id: "cartoon",
    label: "Tactile Cartoon Arcade",
    desc: "Bold 2px ink outlines with tactile 3D arcade button depth.",
  },
];

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function SettingsPage() {
  const { style, mode, setStyle, setMode } = useThemeStore();
  const { lang, setLang } = useLangStore();
  const t = useT();
  const [storageInfo, setStorageInfo] = useState<Record<string, unknown> | null>(
    null,
  );
  const [history, setHistory] = useState<BackupEntry[]>([]);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [msg, setMsg] = useState<string | null>(null);

  async function refresh() {
    try {
      const [info, hist] = await Promise.all([
        api.backup.storageInfo(),
        api.backup.history(),
      ]);
      setStorageInfo(info as unknown as Record<string, unknown>);
      setHistory(hist);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function handleCreateBackup() {
    setBusy(true);
    try {
      const entry = await api.backup.create(null);
      setMsg(`Backup created: ${entry.archive_path}`);
      await refresh();
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function handleRestore(path: string) {
    setBusy(true);
    try {
      await api.backup.restore(path);
      setMsg(`Restored backup from ${path}`);
      await refresh();
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2.5">
          <Icons.Settings className="w-6 h-6 text-[var(--accent)]" />
          {t("settings_title")}
        </h1>
        <p className="text-sm text-[var(--text-muted)] mt-1">
          {t("settings_sub")}
        </p>
      </div>

      {err && (
        <div className="ui-card p-3 border-[var(--danger)] text-[var(--danger)] text-sm">
          {err}
        </div>
      )}
      {msg && (
        <div className="ui-card p-3 border-[var(--success)] text-[var(--success)] text-sm flex items-center justify-between">
          <span className="truncate">{msg}</span>
          <button
            type="button"
            className="text-xs underline ml-3 shrink-0"
            onClick={() => setMsg(null)}
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Language Switcher */}
      <section className="ui-card p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold">{t("lang_title")}</h2>
          <p className="text-xs text-[var(--text-muted)]">
            {t("lang_sub")}
          </p>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          {([
            { id: "en" as AppLang, label: "English" },
            { id: "id" as AppLang, label: "Bahasa Indonesia" },
          ]).map((opt) => (
            <button
              key={opt.id}
              type="button"
              onClick={() => setLang(opt.id)}
              className={`ui-btn px-3.5 py-1.5 text-xs font-semibold ${
                lang === opt.id ? "ui-btn-primary" : ""
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </section>

      {/* Visual Theme & Mode */}
      <section className="ui-card p-5 space-y-4">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div>
            <h2 className="text-base font-semibold">{t("appearance_title")}</h2>
            <p className="text-xs text-[var(--text-muted)]">
              {t("appearance_sub")}
            </p>
          </div>
          <div className="flex items-center gap-2">
            {(["dark", "light"] as ColorMode[]).map((m) => (
              <button
                key={m}
                type="button"
                onClick={() => setMode(m)}
                className={`ui-btn px-3 py-1.5 text-xs flex items-center gap-1.5 ${
                  mode === m ? "ui-btn-primary" : ""
                }`}
              >
                {m === "dark" ? (
                  <Icons.Moon className="w-3.5 h-3.5" />
                ) : (
                  <Icons.Sun className="w-3.5 h-3.5" />
                )}
                {m === "dark" ? "Dark" : "Bright"}
              </button>
            ))}
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          {STYLES.map((s) => {
            const active = style === s.id;
            return (
              <button
                key={s.id}
                type="button"
                onClick={() => setStyle(s.id)}
                className={`text-left p-4 rounded-[var(--radius-md)] border transition-all ${
                  active
                    ? "border-[var(--accent)] bg-[var(--accent)]/10"
                    : "border-[var(--border)] bg-[var(--surface-2)] hover:border-[var(--text-muted)]"
                }`}
              >
                <div className="flex items-center justify-between">
                  <span className="font-semibold text-sm">{s.label}</span>
                  {active && (
                    <span className="text-[10px] font-mono uppercase px-1.5 py-0.5 rounded bg-[var(--accent)] text-white">
                      Active
                    </span>
                  )}
                </div>
                <p className="text-xs text-[var(--text-muted)] mt-1.5">
                  {s.desc}
                </p>
              </button>
            );
          })}
        </div>
      </section>

      {/* Storage & Backup Actions */}
      <section className="ui-card p-5 space-y-4">
        <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div>
            <h2 className="text-base font-semibold">Storage &amp; Snapshots</h2>
            <p className="text-xs text-[var(--text-muted)]">
              Create a full ZIP backup of your SQLite database and imported audio assets.
            </p>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => void handleCreateBackup()}
            className="ui-btn ui-btn-primary px-4 py-2 text-sm flex items-center gap-2 disabled:opacity-50"
          >
            <Icons.Upload className="w-4 h-4" />
            {busy ? "Working..." : "Create Backup"}
          </button>
        </div>

        {storageInfo && (
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            {Object.entries(storageInfo).map(([k, v]) => (
              <div
                key={k}
                className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)]"
              >
                <div className="text-[11px] font-mono uppercase text-[var(--text-muted)]">
                  {k.replace(/_/g, " ")}
                </div>
                <div className="text-sm font-mono font-semibold mt-1 truncate tabular-nums">
                  {typeof v === "number" && k.includes("bytes")
                    ? formatBytes(v)
                    : String(v ?? "-")}
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Backup History */}
      <section className="ui-card p-5 space-y-3">
        <h2 className="text-base font-semibold">Backup History</h2>
        {history.length === 0 ? (
          <p className="text-sm text-[var(--text-muted)]">
            No backups recorded yet.
          </p>
        ) : (
          <div className="space-y-2">
            {history.map((b) => (
              <div
                key={b.id}
                className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)] flex flex-col sm:flex-row sm:items-center justify-between gap-2"
              >
                <div className="min-w-0">
                  <div className="text-sm font-mono truncate">{b.archive_path}</div>
                  <div className="text-xs text-[var(--text-muted)] font-mono tabular-nums mt-0.5">
                    {b.created_at} &middot; {formatBytes(b.size_bytes)}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleRestore(b.archive_path)}
                  className="ui-btn px-3 py-1.5 text-xs shrink-0 disabled:opacity-50"
                >
                  Restore
                </button>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
