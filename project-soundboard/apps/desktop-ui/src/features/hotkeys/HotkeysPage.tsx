import { useCallback, useEffect, useState } from "react";
import { Icons } from "../../components/Icons";
import { api, errorMessage } from "../../lib/api";
import type { HotkeyBinding } from "../../types";

function formatKeyEvent(e: React.KeyboardEvent<HTMLInputElement>): string | null {
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return null;
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.shiftKey) parts.push("Shift");
  if (e.altKey) parts.push("Alt");
  const key = e.key.length === 1 ? e.key.toUpperCase() : e.key.replace("Arrow", "");
  parts.push(key);
  return parts.join("+");
}

export function HotkeysPage() {
  const [bindings, setBindings] = useState<HotkeyBinding[]>([]);
  const [actionId, setActionId] = useState("stop_all");
  const [shortcut, setShortcut] = useState("");
  const [triggerMode, setTriggerMode] = useState("press");
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setBindings(await api.hotkeys.list());
    } catch (e) {
      setError(errorMessage(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleRegister = async () => {
    if (!actionId.trim() || !shortcut.trim()) return;
    setError(null);
    try {
      await api.hotkeys.register(actionId.trim(), shortcut.trim(), triggerMode);
      setShortcut("");
      await load();
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  return (
    <div className="flex flex-col gap-6">
      {/* Status Strip */}
      <section className="grid grid-cols-1 md:grid-cols-3 gap-4">
        <article className="ui-card p-4 flex items-center justify-between">
          <div>
            <div className="text-xs text-app-dim">Global Hook</div>
            <div className="font-bold text-sm">Pass-Through Active</div>
          </div>
          <span className="font-mono text-xs px-2.5 py-1 rounded-full ui-card text-app-accent">
            WH_KEYBOARD_LL
          </span>
        </article>
        <article className="ui-card p-4 flex items-center justify-between">
          <div>
            <div className="text-xs text-app-dim">Hold-to-Play</div>
            <div className="font-bold text-sm">Key-Down &amp; Key-Up</div>
          </div>
          <span className="font-mono text-xs px-2.5 py-1 rounded-full ui-card">Supported</span>
        </article>
        <article className="ui-card p-4 flex items-center justify-between">
          <div>
            <div className="text-xs text-app-dim">Registered Bindings</div>
            <div className="font-bold text-sm tabular-nums">{bindings.length} Active</div>
          </div>
          <Icons.Keyboard className="w-5 h-5 text-app-accent" />
        </article>
      </section>

      {/* Register Binding Form */}
      <section className="ui-card p-5 flex flex-col gap-4">
        <div>
          <h2 className="font-display font-bold text-base">Add / Update Binding</h2>
          <p className="text-xs text-app-dim">
            Click the shortcut box and press any key combination (e.g. F1, Ctrl+Shift+M, F12).
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          <input
            value={actionId}
            onChange={(e) => setActionId(e.target.value)}
            placeholder="action_id (stop_all, panic_mute, sound:<id>)"
            className="ui-input px-3 py-2 text-sm min-w-[240px] flex-1"
          />
          <input
            value={shortcut}
            readOnly
            onKeyDown={(e) => {
              e.preventDefault();
              const combo = formatKeyEvent(e);
              if (combo) setShortcut(combo);
            }}
            placeholder="Click & press keys..."
            className="ui-input px-3 py-2 text-sm font-mono min-w-[180px]"
          />
          <select
            value={triggerMode}
            onChange={(e) => setTriggerMode(e.target.value)}
            className="ui-input px-3 py-2 text-sm font-semibold"
          >
            <option value="press">Press (One-shot)</option>
            <option value="hold">Hold-to-Play</option>
            <option value="toggle">Toggle</option>
          </select>
          <button
            type="button"
            onClick={() => void handleRegister()}
            className="ui-btn inline-flex items-center gap-1.5 px-4 py-2 text-sm font-bold"
            style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
          >
            <Icons.Plus className="w-4 h-4" />
            <span>Register</span>
          </button>
        </div>

        {error && (
          <div
            className="px-3.5 py-2 rounded-lg text-xs font-bold"
            style={{ backgroundColor: "var(--app-danger)", color: "var(--app-danger-fg)" }}
          >
            {error}
          </div>
        )}

        <div className="flex flex-col gap-2">
          {bindings.map((b) => (
            <div
              key={b.action_id}
              className="ui-card px-4 py-3 flex items-center justify-between gap-4"
            >
              <div className="flex flex-col">
                <span className="font-bold text-sm font-mono">{b.action_id}</span>
                <span className="text-xs text-app-dim">Mode: {b.trigger_mode}</span>
              </div>
              <div className="flex items-center gap-3">
                <kbd className="ui-card px-3 py-1 font-mono text-xs font-bold text-app-accent">
                  {b.shortcut}
                </kbd>
                <button
                  type="button"
                  onClick={() => void api.hotkeys.unregister(b.action_id).then(load)}
                  className="ui-btn ui-card px-3 py-1 text-xs font-semibold hover:text-app-danger"
                >
                  Remove
                </button>
              </div>
            </div>
          ))}
          {bindings.length === 0 && (
            <p className="text-sm text-app-dim py-2">No hotkeys registered yet.</p>
          )}
        </div>
      </section>
    </div>
  );
}
