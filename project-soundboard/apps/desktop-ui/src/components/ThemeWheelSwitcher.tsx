import { useCallback, useEffect, useRef, useState } from "react";
import { useThemeStore, type UiStyle } from "../lib/theme";
import { Icons } from "./Icons";

const STYLE_OPTIONS: { id: UiStyle; label: string }[] = [
  { id: "signal", label: "Signal" },
  { id: "glass", label: "Glass" },
  { id: "cartoon", label: "Cartoon" },
];

export function ThemeWheelSwitcher() {
  const { style, mode, setStyle, setMode } = useThemeStore();
  const [hovered, setHovered] = useState(false);
  const [pinned, setPinned] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const leaveTimerRef = useRef<number | null>(null);

  const open = hovered || pinned;

  const activeIdx = STYLE_OPTIONS.findIndex((s) => s.id === style);
  const activeLabel = STYLE_OPTIONS[activeIdx]?.label ?? "Signal";

  const stepStyle = useCallback(
    (delta: number) => {
      const idx = STYLE_OPTIONS.findIndex((s) => s.id === style);
      const nextIdx =
        (idx + delta + STYLE_OPTIONS.length) % STYLE_OPTIONS.length;
      setStyle(STYLE_OPTIONS[nextIdx].id);
    },
    [style, setStyle],
  );

  useEffect(() => {
    const el = rootRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (e.deltaY === 0) return;
      e.preventDefault();
      stepStyle(e.deltaY > 0 ? 1 : -1);
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [stepStyle]);

  useEffect(() => {
    if (!pinned) return;
    const onDocDown = (e: PointerEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) {
        setPinned(false);
      }
    };
    window.addEventListener("pointerdown", onDocDown);
    return () => window.removeEventListener("pointerdown", onDocDown);
  }, [pinned]);

  const handleMouseEnter = () => {
    if (leaveTimerRef.current !== null) {
      window.clearTimeout(leaveTimerRef.current);
      leaveTimerRef.current = null;
    }
    setHovered(true);
  };

  const handleMouseLeave = () => {
    leaveTimerRef.current = window.setTimeout(() => {
      setHovered(false);
      leaveTimerRef.current = null;
    }, 180);
  };

  return (
    <div
      ref={rootRef}
      className="relative"
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
    >
      {/* Invisible pb-2 hover bridge prevents gap flicker when moving cursor up */}
      <div
        className={`absolute bottom-full left-0 right-0 pb-2 z-30 transition-all duration-200 ease-out origin-bottom ${
          open
            ? "opacity-100 translate-y-0 scale-100 pointer-events-auto"
            : "opacity-0 translate-y-2 scale-95 pointer-events-none"
        }`}
      >
        <div className="ui-surface p-2.5 flex flex-col gap-2">
          {/* Top Layer: Mode (Dark / Bright) */}
          <div
            className="grid grid-cols-2 gap-1 p-1 ui-card"
            role="group"
            aria-label="Color Mode"
          >
            <button
              type="button"
              onClick={() => setMode("dark")}
              className="flex items-center justify-center gap-1.5 py-1 px-2 rounded-lg text-xs font-semibold transition-colors"
              style={
                mode === "dark"
                  ? {
                      backgroundColor: "var(--app-accent)",
                      color: "var(--app-accent-fg)",
                    }
                  : { color: "var(--app-dim)" }
              }
            >
              <Icons.Moon className="w-3.5 h-3.5" />
              <span>Dark</span>
            </button>
            <button
              type="button"
              onClick={() => setMode("light")}
              className="flex items-center justify-center gap-1.5 py-1 px-2 rounded-lg text-xs font-semibold transition-colors"
              style={
                mode === "light"
                  ? {
                      backgroundColor: "var(--app-accent)",
                      color: "var(--app-accent-fg)",
                    }
                  : { color: "var(--app-dim)" }
              }
            >
              <Icons.Sun className="w-3.5 h-3.5" />
              <span>Bright</span>
            </button>
          </div>

          {/* Bottom Layer: Scrolling Style Wheel */}
          <div
            className="ui-card p-1.5 flex flex-col gap-1 select-none"
            role="listbox"
            aria-label="Theme Style Wheel"
          >
            <div className="flex items-center justify-between px-1.5 text-[10px] font-mono uppercase tracking-wider text-app-dim">
              <span>Theme Wheel</span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => stepStyle(-1)}
                  className="px-1 hover:text-[var(--app-text)]"
                  aria-label="Previous theme"
                >
                  &#9650;
                </button>
                <button
                  type="button"
                  onClick={() => stepStyle(1)}
                  className="px-1 hover:text-[var(--app-text)]"
                  aria-label="Next theme"
                >
                  &#9660;
                </button>
              </div>
            </div>

            <div className="flex flex-col gap-1">
              {STYLE_OPTIONS.map((opt) => {
                const active = opt.id === style;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    role="option"
                    aria-selected={active}
                    onClick={() => setStyle(opt.id)}
                    className="w-full py-1.5 px-2.5 rounded-lg text-xs font-bold flex items-center justify-between transition-all duration-150"
                    style={
                      active
                        ? {
                            backgroundColor: "var(--app-accent)",
                            color: "var(--app-accent-fg)",
                            transform: "scale(1)",
                          }
                        : {
                            color: "var(--app-dim)",
                            transform: "scale(0.95)",
                            opacity: 0.72,
                          }
                    }
                  >
                    <span>{opt.label}</span>
                    <span className="font-mono text-[10px]">
                      {active ? "ACTIVE" : ""}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      </div>

      {/* Compact Trigger Pill */}
      <button
        type="button"
        onClick={() => setPinned((p) => !p)}
        aria-expanded={open}
        title="Hover or scroll wheel to switch theme; click to pin open"
        className="ui-btn ui-card w-full px-3 py-2 flex items-center justify-between gap-2 text-xs font-semibold"
      >
        <span className="flex items-center gap-2 min-w-0">
          {mode === "dark" ? (
            <Icons.Moon className="w-3.5 h-3.5 text-app-accent shrink-0" />
          ) : (
            <Icons.Sun className="w-3.5 h-3.5 text-app-accent shrink-0" />
          )}
          <span className="truncate">
            {activeLabel} &middot; {mode === "dark" ? "Dark" : "Bright"}
          </span>
        </span>
        <span className="font-mono text-[10px] text-app-dim shrink-0">
          {pinned ? "PIN" : open ? "▲" : "▼"}
        </span>
      </button>
    </div>
  );
}
