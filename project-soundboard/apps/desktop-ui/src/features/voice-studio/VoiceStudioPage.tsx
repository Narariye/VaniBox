import { useCallback, useEffect, useState } from "react";
import { Icons } from "../../components/Icons";
import { ToggleSwitch } from "../../components/ToggleSwitch";
import { api, errorMessage } from "../../lib/api";
import type { AudioMetrics, DeviceInfo, Effect, MicProbeResult, MicScanResult, VoicePreset, VoiceTestStats } from "../../types";

const DEFAULT_EFFECTS: Effect[] = [
  { type: "noise_gate", enabled: true, threshold_db: -50 },
  { type: "pitch_shift", enabled: false, semitones: 0 },
  { type: "eq", enabled: false, profile: "flat" },
  { type: "compressor", enabled: true, ratio: 2.5 },
  { type: "limiter", enabled: true, ceiling_db: -1 },
];

export function VoiceStudioPage() {
  const [inputs, setInputs] = useState<DeviceInfo[]>([]);
  const [outputs, setOutputs] = useState<DeviceInfo[]>([]);
  const [inputId, setInputId] = useState("default");
  const [virtualOutId, setVirtualOutId] = useState("default");
  const [monitorOutId, setMonitorOutId] = useState("");
  const [monitoring, setMonitoring] = useState(false);

  const [presets, setPresets] = useState<VoicePreset[]>([]);
  const [activePresetId, setActivePresetId] = useState<string>("");
  const [newPresetName, setNewPresetName] = useState("");

  const [inputGainDb, setInputGainDb] = useState(0);
  const [outputGainDb, setOutputGainDb] = useState(0);
  const [wetMix, setWetMix] = useState(1);
  const [effects, setEffects] = useState<Effect[]>(DEFAULT_EFFECTS);

  const [bypass, setBypass] = useState(false);
  const [muted, setMuted] = useState(false);
  const [metrics, setMetrics] = useState<AudioMetrics | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [recordingTest, setRecordingTest] = useState(false);
  const [testAudioUrl, setTestAudioUrl] = useState<string | null>(null);
  const [testInfo, setTestInfo] = useState<string | null>(null);
  const [testStats, setTestStats] = useState<VoiceTestStats | null>(null);
  const [testOutId, setTestOutId] = useState("");
  const [scan, setScan] = useState<MicScanResult[] | null>(null);
  const [scanning, setScanning] = useState(false);
  const [probe, setProbe] = useState<MicProbeResult[] | null>(null);
  const [probing, setProbing] = useState(false);

  useEffect(() => {
    return () => {
      if (testAudioUrl) URL.revokeObjectURL(testAudioUrl);
    };
  }, [testAudioUrl]);

  const loadDevicesAndPresets = useCallback(async () => {
    try {
      const [ins, outs, pList] = await Promise.all([
        api.voice.listInputDevices(),
        api.voice.listOutputDevices(),
        api.voice.listPresets(),
      ]);
      setInputs(ins);
      setOutputs(outs);
      setPresets(pList);

      const defIn =
        ins.find((d) => d.is_default && !d.is_virtual_cable) ??
        ins.find((d) => !d.is_virtual_cable) ??
        ins.find((d) => d.is_default) ??
        ins[0];
      if (defIn) setInputId(defIn.id);
      const vCable = outs.find((d) => d.is_virtual_cable) ?? outs.find((d) => d.is_default) ?? outs[0];
      if (vCable) setVirtualOutId(vCable.id);
      const playOut =
        outs.find((d) => d.is_default && !d.is_virtual_cable) ??
        outs.find((d) => !d.is_virtual_cable) ??
        outs[0];
      if (playOut) setTestOutId(playOut.id);

      if (pList.length > 0 && !activePresetId) {
        const first = pList[0];
        setActivePresetId(first.id);
        setInputGainDb(first.input_gain_db);
        setOutputGainDb(first.output_gain_db);
        setWetMix(first.wet_mix);
        setEffects(first.effects);
      }
    } catch (e) {
      setStatus(errorMessage(e));
    }
  }, [activePresetId]);

  useEffect(() => {
    void loadDevicesAndPresets();
  }, [loadDevicesAndPresets]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      void api.voice.metrics().then(setMetrics).catch(() => {});
    }, 200);
    return () => window.clearInterval(timer);
  }, []);

  const pushChain = useCallback(
    (nextIn: number, nextOut: number, nextWet: number, nextFx: Effect[]) => {
      void api.voice.setChain(nextIn, nextOut, nextWet, nextFx).catch((e) => setStatus(errorMessage(e)));
    },
    [],
  );

  const applyPreset = async (preset: VoicePreset) => {
    setActivePresetId(preset.id);
    setInputGainDb(preset.input_gain_db);
    setOutputGainDb(preset.output_gain_db);
    setWetMix(preset.wet_mix);
    setEffects(preset.effects);
    try {
      await api.voice.setPreset(preset.id);
      setStatus(`Preset "${preset.name}" active.`);
    } catch (e) {
      setStatus(errorMessage(e));
    }
  };

  const updateEffect = <T extends Effect["type"]>(
    type: T,
    updater: (fx: Extract<Effect, { type: T }>) => Extract<Effect, { type: T }>,
  ) => {
    const next = effects.map((fx) =>
      fx.type === type ? updater(fx as Extract<Effect, { type: T }>) : fx,
    );
    setEffects(next);
    pushChain(inputGainDb, outputGainDb, wetMix, next);
  };

  const gate = effects.find((e): e is Extract<Effect, { type: "noise_gate" }> => e.type === "noise_gate");
  const pitch = effects.find((e): e is Extract<Effect, { type: "pitch_shift" }> => e.type === "pitch_shift");
  const eq = effects.find((e): e is Extract<Effect, { type: "eq" }> => e.type === "eq");
  const comp = effects.find((e): e is Extract<Effect, { type: "compressor" }> => e.type === "compressor");
  const limiter = effects.find((e): e is Extract<Effect, { type: "limiter" }> => e.type === "limiter");

  const hasVirtualMic = outputs.some((d) => d.is_virtual_cable);

  return (
    <div className="flex flex-col gap-6">
      {outputs.length > 0 && !hasVirtualMic && (
        <div className="ui-card px-4 py-3 border-[var(--app-warning)] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="text-xs">
            <span className="font-bold text-[var(--app-warning)]">
              Virtual Mic (VB-Cable) not detected.
            </span>{" "}
            <span className="text-app-muted">
              Install VB-Cable so your mic &amp; soundboard audio appear in Discord/Roblox/OBS, then click Re-check.
            </span>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            <button
              type="button"
              onClick={() => void api.system.openVbCablePage()}
              className="ui-btn px-3 py-1.5 text-xs font-bold"
              style={{
                backgroundColor: "var(--app-accent)",
                color: "var(--app-accent-fg)",
              }}
            >
              Download VB-Cable
            </button>
            <button
              type="button"
              onClick={() => void loadDevicesAndPresets()}
              className="ui-btn px-3 py-1.5 text-xs font-semibold"
            >
              Re-check
            </button>
          </div>
        </div>
      )}

      {status && (
        <div className="ui-card px-4 py-2 text-sm text-app-muted">{status}</div>
      )}

      {/* Top Row: Devices + Meters & Live Controls */}
      <section className="grid grid-cols-1 lg:grid-cols-12 gap-4 items-stretch">
        <div className="lg:col-span-7 ui-card p-5 flex flex-col justify-between gap-4">
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            <label className="flex flex-col gap-1">
              <span className="text-xs font-bold text-app-dim">Microphone Input</span>
              <select
                value={inputId}
                onChange={(e) => setInputId(e.target.value)}
                className="ui-input px-3 py-2 text-xs font-semibold"
              >
                {inputs.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name} {d.is_default ? "(Default)" : ""} {d.is_bluetooth ? "[BT]" : ""}
                  </option>
                ))}
              </select>
            </label>

            <label className="flex flex-col gap-1">
              <span className="text-xs font-bold text-app-dim">Virtual Mic Output</span>
              <select
                value={virtualOutId}
                onChange={(e) => setVirtualOutId(e.target.value)}
                className="ui-input px-3 py-2 text-xs font-semibold"
              >
                {outputs.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name} {d.is_virtual_cable ? "[Virtual]" : ""}
                  </option>
                ))}
              </select>
            </label>

            <label className="flex flex-col gap-1">
              <span className="text-xs font-bold text-app-dim">Monitor Headphone</span>
              <select
                value={monitorOutId}
                onChange={(e) => setMonitorOutId(e.target.value)}
                className="ui-input px-3 py-2 text-xs font-semibold"
              >
                <option value="">(Auto: Default Speaker/Headphone)</option>
                {outputs.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="flex flex-col gap-1.5">
              <div className="flex justify-between text-xs font-semibold">
                <span>Input Level</span>
                <span className="font-mono tabular-nums text-app-accent">
                  {metrics ? `${(metrics.input_peak * 100).toFixed(0)}%` : "0%"}
                </span>
              </div>
              <div className="w-full h-2.5 rounded-full overflow-hidden ui-card">
                <div
                  className="h-full transition-all duration-75"
                  style={{
                    width: `${Math.min(100, (metrics?.input_peak ?? 0) * 100)}%`,
                    backgroundColor: "var(--app-accent)",
                  }}
                />
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex justify-between text-xs font-semibold">
                <span>Processed Output</span>
                <span className="font-mono tabular-nums text-app-accent">
                  {metrics ? `${(metrics.output_peak * 100).toFixed(0)}%` : "0%"}
                </span>
              </div>
              <div className="w-full h-2.5 rounded-full overflow-hidden ui-card">
                <div
                  className="h-full transition-all duration-75"
                  style={{
                    width: `${Math.min(100, (metrics?.output_peak ?? 0) * 100)}%`,
                    backgroundColor: metrics?.clipped ? "var(--app-danger)" : "var(--app-accent)",
                  }}
                />
              </div>
            </div>
          </div>
        </div>

        <div className="lg:col-span-5 ui-card p-5 flex flex-col justify-between gap-4">
          <div className="flex items-center justify-between">
            <span className="font-display font-bold text-base">Live Controls</span>
            <span className="font-mono text-xs px-2.5 py-0.5 rounded-full ui-card tabular-nums">
              {metrics?.running
                ? `p50 ${metrics.p50_ms.toFixed(1)}ms · ${metrics.drift_ppm.toFixed(0)}ppm`
                : "Engine Idle"}
              {metrics?.clipped ? " · CLIP!" : ""}
            </span>
          </div>

          <div className="grid grid-cols-2 gap-2.5">
            <button
              type="button"
              onClick={() =>
                void api.voice
                  .start(inputId, virtualOutId, monitorOutId || null)
                  .then(() => setStatus("Voice engine started."))
                  .catch((e) => setStatus(errorMessage(e)))
              }
              className="ui-btn px-3 py-2 text-xs font-bold"
              style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
            >
              Start Engine
            </button>
            <button
              type="button"
              onClick={() =>
                void api.voice
                  .stop()
                  .then(() => setStatus("Voice engine stopped."))
                  .catch((e) => setStatus(errorMessage(e)))
              }
              className="ui-btn ui-card px-3 py-2 text-xs font-bold"
            >
              Stop Engine
            </button>
            <button
              type="button"
              onClick={() => {
                const next = !bypass;
                setBypass(next);
                void api.voice.setBypass(next);
              }}
              className="ui-btn ui-card px-3 py-2 text-xs font-semibold"
            >
              {bypass ? "Bypass: ON" : "Bypass FX"}
            </button>
            <button
              type="button"
              onClick={() => {
                const next = !muted;
                setMuted(next);
                void api.voice.setMute(next);
              }}
              className="ui-btn px-3 py-2 text-xs font-bold inline-flex items-center justify-center gap-1.5"
              style={
                muted
                  ? { backgroundColor: "var(--app-danger)", color: "var(--app-danger-fg)" }
                  : { backgroundColor: "var(--app-panel)", color: "var(--app-text)" }
              }
            >
              <Icons.MicOff className="w-3.5 h-3.5" />
              <span>{muted ? "Mic MUTED" : "Mute Mic"}</span>
            </button>
          </div>

          <div className="ui-card px-3.5 py-2.5 flex items-center justify-between">
            <span className="text-xs font-semibold">Monitor Processed Voice</span>
            <ToggleSwitch
              checked={monitoring}
              ariaLabel="Monitor Processed Voice"
              onChange={(next) => {
                setMonitoring(next);
                void api.voice.setMonitoring(next);
              }}
            />
          </div>
        </div>
      </section>

      {/* Voice Test Recorder & Playback */}
      <section className="ui-card p-4 flex flex-col gap-3">
        <div className="flex flex-col md:flex-row md:items-center justify-between gap-4">
          <div>
            <h2 className="font-display font-bold text-sm flex items-center gap-2">
              <Icons.Mic className="w-4 h-4 text-app-accent" />
              Voice Changer Test (Record &amp; Playback)
            </h2>
            <p className="text-xs text-app-dim mt-0.5">
              Rekam sampel dari mic, lalu dengarkan hasil proses preset &amp; DSP. Pemutaran dilakukan langsung oleh
              aplikasi ke perangkat output yang kamu pilih di bawah.
            </p>
          </div>

          <div className="flex flex-wrap items-center gap-2.5">
            <label className="text-xs text-app-dim flex items-center gap-1.5">
              Putar ke
              <select
                value={testOutId}
                onChange={(e) => setTestOutId(e.target.value)}
                className="ui-input text-xs py-1.5 px-2 max-w-[220px]"
              >
                {outputs.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name} {d.is_default ? "(Default)" : ""} {d.is_virtual_cable ? "[Virtual]" : ""}
                  </option>
                ))}
              </select>
            </label>

            {!recordingTest ? (
              <button
                type="button"
                onClick={() => {
                  setTestStats(null);
                  setTestInfo("Membuka mikrofon...");
                  void api.voice
                    .testStart(inputId)
                    .then(() => {
                      setRecordingTest(true);
                      setTestInfo("Merekam... bicara ke mic, lalu klik Stop & Preview.");
                    })
                    .catch((e) => setTestInfo(`Error: ${errorMessage(e)}`));
                }}
                className="ui-btn px-3.5 py-2 text-xs font-bold inline-flex items-center gap-1.5"
                style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
              >
                <Icons.Mic className="w-3.5 h-3.5" />
                <span>Record Test</span>
              </button>
            ) : (
              <button
                type="button"
                onClick={() => {
                  setTestInfo("Memproses...");
                  void api.voice
                    .testStop()
                    .then((stats) => {
                      setRecordingTest(false);
                      setTestStats(stats);
                      setTestInfo(null);
                      // Putar otomatis ke device pilihan.
                      return api.voice.testPlay(testOutId || null).then(setTestStats);
                    })
                    .catch((e) => {
                      setRecordingTest(false);
                      setTestInfo(`Error: ${errorMessage(e)}`);
                    });
                }}
                className="ui-btn px-3.5 py-2 text-xs font-bold inline-flex items-center gap-1.5"
                style={{ backgroundColor: "var(--app-danger)", color: "var(--app-danger-fg)" }}
              >
                <Icons.StopCircle className="w-3.5 h-3.5" />
                <span>Stop &amp; Preview</span>
              </button>
            )}

            {!recordingTest && (
              <button
                type="button"
                disabled={scanning}
                onClick={() => {
                  setScanning(true);
                  setScan(null);
                  setTestInfo("Scan berjalan 2 detik: BICARA / tepuk tangan dekat mic sekarang...");
                  void api.voice
                    .testScan(2)
                    .then((r) => {
                      setScan(r);
                      setTestInfo(null);
                    })
                    .catch((e) => setTestInfo(`Error: ${errorMessage(e)}`))
                    .finally(() => setScanning(false));
                }}
                className="ui-btn ui-card px-3 py-2 text-xs font-semibold"
                title="Rekam semua input device bersamaan dan tampilkan peak masing-masing"
              >
                {scanning ? "Scanning..." : "Scan semua mic"}
              </button>
            )}

            {!recordingTest && (
              <button
                type="button"
                disabled={probing}
                onClick={() => {
                  setProbing(true);
                  setProbe(null);
                  setTestInfo("Probe berjalan ~10 detik: BICARA TERUS ('aaaaa') dekat mic sampai selesai...");
                  void api.voice
                    .testProbe(inputId)
                    .then((r) => {
                      setProbe(r);
                      setTestInfo(null);
                    })
                    .catch((e) => setTestInfo(`Error: ${errorMessage(e)}`))
                    .finally(() => setProbing(false));
                }}
                className="ui-btn ui-card px-3 py-2 text-xs font-semibold"
                title="Coba beberapa konfigurasi stream pada mic yang dipilih"
              >
                {probing ? "Probing..." : "Probe konfigurasi"}
              </button>
            )}

            {testStats && !recordingTest && (
              <>
                <button
                  type="button"
                  onClick={() => {
                    void api.voice
                      .testPlay(testOutId || null)
                      .then((st) => {
                        setTestStats(st);
                        setTestInfo(null);
                      })
                      .catch((e) => setTestInfo(`Error: ${errorMessage(e)}`));
                  }}
                  className="ui-btn ui-card px-3 py-2 text-xs font-semibold"
                  title="Proses ulang rekaman terakhir dengan preset/slider saat ini lalu putar"
                >
                  Putar / Re-apply FX
                </button>
                <button
                  type="button"
                  onClick={() => void api.voice.testStopPlayback()}
                  className="ui-btn ui-card px-3 py-2 text-xs font-semibold"
                >
                  Stop
                </button>
                <button
                  type="button"
                  onClick={() => {
                    void api.voice
                      .testRender()
                      .then((buf) => {
                        const blob = new Blob([buf], { type: "audio/wav" });
                        setTestAudioUrl(URL.createObjectURL(blob));
                      })
                      .catch((e) => setTestInfo(`Error: ${errorMessage(e)}`));
                  }}
                  className="ui-btn ui-card px-3 py-2 text-xs font-semibold"
                  title="Cadangan: putar lewat pemutar browser (mengikuti output default Windows)"
                >
                  Putar via browser
                </button>
              </>
            )}
          </div>
        </div>

        {testAudioUrl && !recordingTest && (
          <audio controls src={testAudioUrl} className="h-9 max-w-[320px]" />
        )}

        {scan && (
          <div className="text-xs font-mono px-3 py-2 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)] flex flex-col gap-1.5">
            <div className="text-app-dim">
              Hasil scan (urut dari sinyal terkuat). Klik nama untuk memakainya sebagai Microphone Input.
            </div>
            {scan.map((r) => {
              const pct = Math.round(r.peak * 100);
              const alive = !r.error && r.peak >= 0.01;
              return (
                <button
                  type="button"
                  key={r.id}
                  disabled={!!r.error}
                  onClick={() => setInputId(r.id)}
                  className="flex items-center gap-3 text-left hover:opacity-80"
                >
                  <span className="w-12 text-right" style={{ color: alive ? "var(--app-accent)" : undefined }}>
                    {r.error ? "ERR" : `${pct}%`}
                  </span>
                  <span className="flex-1 truncate">
                    {r.name}
                    {r.is_default ? " (Default)" : ""}
                    {r.id === inputId ? " ← dipilih" : ""}
                    {r.error ? ` — ${r.error}` : ""}
                  </span>
                </button>
              );
            })}
            {scan.every((r) => r.error || r.peak < 0.01) && (
              <div className="text-app-text">
                Tidak ada device yang menangkap suara. Masalahnya di level Windows/driver (mic ter-mute di driver,
                jack salah, atau "Allow applications to take exclusive control" mengunci device), bukan di VaniBox.
              </div>
            )}
          </div>
        )}

        {probe && (
          <div className="text-xs font-mono px-3 py-2 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)] flex flex-col gap-1">
            <div className="text-app-dim">Hasil probe untuk: {inputId}</div>
            {probe.map((r, i) => (
              <div key={i} className="flex items-center gap-3">
                <span className="w-12 text-right" style={{ color: !r.error && r.peak >= 0.01 ? "var(--app-accent)" : undefined }}>
                  {r.error ? "ERR" : `${Math.round(r.peak * 100)}%`}
                </span>
                <span className="flex-1 truncate">
                  {r.label}
                  {r.error ? ` — ${r.error}` : ""}
                </span>
              </div>
            ))}
          </div>
        )}

        {testStats && (
          <div className="text-xs font-mono px-3 py-2 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)] text-app-muted flex flex-col gap-1">
            <div>
              Mic: {testStats.device} · {testStats.sample_rate} Hz · {testStats.channels} ch (dipakai: {testStats.channel_used}) ·{" "}
              {testStats.seconds.toFixed(1)}s
            </div>
            <div>
              Peak mentah: {(testStats.raw_peak * 100).toFixed(1)}% · Peak setelah FX:{" "}
              {(testStats.processed_peak * 100).toFixed(1)}%
              {testStats.played_on ? ` · Diputar di: ${testStats.played_on}` : ""}
            </div>
            <div className="text-app-text">{testStats.verdict}</div>
          </div>
        )}

        {testInfo && (
          <div className="text-xs font-mono px-3 py-1.5 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)] text-app-muted">
            {testInfo}
          </div>
        )}
      </section>

      {/* Bottom Row: Presets + DSP Effect Chain */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        <section className="lg:col-span-4 ui-card p-5 flex flex-col justify-between gap-4">
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <h2 className="font-display font-bold text-base">Voice Presets</h2>
              <span className="font-mono text-xs text-app-dim">{presets.length} total</span>
            </div>

            <div className="grid grid-cols-2 gap-2">
              {presets.map((p) => {
                const active = p.id === activePresetId;
                return (
                  <div key={p.id} className="flex gap-1">
                    <button
                      type="button"
                      onClick={() => void applyPreset(p)}
                      className="ui-btn flex-1 p-2.5 text-left text-xs font-bold truncate"
                      style={
                        active
                          ? { backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }
                          : { backgroundColor: "var(--app-panel)", color: "var(--app-text)" }
                      }
                    >
                      {p.name}
                    </button>
                    {!p.is_builtin && (
                      <button
                        type="button"
                        onClick={() =>
                          void api.voice.deletePreset(p.id).then(loadDevicesAndPresets)
                        }
                        className="ui-btn ui-card px-2 text-xs"
                        title="Delete preset"
                      >
                        ×
                      </button>
                    )}
                  </div>
                );
              })}
            </div>

            <div className="flex items-center gap-2">
              <input
                value={newPresetName}
                onChange={(e) => setNewPresetName(e.target.value)}
                placeholder="New preset name..."
                className="ui-input min-w-0 flex-1 px-3 py-1.5 text-xs"
              />
              <button
                type="button"
                onClick={() => {
                  if (!newPresetName.trim()) return;
                  void api.voice
                    .savePreset(newPresetName, inputGainDb, outputGainDb, wetMix, effects)
                    .then((created) => {
                      setNewPresetName("");
                      setActivePresetId(created.id);
                      return loadDevicesAndPresets();
                    })
                    .catch((e) => setStatus(errorMessage(e)));
                }}
                className="ui-btn shrink-0 whitespace-nowrap px-3.5 py-1.5 text-xs font-bold"
                style={{ backgroundColor: "var(--app-accent)", color: "var(--app-accent-fg)" }}
              >
                Save
              </button>
            </div>
          </div>

          <label className="ui-card p-3.5 flex flex-col gap-1.5">
            <div className="flex justify-between text-xs font-bold">
              <span>Dry / Wet Mix</span>
              <span className="font-mono tabular-nums text-app-accent">
                {Math.round(wetMix * 100)}%
              </span>
            </div>
            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={wetMix}
              onChange={(e) => {
                const v = parseFloat(e.target.value);
                setWetMix(v);
                pushChain(inputGainDb, outputGainDb, v, effects);
              }}
              className="w-full h-2 cursor-pointer"
            />
          </label>
        </section>

        <section className="lg:col-span-8 ui-card p-5 flex flex-col gap-4">
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div>
              <h2 className="font-display font-bold text-base">DSP Effect Chain</h2>
              <p className="text-xs text-app-dim">
                Real-time float32 processing with 8 ms parameter smoothing &amp; anti-clipping limiter.
              </p>
            </div>
            <button
              type="button"
              onClick={() => {
                setInputGainDb(0);
                setOutputGainDb(0);
                setWetMix(1);
                setEffects(DEFAULT_EFFECTS);
                pushChain(0, 0, 1, DEFAULT_EFFECTS);
                setStatus("DSP parameters reset to default.");
              }}
              className="ui-btn shrink-0 px-3 py-1.5 text-xs font-semibold"
            >
              Reset to Default
            </button>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <label className="ui-card p-3.5 flex flex-col gap-2">
              <div className="flex justify-between text-xs font-bold">
                <span>Input Gain</span>
                <span className="font-mono tabular-nums text-app-accent">
                  {inputGainDb.toFixed(1)} dB
                </span>
              </div>
              <input
                type="range"
                min={-24}
                max={24}
                step={0.5}
                value={inputGainDb}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  setInputGainDb(v);
                  pushChain(v, outputGainDb, wetMix, effects);
                }}
              />
            </label>

            <label className="ui-card p-3.5 flex flex-col gap-2">
              <div className="flex justify-between text-xs font-bold">
                <span>Output Gain</span>
                <span className="font-mono tabular-nums text-app-accent">
                  {outputGainDb.toFixed(1)} dB
                </span>
              </div>
              <input
                type="range"
                min={-24}
                max={24}
                step={0.5}
                value={outputGainDb}
                onChange={(e) => {
                  const v = parseFloat(e.target.value);
                  setOutputGainDb(v);
                  pushChain(inputGainDb, v, wetMix, effects);
                }}
              />
            </label>

            {pitch && (
              <div className="ui-card p-3.5 flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-bold">Pitch Shift</span>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs tabular-nums text-app-accent">
                      {pitch.semitones > 0 ? `+${pitch.semitones}` : pitch.semitones} st
                    </span>
                    <ToggleSwitch
                      checked={pitch.enabled}
                      onChange={(v) => updateEffect("pitch_shift", (fx) => ({ ...fx, enabled: v }))}
                    />
                  </div>
                </div>
                <input
                  type="range"
                  min={-12}
                  max={12}
                  step={0.5}
                  value={pitch.semitones}
                  onChange={(e) =>
                    updateEffect("pitch_shift", (fx) => ({
                      ...fx,
                      semitones: parseFloat(e.target.value),
                    }))
                  }
                />
              </div>
            )}

            {gate && (
              <div className="ui-card p-3.5 flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-bold">Noise Gate</span>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs tabular-nums text-app-accent">
                      {gate.threshold_db.toFixed(0)} dB
                    </span>
                    <ToggleSwitch
                      checked={gate.enabled}
                      onChange={(v) => updateEffect("noise_gate", (fx) => ({ ...fx, enabled: v }))}
                    />
                  </div>
                </div>
                <input
                  type="range"
                  min={-80}
                  max={0}
                  step={1}
                  value={gate.threshold_db}
                  onChange={(e) =>
                    updateEffect("noise_gate", (fx) => ({
                      ...fx,
                      threshold_db: parseFloat(e.target.value),
                    }))
                  }
                />
              </div>
            )}

            {comp && (
              <div className="ui-card p-3.5 flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-bold">Compressor</span>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs tabular-nums text-app-accent">
                      {comp.ratio.toFixed(1)}:1
                    </span>
                    <ToggleSwitch
                      checked={comp.enabled}
                      onChange={(v) => updateEffect("compressor", (fx) => ({ ...fx, enabled: v }))}
                    />
                  </div>
                </div>
                <input
                  type="range"
                  min={1}
                  max={20}
                  step={0.5}
                  value={comp.ratio}
                  onChange={(e) =>
                    updateEffect("compressor", (fx) => ({
                      ...fx,
                      ratio: parseFloat(e.target.value),
                    }))
                  }
                />
              </div>
            )}

            {limiter && (
              <div className="ui-card p-3.5 flex flex-col gap-2">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-bold">Limiter Ceiling</span>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs tabular-nums text-app-accent">
                      {limiter.ceiling_db.toFixed(1)} dB
                    </span>
                    <ToggleSwitch
                      checked={limiter.enabled}
                      onChange={(v) => updateEffect("limiter", (fx) => ({ ...fx, enabled: v }))}
                    />
                  </div>
                </div>
                <input
                  type="range"
                  min={-20}
                  max={0}
                  step={0.5}
                  value={limiter.ceiling_db}
                  onChange={(e) =>
                    updateEffect("limiter", (fx) => ({
                      ...fx,
                      ceiling_db: parseFloat(e.target.value),
                    }))
                  }
                />
              </div>
            )}

            {eq && (
              <div className="ui-card p-3.5 flex items-center justify-between md:col-span-2">
                <div className="flex items-center gap-3">
                  <span className="text-xs font-bold">Equalizer Profile</span>
                  <select
                    value={eq.profile}
                    onChange={(e) =>
                      updateEffect("eq", (fx) => ({ ...fx, profile: e.target.value }))
                    }
                    className="ui-input px-3 py-1.5 text-xs font-semibold"
                  >
                    <option value="flat">Flat</option>
                    <option value="warm">Warm</option>
                    <option value="deep">Deep</option>
                    <option value="bright">Bright</option>
                    <option value="radio">Radio</option>
                  </select>
                </div>
                <ToggleSwitch
                  checked={eq.enabled}
                  onChange={(v) => updateEffect("eq", (fx) => ({ ...fx, enabled: v }))}
                />
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
