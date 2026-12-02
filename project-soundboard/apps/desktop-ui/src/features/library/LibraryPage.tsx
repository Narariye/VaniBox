import { useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import { Icons } from "../../components/Icons";
import type { Board, SoundItem } from "../../types";

function formatDuration(ms: number): string {
  const sec = Math.max(0, ms / 1000);
  if (sec < 60) return `${sec.toFixed(1)}s`;
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function LibraryPage() {
  const [sounds, setSounds] = useState<SoundItem[]>([]);
  const [boards, setBoards] = useState<Board[]>([]);
  const [search, setSearch] = useState("");
  const [favOnly, setFavOnly] = useState(false);
  const [targetBoardId, setTargetBoardId] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  async function refresh() {
    try {
      const [list, bList] = await Promise.all([
        api.sounds.listLibrary(search, favOnly),
        api.boards.list(),
      ]);
      setSounds(list);
      setBoards(bList);
      if (!targetBoardId && bList.length > 0) {
        setTargetBoardId(bList[0].id);
      }
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  useEffect(() => {
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [search, favOnly]);

  async function toggleFavorite(s: SoundItem) {
    try {
      await api.sounds.setFavorite(s.id, !s.is_favorite);
      await refresh();
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  async function linkSound(s: SoundItem) {
    if (!targetBoardId) return;
    try {
      await api.sounds.linkToBoard(targetBoardId, s.id);
      const boardName =
        boards.find((b) => b.id === targetBoardId)?.name ?? "board";
      setStatusMsg(`"${s.name}" linked to ${boardName}`);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2.5">
            <Icons.Library className="w-6 h-6 text-[var(--accent)]" />
            Audio Library
          </h1>
          <p className="text-sm text-[var(--text-muted)] mt-1">
            Browse all imported clips, preview playback, and link sounds to any board.
          </p>
        </div>

        <div className="flex items-center gap-2">
          <span className="text-xs font-mono uppercase tracking-wider px-2.5 py-1 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)] text-[var(--text-muted)] tabular-nums">
            {sounds.length} clips
          </span>
        </div>
      </div>

      {err && (
        <div className="ui-card p-3 border-[var(--danger)] text-[var(--danger)] text-sm">
          {err}
        </div>
      )}
      {statusMsg && (
        <div className="ui-card p-3 border-[var(--success)] text-[var(--success)] text-sm flex items-center justify-between">
          <span>{statusMsg}</span>
          <button
            type="button"
            className="text-xs underline opacity-80 hover:opacity-100"
            onClick={() => setStatusMsg(null)}
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Filter & Target Board Bar */}
      <div className="ui-card p-4 flex flex-col lg:flex-row lg:items-center gap-3 justify-between">
        <div className="flex flex-1 flex-wrap items-center gap-3">
          <div className="relative flex-1 min-w-[220px]">
            <Icons.Search className="w-4 h-4 text-[var(--text-muted)] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search audio clips..."
              className="ui-input w-full pl-9 pr-3 py-2 text-sm"
            />
          </div>

          <button
            type="button"
            onClick={() => setFavOnly((v) => !v)}
            className={`ui-btn px-3.5 py-2 text-sm flex items-center gap-2 ${
              favOnly ? "ui-btn-primary" : ""
            }`}
          >
            <Icons.Star
              className="w-4 h-4"
              fill={favOnly ? "currentColor" : "none"}
            />
            Favorites Only
          </button>
        </div>

        <div className="flex items-center gap-2">
          <span className="text-xs font-medium text-[var(--text-muted)] whitespace-nowrap">
            Link target:
          </span>
          <select
            value={targetBoardId}
            onChange={(e) => setTargetBoardId(e.target.value)}
            className="ui-input px-3 py-2 text-sm min-w-[160px]"
          >
            {boards.map((b) => (
              <option key={b.id} value={b.id}>
                {b.name}
              </option>
            ))}
          </select>
        </div>
      </div>

      {/* Clips List */}
      {sounds.length === 0 ? (
        <div className="ui-card p-10 text-center text-[var(--text-muted)] text-sm">
          No audio clips match your filter. Import clips from the Soundboards page.
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3.5">
          {sounds.map((s) => {
            const isRamPreload = s.duration_ms < 30000;
            return (
              <div
                key={s.id}
                className="ui-card p-4 flex flex-col justify-between gap-3"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <h3 className="font-semibold text-sm truncate" title={s.name}>
                      {s.name}
                    </h3>
                    <div className="flex flex-wrap items-center gap-2 mt-1.5">
                      <span className="text-[11px] font-mono tabular-nums px-1.5 py-0.5 rounded bg-[var(--surface-2)] text-[var(--text-muted)]">
                        {formatDuration(s.duration_ms)}
                      </span>
                      <span className="text-[11px] font-mono tabular-nums px-1.5 py-0.5 rounded bg-[var(--surface-2)] text-[var(--text-muted)]">
                        {s.loudness_lufs != null
                          ? `${s.loudness_lufs.toFixed(1)} LUFS`
                          : "-- LUFS"}
                      </span>
                      <span
                        className={`text-[10px] font-mono uppercase tracking-wider px-1.5 py-0.5 rounded border ${
                          isRamPreload
                            ? "border-[var(--success)]/40 text-[var(--success)] bg-[var(--success)]/10"
                            : "border-[var(--accent)]/40 text-[var(--accent)] bg-[var(--accent)]/10"
                        }`}
                      >
                        {isRamPreload ? "RAM Preload" : "Ring Stream"}
                      </span>
                    </div>
                  </div>

                  <button
                    type="button"
                    onClick={() => void toggleFavorite(s)}
                    title={s.is_favorite ? "Remove favorite" : "Mark favorite"}
                    className={`p-1.5 rounded-[var(--radius-sm)] transition-colors ${
                      s.is_favorite
                        ? "text-[var(--warning)]"
                        : "text-[var(--text-muted)] hover:text-[var(--text)]"
                    }`}
                  >
                    <Icons.Star
                      className="w-4 h-4"
                      fill={s.is_favorite ? "currentColor" : "none"}
                    />
                  </button>
                </div>

                <div className="flex items-center justify-between gap-2 pt-2 border-t border-[var(--border)]">
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => void api.sounds.play(s.id, "one_shot")}
                      className="ui-btn ui-btn-primary px-2.5 py-1.5 text-xs flex items-center gap-1.5"
                    >
                      <Icons.Play className="w-3.5 h-3.5" />
                      Play
                    </button>
                    <button
                      type="button"
                      onClick={() => void api.sounds.stop(s.id)}
                      className="ui-btn px-2.5 py-1.5 text-xs flex items-center gap-1.5"
                    >
                      <Icons.StopCircle className="w-3.5 h-3.5" />
                      Stop
                    </button>
                  </div>

                  <button
                    type="button"
                    disabled={!targetBoardId}
                    onClick={() => void linkSound(s)}
                    className="ui-btn px-2.5 py-1.5 text-xs flex items-center gap-1 disabled:opacity-50"
                  >
                    <Icons.Plus className="w-3.5 h-3.5" />
                    Link
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
