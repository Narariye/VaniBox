import { useCallback, useEffect, useMemo, useState } from "react";
import { Icons } from "../../components/Icons";
import { api, errorMessage } from "../../lib/api";
import { formatKeyEvent } from "../../lib/shortcut";
import type { HotkeyBinding, SoundItem } from "../../types";

export function HotkeysPage() {
  const [bindings, setBindings] = useState<HotkeyBinding[]>([]);
  const [sounds, setSounds] = useState<SoundItem[]>([]);
  const [quickDeck, setQuickDeck] = useState<(string | null)[]>(Array(10).fill(null));
  const [actionId, setActionId] = useState("stop_all");
  const [shortcut, setShortcut] = useState("");
  const [triggerMode, setTriggerMode] = useState("press");
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [hk, lib, deck] = await Promise.all([
        api.hotkeys.list(),
        api.sounds.listLibrary(),
        api.sounds.getQuickDeck(),
      ]);
      setBindings(hk);
      setSounds(lib);
      setQuickDeck(deck);
    } catch (e) {
      setError(errorMessage(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const soundMap = useMemo(() => {
    const map = new Map<string, SoundItem>();
    for (const s of sounds) map.set(s.id, s);
    return map;
  }, [sounds]);

  const describeAction = (id: string): string => {
    if (id === "stop_all") return "Stop All Sounds";
    if (id === "panic_mute") return "Panic Mute";
    if (id.startsWith("slot:")) {
      const idx = Number.parseInt(id.slice(5), 10);
      if (Number.isFinite(idx) && idx >= 0 && idx < 10) {
        const sid = quickDeck[idx];
        const soundName = sid ? soundMap.get(sid)?.name : undefined;
        return soundName ? `Quick Slot #${idx + 1} (${soundName})` : `Quick Slot #${idx + 1} (Empty)`;
      }
    }
    if (id.startsWith("sound:")) {
      const sid = id.slice(6);
      const soundName = soundMap.get(sid)?.name;
      return soundName ? `Sound: ${soundName}` : id;
    }
    return id;
  };

  const handleRegister = async () => {
    if (!actionId.trim() || !shortcut.trim()) return;
    setError(null);
    try {
      await api.hotkeys.register(actionId.trim(), shortcut.trim(), triggerMode);
      setShortcut("");
      await load();
      window.dispatchEvent(new Event("vanibox-hotkeys-changed"));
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
            Choose a Quick Slot, sound, or global action, then press any key combination (F1–F24, Numpad0–9, Ctrl+Shift+M, etc.).
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-3">
          <select
            value={actionId}
            onChange={(e) => setActionId(e.target.value)}
            className="ui-input px-3 py-2 text-sm min-w-[240px] flex-1 font-semibold"
          >
            <optgroup label="Global Controls">
              <option value="stop_all">Stop All Sounds (stop_all)</option>
              <option value="panic_mute">Panic Mute (panic_mute)</option>
            </optgroup>
            <optgroup label="Quick Deck (10 Slots)">
              {Array.from({ length: 10 }, (_, idx) => {
                const sid = quickDeck[idx];
                const name = sid ? soundMap.get(sid)?.name : null;
                return (
                  <option key={`slot:${idx}`} value={`slot:${idx}`}>
                    Quick Slot #{idx + 1} {name ? `— ${name}` : "(Empty)"}
                  </option>
                );
              })}
            </optgroup>
            {sounds.length > 0 && (
              <optgroup label="Library Sounds">
                {sounds.map((s) => (
                  <option key={`sound:${s.id}`} value={`sound:${s.id}`}>
                    Sound: {s.name}
                  </option>
                ))}
              </optgroup>
            )}
          </select>
          <input
            value={shortcut}
            readOnly
            onFocus={() => {
              document.body.dataset.capturingHotkey = "1";
            }}
            onBlur={() => {
              delete document.body.dataset.capturingHotkey;
            }}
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
                <span className="font-bold text-sm">{describeAction(b.action_id)}</span>
                <span className="text-xs text-app-dim font-mono">
                  {b.action_id} · Mode: {b.trigger_mode}
                </span>
              </div>
              <div className="flex items-center gap-3">
                <kbd
                  className="px-3 py-1 rounded-md font-mono text-xs font-bold"
                  style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
                >
                  {b.shortcut}
                </kbd>
                <button
                  type="button"
                  onClick={() =>
                    void api.hotkeys.unregister(b.action_id).then(async () => {
                      await load();
                      window.dispatchEvent(new Event("vanibox-hotkeys-changed"));
                    })
                  }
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
