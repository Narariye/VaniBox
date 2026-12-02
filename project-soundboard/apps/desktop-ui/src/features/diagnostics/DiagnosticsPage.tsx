import { useEffect, useState } from "react";
import { api, errorMessage } from "../../lib/api";
import { Icons } from "../../components/Icons";
import type { AudioMetrics, DiagnosticsReport } from "../../types";

export function DiagnosticsPage() {
  const [report, setReport] = useState<DiagnosticsReport | null>(null);
  const [metrics, setMetrics] = useState<AudioMetrics | null>(null);
  const [err, setErr] = useState<string | null>(null);

  async function refresh() {
    try {
      const [r, m] = await Promise.all([
        api.diagnostics.report(),
        api.voice.metrics(),
      ]);
      setReport(r);
      setMetrics(m);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  return (
    <div className="space-y-6">
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight flex items-center gap-2.5">
            <Icons.Activity className="w-6 h-6 text-[var(--accent)]" />
            System Diagnostics
          </h1>
          <p className="text-sm text-[var(--text-muted)] mt-1">
            Real-time DSP telemetry, buffer health, and runtime environment checks.
          </p>
        </div>

        <button
          type="button"
          onClick={() => void refresh()}
          className="ui-btn px-4 py-2 text-sm"
        >
          Refresh Telemetry
        </button>
      </div>

      {err && (
        <div className="ui-card p-3 border-[var(--danger)] text-[var(--danger)] text-sm">
          {err}
        </div>
      )}

      {/* Environment Cards */}
      <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-4">
        <div className="ui-card p-4">
          <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
            App Version
          </div>
          <div className="text-xl font-mono font-bold mt-1.5 tabular-nums">
            {report?.app_version ?? "--"}
          </div>
        </div>

        <div className="ui-card p-4">
          <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
            Elevation
          </div>
          <div className="text-xl font-mono font-bold mt-1.5">
            {report ? (report.is_elevated ? "Admin" : "Standard") : "--"}
          </div>
        </div>

        <div className="ui-card p-4">
          <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
            Firewall Status
          </div>
          <div className="text-xl font-mono font-bold mt-1.5 flex items-center gap-2">
            <Icons.ShieldCheck
              className={`w-5 h-5 ${
                report?.firewall_ok
                  ? "text-[var(--success)]"
                  : "text-[var(--warning)]"
              }`}
            />
            {report ? (report.firewall_ok ? "OK" : "Check") : "--"}
          </div>
        </div>

        <div className="ui-card p-4">
          <div className="text-[11px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
            Latency P95
          </div>
          <div className="text-xl font-mono font-bold mt-1.5 tabular-nums">
            {report?.latency_p95_ms != null
              ? `${report.latency_p95_ms.toFixed(1)} ms`
              : metrics
                ? `${metrics.p95_ms.toFixed(1)} ms`
                : "--"}
          </div>
        </div>
      </div>

      {/* Audio DSP Telemetry */}
      <section className="ui-card p-5 space-y-4">
        <h2 className="text-base font-semibold">Audio Engine Metrics</h2>
        <div className="grid grid-cols-2 sm:grid-cols-5 gap-3">
          <div className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)]">
            <div className="text-[11px] font-mono uppercase text-[var(--text-muted)]">
              P50 Latency
            </div>
            <div className="text-lg font-mono font-semibold mt-1 tabular-nums">
              {metrics ? `${metrics.p50_ms.toFixed(2)} ms` : "--"}
            </div>
          </div>

          <div className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)]">
            <div className="text-[11px] font-mono uppercase text-[var(--text-muted)]">
              P95 Latency
            </div>
            <div className="text-lg font-mono font-semibold mt-1 tabular-nums">
              {metrics ? `${metrics.p95_ms.toFixed(2)} ms` : "--"}
            </div>
          </div>

          <div className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)]">
            <div className="text-[11px] font-mono uppercase text-[var(--text-muted)]">
              Clock Drift
            </div>
            <div className="text-lg font-mono font-semibold mt-1 tabular-nums">
              {metrics ? `${metrics.drift_ppm.toFixed(1)} ppm` : "--"}
            </div>
          </div>

          <div className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)]">
            <div className="text-[11px] font-mono uppercase text-[var(--text-muted)]">
              Underruns
            </div>
            <div className="text-lg font-mono font-semibold mt-1 tabular-nums">
              {metrics ? metrics.underruns : "--"}
            </div>
          </div>

          <div className="p-3 rounded-[var(--radius-sm)] bg-[var(--surface-2)] border border-[var(--border)]">
            <div className="text-[11px] font-mono uppercase text-[var(--text-muted)]">
              Overruns
            </div>
            <div className="text-lg font-mono font-semibold mt-1 tabular-nums">
              {metrics ? metrics.overruns : "--"}
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}
