import { useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import { Icons } from "../../components/Icons";
import { ToggleSwitch } from "../../components/ToggleSwitch";
import type {
  DiagnosticsReport,
  PairedDevice,
  RemoteStatus,
} from "../../types";

const ALLOWED_COMMANDS = [
  "play_sound",
  "stop_sound",
  "stop_all",
  "set_volume",
  "select_board",
];

export function RemotePage() {
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  const [devices, setDevices] = useState<PairedDevice[]>([]);
  const [diag, setDiag] = useState<DiagnosticsReport | null>(null);
  const [allowLan, setAllowLan] = useState(false);
  const [port, setPort] = useState(9420);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  async function refresh() {
    try {
      const [st, devs, d] = await Promise.all([
        api.remote.status(),
        api.remote.listDevices(),
        api.diagnostics.report(),
      ]);
      setStatus(st);
      setDevices(devs);
      setDiag(d);
      setAllowLan(st.allow_lan);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  async function handleStart() {
    setBusy(true);
    try {
      const st = await api.remote.start(allowLan, port);
      setStatus(st);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function handleStop() {
    setBusy(true);
    try {
      const st = await api.remote.stop();
      setStatus(st);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  async function handleRevoke(id: string) {
    try {
      await api.remote.revokeDevice(id);
      await refresh();
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2.5">
            <Icons.Smartphone className="w-6 h-6 text-[var(--accent)]" />
            Mobile Remote
          </h1>
          <p className="text-sm text-[var(--text-muted)] mt-1">
            Control soundboards from your phone over local Wi-Fi using QR pairing.
          </p>
        </div>

        <span
          className={`inline-flex items-center gap-2 px-3 py-1.5 rounded-full text-xs font-mono uppercase border ${
            status?.running
              ? "border-[var(--success)]/40 bg-[var(--success)]/10 text-[var(--success)]"
              : "border-[var(--border)] bg-[var(--surface-2)] text-[var(--text-muted)]"
          }`}
        >
          <span
            className={`w-2 h-2 rounded-full ${
              status?.running ? "bg-[var(--success)]" : "bg-[var(--text-muted)]"
            }`}
          />
          {status?.running ? "Server Online" : "Server Offline"}
        </span>
      </div>

      {err && (
        <div className="ui-card p-3 border-[var(--danger)] text-[var(--danger)] text-sm">
          {err}
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
        {/* Server Controls */}
        <section className="ui-card p-5 space-y-5">
          <h2 className="text-base font-semibold">Server Configuration</h2>

          <div className="space-y-4">
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="text-sm font-medium">Expose to Local LAN</div>
                <div className="text-xs text-[var(--text-muted)]">
                  Bind to 0.0.0.0 so phones on the same Wi-Fi can connect.
                </div>
              </div>
              <ToggleSwitch
                checked={allowLan}
                onChange={setAllowLan}
                ariaLabel="Expose to Local LAN"
              />
            </div>

            <div className="flex items-center justify-between gap-3">
              <label
                htmlFor="remote-port"
                className="text-sm font-medium text-[var(--text)]"
              >
                Listen Port
              </label>
              <input
                id="remote-port"
                type="number"
                value={port}
                onChange={(e) => setPort(Number(e.target.value) || 9420)}
                className="ui-input w-28 px-3 py-1.5 text-sm font-mono tabular-nums text-right"
              />
            </div>

            {diag && (
              <div className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)] flex items-center gap-2.5 text-xs">
                <Icons.ShieldCheck
                  className={`w-4 h-4 shrink-0 ${
                    diag.firewall_ok
                      ? "text-[var(--success)]"
                      : "text-[var(--warning)]"
                  }`}
                />
                <span>
                  Windows Firewall:{" "}
                  <strong className="font-mono">
                    {diag.firewall_ok ? "Rule OK" : "May prompt on LAN start"}
                  </strong>
                </span>
              </div>
            )}
          </div>

          <div className="flex items-center gap-3 pt-2">
            {!status?.running ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleStart()}
                className="ui-btn ui-btn-primary px-4 py-2 text-sm flex items-center gap-2 disabled:opacity-50"
              >
                <Icons.Play className="w-4 h-4" />
                Start Remote Server
              </button>
            ) : (
              <button
                type="button"
                disabled={busy}
                onClick={() => void handleStop()}
                className="ui-btn px-4 py-2 text-sm border-[var(--danger)] text-[var(--danger)] flex items-center gap-2 disabled:opacity-50"
              >
                <Icons.StopCircle className="w-4 h-4" />
                Stop Remote Server
              </button>
            )}
          </div>

          <div className="pt-2 border-t border-[var(--border)]">
            <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-2">
              Allowed Remote Commands
            </div>
            <div className="flex flex-wrap gap-1.5">
              {ALLOWED_COMMANDS.map((cmd) => (
                <span
                  key={cmd}
                  className="text-[11px] font-mono px-2 py-0.5 rounded bg-[var(--surface-2)] border border-[var(--border)]"
                >
                  {cmd}
                </span>
              ))}
            </div>
          </div>
        </section>

        {/* QR Pairing Card */}
        <section className="ui-card p-5 flex flex-col justify-between gap-4">
          <div>
            <h2 className="text-base font-semibold">QR Pairing</h2>
            <p className="text-xs text-[var(--text-muted)] mt-1">
              Scan with your mobile camera to pair and open the touch pad UI.
            </p>
          </div>

          {status?.running && status.qr_svg ? (
            <div className="flex flex-col items-center gap-4 py-2">
              <div
                className="bg-white p-3 rounded-xl inline-block shadow-sm"
                dangerouslySetInnerHTML={{ __html: status.qr_svg }}
              />
              {status.url && (
                <div className="w-full text-xs font-mono px-3 py-1.5 rounded bg-[var(--surface-2)] border border-[var(--border)] truncate select-all">
                  {status.url}
                </div>
              )}
            </div>
          ) : (
            <div className="flex-1 min-h-[200px] rounded-[var(--radius-md)] border border-dashed border-[var(--border)] flex items-center justify-center text-sm text-[var(--text-muted)] text-center px-6">
              Start the remote server to generate a one-time pairing QR code.
            </div>
          )}
        </section>
      </div>

      {/* Paired Devices */}
      <section className="ui-card p-5 space-y-3">
        <h2 className="text-base font-semibold">Paired Devices</h2>
        {devices.length === 0 ? (
          <p className="text-sm text-[var(--text-muted)]">
            No mobile devices paired yet.
          </p>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            {devices.map((d) => (
              <div
                key={d.id}
                className="p-3.5 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)] flex items-center justify-between gap-3"
              >
                <div className="min-w-0">
                  <div className="font-medium text-sm truncate">{d.name}</div>
                  <div className="text-xs text-[var(--text-muted)] font-mono mt-0.5">
                    Last seen: {d.last_seen_at ?? d.paired_at}
                  </div>
                </div>
                {d.revoked_at ? (
                  <span className="text-[11px] font-mono uppercase px-2 py-0.5 rounded bg-[var(--danger)]/10 text-[var(--danger)]">
                    Revoked
                  </span>
                ) : (
                  <button
                    type="button"
                    onClick={() => void handleRevoke(d.id)}
                    className="ui-btn px-3 py-1.5 text-xs text-[var(--danger)] border-[var(--danger)]/40"
                  >
                    Revoke
                  </button>
                )}
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
