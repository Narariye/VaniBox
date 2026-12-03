import { useCallback, useEffect, useMemo, useState } from "react";
import { Icons } from "../../components/Icons";
import { api, errorMessage } from "../../lib/api";
import { formatKeyEvent } from "../../lib/shortcut";
import { useThemeStore } from "../../lib/theme";
import type { HotkeyBinding, PlaybackMode, SoundItem } from "../../types";
import { useBoards } from "./store";

function formatDuration(ms: number): string {
  const secs = Math.round(ms / 1000);
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}:${s.toString().padStart(2, "0")}`;
}

export function SoundboardsPage() {
  const { style } = useThemeStore();
  const isCartoon = style === "cartoon";
  const { boards, error: boardError, load: loadBoards, add: addBoard, remove: removeBoard } = useBoards();
  const [boardName, setBoardName] = useState("");
  const [selectedBoardId, setSelectedBoardId] = useState<string | null>(null);
  const [sounds, setSounds] = useState<SoundItem[]>([]);
  const [search, setSearch] = useState("");
  const [importPath, setImportPath] = useState("");
  const [masterVol, setMasterVol] = useState(1.0);
  const [playMode, setPlayMode] = useState<PlaybackMode>("one_shot");
  const [playingIds, setPlayingIds] = useState<Record<string, boolean>>({});
  const [librarySounds, setLibrarySounds] = useState<SoundItem[]>([]);
  const [quickSlots, setQuickSlots] = useState<(string | null)[]>(Array(10).fill(null));
  const [hotkeys, setHotkeys] = useState<HotkeyBinding[]>([]);
  const [capturingSlot, setCapturingSlot] = useState<number | null>(null);
  const [deckOpen, setDeckOpen] = useState(true);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  useEffect(() => {
    void loadBoards();
  }, [loadBoards]);

  useEffect(() => {
    if (!selectedBoardId && boards.length > 0) {
      setSelectedBoardId(boards[0].id);
    } else if (selectedBoardId && !boards.some((b) => b.id === selectedBoardId)) {
      setSelectedBoardId(boards[0]?.id ?? null);
    }
  }, [boards, selectedBoardId]);

  const loadSounds = useCallback(async () => {
    if (!selectedBoardId) {
      setSounds([]);
      return;
    }
    try {
      const items = await api.sounds.list(selectedBoardId, search);
      setSounds(items);
    } catch (e) {
      setStatusMsg(errorMessage(e));
    }
  }, [selectedBoardId, search]);

  useEffect(() => {
    void loadSounds();
  }, [loadSounds]);

  const loadDeckState = useCallback(async () => {
    try {
      const [lib, slots, hk] = await Promise.all([
        api.sounds.listLibrary(),
        api.sounds.getQuickDeck(),
        api.hotkeys.list(),
      ]);
      setLibrarySounds(lib);
      setQuickSlots(slots);
      setHotkeys(hk);
    } catch (e) {
      setStatusMsg(errorMessage(e));
    }
  }, []);

  useEffect(() => {
    void loadDeckState();
  }, [loadDeckState]);

  // Sinkronkan status playing dari mixer backend tiap 200 ms agar tombol otomatis
  // kembali ke ikon Play segera setelah audio selesai tanpa perlu klik Stop.
  useEffect(() => {
    let alive = true;
    const syncPlaying = () => {
      void api.sounds
        .playingIds()
        .then((ids) => {
          if (!alive) return;
          setPlayingIds((prev) => {
            const prevKeys = Object.keys(prev).filter((k) => prev[k]);
            if (prevKeys.length === ids.length && ids.every((id) => prev[id])) {
              return prev;
            }
            const next: Record<string, boolean> = {};
            for (const id of ids) next[id] = true;
            return next;
          });
        })
        .catch(() => {});
    };
    syncPlaying();
    const timer = window.setInterval(syncPlaying, 200);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);

  // Tangkap tombol keyboard saat user sedang me-record shortcut untuk salah satu slot Quick Deck.
  useEffect(() => {
    if (capturingSlot === null) {
      delete document.body.dataset.capturingHotkey;
      return;
    }
    document.body.dataset.capturingHotkey = "1";
    const slotIdx = capturingSlot;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape") {
        setCapturingSlot(null);
        return;
      }
      const combo = formatKeyEvent(e);
      if (!combo) return;
      setCapturingSlot(null);
      if (document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
      void api.hotkeys
        .register(`slot:${slotIdx}`, combo, "press")
        .then(async () => {
          setHotkeys(await api.hotkeys.list());
          window.dispatchEvent(new Event("vanibox-hotkeys-changed"));
          setStatusMsg(`Quick Slot #${slotIdx + 1} bound to ${combo}.`);
        })
        .catch((err) => setStatusMsg(errorMessage(err)));
    };
    const onBlur = () => setCapturingSlot(null);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("blur", onBlur);
    return () => {
      delete document.body.dataset.capturingHotkey;
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("blur", onBlur);
    };
  }, [capturingSlot]);

  const soundById = useMemo(() => {
    const map = new Map<string, SoundItem>();
    for (const s of librarySounds) map.set(s.id, s);
    for (const s of sounds) map.set(s.id, s);
    return map;
  }, [librarySounds, sounds]);

  const slotHotkeys = useMemo(() => {
    const map: Record<number, string> = {};
    for (const b of hotkeys) {
      if (b.enabled && b.action_id.startsWith("slot:")) {
        const idx = Number.parseInt(b.action_id.slice(5), 10);
        if (Number.isFinite(idx) && idx >= 0 && idx < 10) {
          map[idx] = b.shortcut;
        }
      }
    }
    return map;
  }, [hotkeys]);

  const soundSlotInfo = useMemo(() => {
    const map = new Map<string, { slotIdx: number; shortcut?: string }>();
    quickSlots.forEach((sid, idx) => {
      if (sid && !map.has(sid)) {
        map.set(sid, { slotIdx: idx, shortcut: slotHotkeys[idx] });
      }
    });
    return map;
  }, [quickSlots, slotHotkeys]);

  const triggerPlaySound = (soundId: string) => {
    const currentlyPlaying = !!playingIds[soundId];
    if (playMode === "loop" && currentlyPlaying) {
      setPlayingIds((p) => ({ ...p, [soundId]: false }));
      void api.sounds.stop(soundId);
      return;
    }
    if (playMode === "toggle" && currentlyPlaying) {
      setPlayingIds((p) => ({ ...p, [soundId]: false }));
    } else {
      setPlayingIds((p) => ({ ...p, [soundId]: true }));
    }
    void api.sounds.play(soundId, playMode).catch((e) => setStatusMsg(errorMessage(e)));
  };

  const updateQuickSlot = async (idx: number, soundId: string | null) => {
    const next = [...quickSlots];
    while (next.length < 10) next.push(null);
    next[idx] = soundId;
    setQuickSlots(next);
    try {
      const saved = await api.sounds.setQuickDeck(next);
      setQuickSlots(saved);
    } catch (e) {
      setStatusMsg(errorMessage(e));
    }
  };

  const pinToFirstEmptySlot = async (sound: SoundItem) => {
    const existing = quickSlots.indexOf(sound.id);
    if (existing >= 0) {
      setStatusMsg(`"${sound.name}" is already in Quick Slot #${existing + 1}.`);
      return;
    }
    const emptyIdx = quickSlots.findIndex((s) => !s);
    if (emptyIdx < 0) {
      setStatusMsg("Quick Deck is full (10/10 slots). Remove one slot first.");
      return;
    }
    await updateQuickSlot(emptyIdx, sound.id);
    setDeckOpen(true);
    setStatusMsg(`Pinned "${sound.name}" to Quick Slot #${emptyIdx + 1}.`);
  };

  const clearSlotHotkey = async (idx: number) => {
    try {
      await api.hotkeys.unregister(`slot:${idx}`);
      setHotkeys(await api.hotkeys.list());
      window.dispatchEvent(new Event("vanibox-hotkeys-changed"));
    } catch (e) {
      setStatusMsg(errorMessage(e));
    }
  };

  const handleImport = async () => {
    if (!selectedBoardId) return;
    let paths = importPath
      .split(/[\r\n;]+/)
      .map((s) => s.trim().replace(/^"|"$/g, ""))
      .filter(Boolean);

    if (paths.length === 0) {
      try {
        paths = await api.sounds.pickFiles();
      } catch (e) {
        setStatusMsg(errorMessage(e));
        return;
      }
    }
    if (paths.length === 0) return;

    try {
      const reports = await api.sounds.import(selectedBoardId, paths);
      const okCount = reports.filter((r) => r.status === "imported").length;
      const failCount = reports.length - okCount;
      setStatusMsg(
        failCount > 0
          ? `Imported ${okCount} sound(s), ${failCount} failed.`
          : `Imported ${okCount} sound(s).`,
      );
      setImportPath("");
      await Promise.all([loadSounds(), loadDeckState()]);
    } catch (e) {
      setStatusMsg(errorMessage(e));
    }
  };

  const handleMove = async (index: number, delta: -1 | 1) => {
    if (!selectedBoardId) return;
    const target = index + delta;
    if (target < 0 || target >= sounds.length) return;
    const next = [...sounds];
    const [moved] = next.splice(index, 1);
    next.splice(target, 0, moved);
    setSounds(next);
    try {
      await api.sounds.reorder(
        selectedBoardId,
        next.map((s) => s.id),
      );
    } catch (e) {
      setStatusMsg(errorMessage(e));
    }
  };

  return (
    <div className="flex flex-col gap-6">
      {/* Board Tabs & Add Board */}
      <section className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-wrap items-center gap-2" role="tablist" aria-label="Soundboards">
          {boards.map((b) => {
            const active = b.id === selectedBoardId;
            return (
              <div key={b.id} className="inline-flex items-center gap-1">
                <button
                  type="button"
                  role="tab"
                  aria-selected={active}
                  onClick={() => setSelectedBoardId(b.id)}
                  className="ui-btn px-4 py-2 text-sm font-bold"
                  style={
                    active
                      ? { backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }
                      : { backgroundColor: "var(--app-tile)", color: "var(--app-text)" }
                  }
                >
                  {b.name}
                </button>
                <button
                  type="button"
                  onClick={() => void removeBoard(b.id)}
                  title="Delete board"
                  className="ui-btn ui-card p-2 text-xs text-app-dim hover:text-app-danger"
                >
                  <Icons.Trash className="w-3.5 h-3.5" />
                </button>
              </div>
            );
          })}
          {boards.length === 0 && <span className="text-sm text-app-dim">No boards yet.</span>}
        </div>

        <div className="flex items-center gap-2">
          <input
            value={boardName}
            onChange={(e) => setBoardName(e.target.value)}
            placeholder="New board name..."
            className="ui-input px-3 py-2 text-sm w-44"
          />
          <button
            type="button"
            onClick={() => {
              if (!boardName.trim()) return;
              void addBoard(boardName);
              setBoardName("");
            }}
            className="ui-btn inline-flex items-center gap-1.5 px-3.5 py-2 text-sm font-bold"
            style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
          >
            <Icons.Plus className="w-4 h-4" />
            <span>Board</span>
          </button>
        </div>
      </section>

      {(boardError || statusMsg) && (
        <div className="ui-card px-4 py-2.5 text-sm font-medium text-app-muted">
          {boardError || statusMsg}
        </div>
      )}

      {/* Telemetry & Master Volume Strip */}
      <section className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-stretch">
        <div className="lg:col-span-5 ui-card p-4 flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div
              className="w-10 h-10 rounded-xl flex items-center justify-center shrink-0"
              style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
            >
              <Icons.Equalizer className="w-5 h-5" />
            </div>
            <div>
              <div className="text-sm font-bold">{sounds.length} Sounds on Board</div>
              <div className="font-mono text-xs text-app-dim">
                Hybrid: RAM &lt; 30s · Stream &ge; 30s
              </div>
            </div>
          </div>
          <select
            value={playMode}
            onChange={(e) => setPlayMode(e.target.value as PlaybackMode)}
            className="ui-input px-3 py-1.5 text-xs font-semibold"
          >
            <option value="one_shot">One-shot</option>
            <option value="toggle">Toggle</option>
            <option value="loop">Loop</option>
          </select>
        </div>

        <div className="lg:col-span-7 ui-card p-4 flex items-center justify-between gap-6">
          <div className="flex-1 flex flex-col gap-1.5">
            <div className="flex items-center justify-between">
              <span className="text-xs font-bold">Soundboard Master Volume</span>
              <span className="font-mono text-xs font-bold tabular-nums text-app-accent">
                {Math.round(masterVol * 100)}%
              </span>
            </div>
            <input
              type="range"
              min={0}
              max={1.5}
              step={0.05}
              value={masterVol}
              onChange={(e) => {
                const v = parseFloat(e.target.value);
                setMasterVol(v);
                void api.sounds.setMasterVolume(v);
              }}
              className="w-full h-2 rounded-full cursor-pointer"
            />
          </div>
          <button
            type="button"
            onClick={() => {
              setPlayingIds({});
              void api.sounds.stopAll();
            }}
            className="ui-btn ui-card px-4 py-2 text-xs font-bold inline-flex items-center gap-1.5"
          >
            <Icons.StopCircle className="w-4 h-4 text-app-warning" />
            <span>Stop All</span>
          </button>
        </div>
      </section>

      {/* Quick Deck Container (10 Customizable Shortcut Slots) */}
      <section className="ui-card p-4 flex flex-col gap-3">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <div className="flex items-center gap-2">
              <Icons.Keyboard className="w-4 h-4 text-app-accent shrink-0" />
              <h2 className="font-display font-bold text-sm">Quick Deck</h2>
              <span
                className="px-2 py-0.5 rounded-full font-mono text-[11px] font-bold"
                style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
              >
                {quickSlots.filter(Boolean).length}/10 Slots
              </span>
            </div>
            <p className="text-xs text-app-dim mt-0.5">
              Pin favorite sounds &amp; click <kbd className="font-mono font-semibold">+ Key</kbd> to set a global shortcut
            </p>
          </div>
          <button
            type="button"
            onClick={() => setDeckOpen((v) => !v)}
            className="ui-btn ui-card px-3 py-1 text-xs font-semibold shrink-0"
          >
            {deckOpen ? "Collapse" : "Expand"}
          </button>
        </div>

        {deckOpen && (
          <div className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-3">
            {Array.from({ length: 10 }, (_, idx) => {
              const sid = quickSlots[idx] ?? null;
              const sound = sid ? soundById.get(sid) : undefined;
              const shortcut = slotHotkeys[idx];
              const isCapturing = capturingSlot === idx;
              const isPlaying = !!(sound && playingIds[sound.id]);

              const keyStyle = isCapturing
                ? {
                    backgroundColor: "var(--app-warning)",
                    color: "#1E1B18",
                    borderColor: "var(--app-border)",
                  }
                : shortcut
                  ? isCartoon && sound
                    ? {
                        backgroundColor: "#1E1B18",
                        color: "#FFF8E7",
                        borderColor: "#1E1B18",
                      }
                    : {
                        backgroundColor: "var(--app-accent)",
                        color: "var(--app-accent-fg)",
                        borderColor: "transparent",
                      }
                  : {
                      backgroundColor: "transparent",
                      color: "inherit",
                      borderColor: "currentColor",
                      opacity: 0.72,
                      borderStyle: "dashed" as const,
                    };

              return (
                <div
                  key={idx}
                  className={
                    sound
                      ? `ui-card p-3 flex flex-col justify-between gap-2.5 min-h-[88px] toon-pad-${idx % 5}`
                      : "rounded-xl p-3 flex flex-col justify-between gap-2.5 min-h-[88px] border border-dashed transition-colors"
                  }
                  style={
                    sound
                      ? isPlaying
                        ? {
                            borderColor: isCartoon ? "#1E1B18" : "var(--app-accent)",
                            boxShadow: isCartoon
                              ? "0 0 0 3px var(--app-accent)"
                              : "0 0 0 2px var(--app-accent)",
                          }
                        : undefined
                      : {
                          backgroundColor: "var(--app-panel)",
                          borderColor: isCapturing ? "var(--app-warning)" : "var(--app-border)",
                        }
                  }
                >
                  <div className="flex items-center justify-between gap-1.5">
                    <span className="font-mono text-[11px] font-bold opacity-75">
                      #{idx + 1}
                    </span>

                    <div className="flex items-center gap-1 min-w-0">
                      <button
                        type="button"
                        onClick={() => setCapturingSlot(isCapturing ? null : idx)}
                        className="px-2 py-0.5 rounded-md text-[11px] font-mono font-bold truncate transition-transform hover:scale-105 active:scale-95 border"
                        style={keyStyle}
                        title={
                          isCapturing
                            ? "Press any key combo (Esc to cancel)"
                            : "Click to assign global keyboard shortcut"
                        }
                      >
                        {isCapturing ? "Press key..." : shortcut || "+ Key"}
                      </button>
                      {shortcut && !isCapturing && (
                        <button
                          type="button"
                          onClick={() => void clearSlotHotkey(idx)}
                          className="text-[11px] opacity-70 hover:opacity-100 px-0.5"
                          title="Clear shortcut"
                        >
                          ×
                        </button>
                      )}
                    </div>
                  </div>

                  {sound ? (
                    <div className="flex items-center justify-between gap-1.5">
                      <button
                        type="button"
                        onClick={() => triggerPlaySound(sound.id)}
                        className="flex-1 min-w-0 flex items-center gap-1.5 text-left hover:opacity-85"
                        title={`Play ${sound.name}`}
                      >
                        {isPlaying ? (
                          <Icons.Pause className="w-4 h-4 shrink-0" />
                        ) : (
                          <Icons.Play className="w-4 h-4 shrink-0" />
                        )}
                        <span className="text-xs font-bold truncate">{sound.name}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => void updateQuickSlot(idx, null)}
                        className="text-xs opacity-65 hover:opacity-100 px-1 shrink-0"
                        title="Empty this slot"
                      >
                        ×
                      </button>
                    </div>
                  ) : (
                    <select
                      value=""
                      onChange={(e) => {
                        if (e.target.value) void updateQuickSlot(idx, e.target.value);
                      }}
                      className="w-full bg-transparent text-xs font-semibold cursor-pointer outline-none truncate py-0.5 text-app-muted"
                    >
                      <option value="">+ Assign sound...</option>
                      {librarySounds.map((libItem) => (
                        <option key={libItem.id} value={libItem.id}>
                          {libItem.name}
                        </option>
                      ))}
                    </select>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Search & Import Bar */}
      {selectedBoardId && (
        <section className="flex flex-wrap items-center justify-between gap-3">
          <label className="relative flex items-center">
            <Icons.Search className="w-4 h-4 text-app-dim absolute left-3 pointer-events-none" />
            <input
              type="search"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search sounds..."
              className="ui-input w-64 pl-9 pr-3 py-2 text-sm"
            />
          </label>

          <div className="flex flex-wrap items-center gap-2 flex-1 justify-end">
            <input
              value={importPath}
              onChange={(e) => setImportPath(e.target.value)}
              placeholder="Paste path (optional) or click Import Audio to browse..."
              className="ui-input px-3 py-2 text-sm min-w-[280px] flex-1 max-w-md"
            />
            <button
              type="button"
              onClick={() => void handleImport()}
              className="ui-btn inline-flex items-center gap-2 px-4 py-2 text-sm font-bold"
              style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
            >
              <Icons.Upload className="w-4 h-4" />
              <span>Import Audio</span>
            </button>
          </div>
        </section>
      )}

      {/* Sound Pads Grid */}
      {selectedBoardId && (
        <section className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4 items-stretch">
          {sounds.map((s, idx) => {
            const isPlaying = !!playingIds[s.id];
            const deckInfo = soundSlotInfo.get(s.id);
            return (
              <div
                key={s.id}
                className={`ui-card p-4 flex flex-col justify-between gap-4 toon-pad-${idx % 5}`}
                style={
                  isPlaying
                    ? { borderColor: "var(--app-accent)", boxShadow: "0 0 0 1px var(--app-accent)" }
                    : undefined
                }
              >
                <div className="flex items-start justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => triggerPlaySound(s.id)}
                    className="inline-flex items-center gap-1.5 text-left font-bold text-sm hover:opacity-80"
                  >
                    {isPlaying ? (
                      <Icons.Pause className="w-6 h-6" />
                    ) : (
                      <Icons.Play className="w-6 h-6" />
                    )}
                  </button>

                  <div className="flex items-center gap-1">
                    {deckInfo ? (
                      <span
                        className="px-1.5 py-0.5 rounded text-[11px] font-mono font-bold"
                        style={
                          isCartoon
                            ? { backgroundColor: "#1E1B18", color: "#FFF8E7" }
                            : { backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }
                        }
                        title={`In Quick Slot #${deckInfo.slotIdx + 1}`}
                      >
                        #{deckInfo.slotIdx + 1}
                        {deckInfo.shortcut ? ` · ${deckInfo.shortcut}` : ""}
                      </span>
                    ) : (
                      <button
                        type="button"
                        onClick={() => void pinToFirstEmptySlot(s)}
                        className="px-1.5 py-0.5 text-[11px] font-semibold opacity-75 hover:opacity-100"
                        title="Pin to Quick Deck"
                      >
                        + Deck
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => void handleMove(idx, -1)}
                      disabled={idx === 0}
                      className="px-1.5 py-0.5 text-xs font-mono opacity-75 hover:opacity-100 disabled:opacity-30"
                      title="Move left"
                    >
                      &larr;
                    </button>
                    <button
                      type="button"
                      onClick={() => void handleMove(idx, 1)}
                      disabled={idx === sounds.length - 1}
                      className="px-1.5 py-0.5 text-xs font-mono opacity-75 hover:opacity-100 disabled:opacity-30"
                      title="Move right"
                    >
                      &rarr;
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setPlayingIds((p) => ({ ...p, [s.id]: false }));
                        void api.sounds.stop(s.id);
                      }}
                      className="px-1.5 py-0.5 text-xs font-semibold opacity-80 hover:opacity-100"
                      title="Stop"
                    >
                      Stop
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        void api.sounds.delete(selectedBoardId, s.id).then(async () => {
                          await Promise.all([loadSounds(), loadDeckState()]);
                        });
                      }}
                      className="px-1.5 py-0.5 text-xs opacity-70 hover:opacity-100"
                      title="Remove from board"
                    >
                      ×
                    </button>
                  </div>
                </div>

                <div className="flex flex-col gap-1">
                  <h3 className="font-display font-bold text-base truncate">{s.name}</h3>
                  <div className="flex items-center justify-between font-mono text-xs opacity-80 tabular-nums">
                    <span>
                      {s.format.toUpperCase()} · {formatDuration(s.duration_ms)}
                    </span>
                    <span>
                      {s.loudness_lufs !== null ? `${s.loudness_lufs.toFixed(1)} LUFS` : "—"}
                    </span>
                  </div>
                </div>

                <label className="flex flex-col gap-1 text-xs">
                  <div className="flex justify-between font-mono tabular-nums opacity-85">
                    <span>Gain</span>
                    <span>{Math.round(s.volume * 100)}%</span>
                  </div>
                  <input
                    type="range"
                    min={0}
                    max={2}
                    step={0.05}
                    value={s.volume}
                    onChange={(e) => {
                      const v = parseFloat(e.target.value);
                      setSounds((prev) =>
                        prev.map((item) => (item.id === s.id ? { ...item, volume: v } : item)),
                      );
                      void api.sounds.setVolume(s.id, v);
                    }}
                    className="w-full h-1.5 rounded-full cursor-pointer"
                  />
                </label>
              </div>
            );
          })}
        </section>
      )}

      {selectedBoardId && sounds.length === 0 && (
        <div className="ui-card p-8 text-center text-sm text-app-dim">
          No sounds on this board yet. Enter a WAV/MP3/OGG/FLAC file path above to import.
        </div>
      )}
    </div>
  );
}
