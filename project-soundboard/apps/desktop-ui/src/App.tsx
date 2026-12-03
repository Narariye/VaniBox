import { useEffect, useState } from "react";
import { Icons } from "./components/Icons";
import { OnboardingWizard } from "./components/OnboardingWizard";
import { ThemeWheelSwitcher } from "./components/ThemeWheelSwitcher";
import { api } from "./lib/api";
import { useT } from "./lib/i18n";
import { formatKeyEvent } from "./lib/shortcut";
import { useThemeStore } from "./lib/theme";
import { ROUTES, useHashRoute } from "./routes";
import type { HotkeyBinding } from "./types";

export function App() {
  const current = useHashRoute();
  const { style } = useThemeStore();
  const t = useT();
  const [panicMuted, setPanicMuted] = useState(false);
  const [engineRunning, setEngineRunning] = useState(false);
  const [p50Ms, setP50Ms] = useState<number>(0);
  const [onboardingOpen, setOnboardingOpen] = useState<boolean>(
    () => localStorage.getItem("ps_onboarding_done") !== "1",
  );

  useEffect(() => {
    const handlePointerDown = (e: PointerEvent) => {
      if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

      const dot = document.createElement("span");
      dot.className = "ps-ripple-dot";
      dot.style.left = `${e.clientX}px`;
      dot.style.top = `${e.clientY}px`;
      document.body.appendChild(dot);
      window.setTimeout(() => dot.remove(), 420);
    };
    window.addEventListener("pointerdown", handlePointerDown, { passive: true });
    return () => window.removeEventListener("pointerdown", handlePointerDown);
  }, []);

  useEffect(() => {
    let alive = true;
    const poll = () => {
      void api.voice
        .metrics()
        .then((m) => {
          if (!alive) return;
          setEngineRunning(m.running);
          setP50Ms(m.p50_ms);
        })
        .catch(() => {});
      void api.routing
        .get()
        .then((r) => {
          if (alive) setPanicMuted(r.panic_mute);
        })
        .catch(() => {});
    };
    poll();
    const id = window.setInterval(poll, 1000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, []);

  // Global in-app shortcut listener across ALL pages (deduplicated with Windows LL hook in Rust).
  useEffect(() => {
    let bindings: HotkeyBinding[] = [];
    const reloadBindings = () => {
      void api.hotkeys
        .list()
        .then((list) => {
          bindings = list.filter((b) => b.enabled);
        })
        .catch(() => {});
    };
    reloadBindings();
    window.addEventListener("vanibox-hotkeys-changed", reloadBindings);

    const isEditable = (target: EventTarget | null) => {
      if (!(target instanceof HTMLElement)) return false;
      const tag = target.tagName;
      return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable;
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.repeat) return;
      if (document.body.dataset.capturingHotkey === "1") return;
      if (isEditable(e.target)) return;
      const combo = formatKeyEvent(e);
      if (!combo) return;
      const match = bindings.find((b) => b.shortcut.toLowerCase() === combo.toLowerCase());
      if (!match) return;
      e.preventDefault();
      void api.hotkeys.trigger(match.action_id, true);
    };

    const onKeyUp = (e: KeyboardEvent) => {
      if (document.body.dataset.capturingHotkey === "1") return;
      if (isEditable(e.target)) return;
      const combo = formatKeyEvent(e);
      if (!combo) return;
      const match = bindings.find(
        (b) => b.trigger_mode === "hold" && b.shortcut.toLowerCase() === combo.toLowerCase(),
      );
      if (!match) return;
      void api.hotkeys.trigger(match.action_id, false);
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("vanibox-hotkeys-changed", reloadBindings);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, []);

  const togglePanicMute = () => {
    const next = !panicMuted;
    setPanicMuted(next);
    void api.routing.setPanicMute(next);
  };

  return (
    <div className="min-h-screen flex p-4 gap-4 text-app-text">
      {/* Left Navigation Rail */}
      <aside className="ui-rail w-64 shrink-0 flex flex-col justify-between p-4 sticky top-4 h-[calc(100vh-2rem)]">
        <div className="flex flex-col gap-5 overflow-y-auto">
          <div className="flex items-center gap-3 px-1 pt-0.5">
            <div
              className="w-10 h-10 rounded-xl flex items-center justify-center shrink-0 ui-btn overflow-hidden p-1.5"
              style={{ backgroundColor: "var(--app-panel)" }}
            >
              <img
                src="/vanibox-logo.png"
                alt="VaniBox"
                className="w-full h-full object-contain"
              />
            </div>
            <div className="min-w-0">
              <div className="font-display font-bold text-sm truncate">VaniBox</div>
              <div className="font-mono text-xs text-app-dim">WASAPI · 48 kHz</div>
            </div>
          </div>

          <nav aria-label="Primary Navigation" className="flex flex-col gap-1">
            {ROUTES.map((r) => {
              const active = r.path === current.path;
              const Icon = r.icon;
              return (
                <a
                  key={r.path}
                  href={`#/${r.path}`}
                  aria-current={active ? "page" : undefined}
                  className="flex items-center gap-3 px-3 py-2 rounded-xl text-sm transition-colors duration-100"
                  style={
                    active
                      ? {
                          backgroundColor:
                            style === "cartoon" ? "var(--app-accent)" : "var(--app-tile-active)",
                          color: style === "cartoon" ? "var(--app-accent-fg)" : "var(--app-accent)",
                          border: "var(--app-border-w) solid var(--app-border)",
                          boxShadow: "var(--app-shadow-sm)",
                          fontWeight: 700,
                        }
                      : {
                          color: "var(--app-muted)",
                          border: "var(--app-border-w) solid transparent",
                          fontWeight: 600,
                        }
                  }
                >
                  <Icon className="w-4 h-4" />
                  <span>
                    {r.path === "settings"
                      ? t("nav_settings")
                      : r.path === "diagnostics"
                        ? t("nav_diagnostics")
                        : r.label}
                  </span>
                </a>
              );
            })}
          </nav>
        </div>

        {/* Sidebar Footer: Compact Theme Wheel Switcher & Live Telemetry */}
        <div className="flex flex-col gap-2.5 pt-3">
          <ThemeWheelSwitcher />

          {/* Virtual Mic Telemetry Card */}
          <div className="ui-card p-3 flex flex-col gap-1.5">
            <div className="flex items-center justify-between">
              <span className="text-xs font-semibold text-app-dim">Virtual Mic</span>
              <span
                className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-xs font-bold font-mono"
                style={{
                  backgroundColor: engineRunning ? "var(--app-tile-active)" : "var(--app-panel)",
                  color: engineRunning ? "var(--app-accent)" : "var(--app-dim)",
                  border: "1px solid var(--app-border)",
                }}
              >
                <span
                  className="w-1.5 h-1.5 rounded-full"
                  style={{
                    backgroundColor: engineRunning ? "var(--app-accent)" : "var(--app-dim)",
                  }}
                />
                {engineRunning ? "Live" : "Idle"}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-xs text-app-dim">Latency (p50)</span>
              <span className="font-mono text-xs tabular-nums">
                {engineRunning ? `${p50Ms.toFixed(1)} ms` : "— ms"}
              </span>
            </div>
          </div>

          <button
            type="button"
            onClick={() => setOnboardingOpen(true)}
            className="ui-btn ui-card w-full py-2 px-3 text-xs font-semibold text-app-muted flex items-center justify-center gap-1.5"
          >
            <Icons.ShieldCheck className="w-3.5 h-3.5 text-app-accent" />
            <span>{t("setup_tutorial")}</span>
          </button>
        </div>
      </aside>

      <OnboardingWizard
        open={onboardingOpen}
        onClose={() => setOnboardingOpen(false)}
      />

      {/* Main Workspace Column */}
      <div className="flex-1 min-w-0 flex flex-col gap-4">
        {/* Emergency Top Bar */}
        <header className="ui-surface px-6 py-3.5 flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <h1 className="font-display font-bold text-2xl">{current.label}</h1>
            <span className="ui-card font-mono text-xs px-3 py-1 text-app-muted">
              Local-First · 48 kHz float32
            </span>
          </div>

          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={() => setOnboardingOpen(true)}
              className="ui-btn ui-card inline-flex items-center gap-1.5 px-3 py-2 text-xs font-semibold text-app-muted"
              title="Reopen setup tutorial"
            >
              <Icons.ShieldCheck className="w-3.5 h-3.5 text-app-accent" />
              <span>{t("tutorial_btn")}</span>
            </button>

            <button
              type="button"
              onClick={() => void api.sounds.stopAll()}
              className="ui-btn ui-card inline-flex items-center gap-2 px-4 py-2 text-sm font-semibold"
            >
              <Icons.StopCircle className="w-4 h-4 text-app-warning" />
              <span>{t("stop_all")}</span>
              <kbd className="font-mono text-xs text-app-dim ml-1">F12</kbd>
            </button>

            <button
              type="button"
              onClick={togglePanicMute}
              className="ui-btn inline-flex items-center gap-2 px-4 py-2 text-sm font-bold"
              style={{
                backgroundColor: "var(--app-danger)",
                color: "var(--app-danger-fg)",
              }}
            >
              <Icons.VolumeOff className="w-4 h-4" />
              <span>{panicMuted ? t("panic_muted") : t("panic_mute")}</span>
            </button>
          </div>
        </header>

        {/* Active Page Content */}
        <main className="ui-surface flex-1 p-6">{current.element}</main>
      </div>
    </div>
  );
}
