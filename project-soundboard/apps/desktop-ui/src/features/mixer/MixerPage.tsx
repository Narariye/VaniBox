import { useCallback, useEffect, useState } from "react";
import { Icons } from "../../components/Icons";
import { ToggleSwitch } from "../../components/ToggleSwitch";
import { api, errorMessage } from "../../lib/api";
import type { RoutingState } from "../../types";

export function MixerPage() {
  const [routing, setRouting] = useState<RoutingState>({
    voice_to_virtual_mic: true,
    monitor_voice: false,
    soundboard_to_virtual_mic: false,
    monitor_soundboard: true,
    panic_mute: false,
  });
  const [masterVol, setMasterVol] = useState(1.0);
  const [status, setStatus] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setRouting(await api.routing.get());
    } catch (e) {
      setStatus(errorMessage(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  return (
    <div className="flex flex-col gap-6">
      {status && <div className="ui-card px-4 py-2 text-sm text-app-muted">{status}</div>}

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-stretch">
        {/* Signal Routing Matrix */}
        <section className="lg:col-span-7 ui-card p-5 flex flex-col justify-between gap-4">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="font-display font-bold text-base">Signal Routing Matrix</h2>
              <p className="text-xs text-app-dim">Route processed voice and soundboard audio.</p>
            </div>
            <span className="font-mono text-xs px-2.5 py-1 rounded-full ui-card text-app-accent">
              Click-Free Fade
            </span>
          </div>

          <div className="flex flex-col gap-3">
            <div className="ui-card p-4 flex items-center justify-between gap-4">
              <div>
                <div className="font-bold text-sm">Send Voice Changer to Virtual Mic</div>
                <div className="text-xs text-app-dim">
                  Send processed microphone audio to the virtual microphone.
                </div>
              </div>
              <ToggleSwitch
                checked={routing.voice_to_virtual_mic}
                onChange={(v) => {
                  setRouting((r) => ({ ...r, voice_to_virtual_mic: v }));
                  void api.routing.setVoiceToVirtualMic(v);
                }}
              />
            </div>

            <div className="ui-card p-4 flex items-center justify-between gap-4">
              <div>
                <div className="font-bold text-sm">Monitor Processed Voice (Headphone)</div>
                <div className="text-xs text-app-dim">
                  Listen to voice effects locally; avoid speakers to prevent feedback.
                </div>
              </div>
              <ToggleSwitch
                checked={routing.monitor_voice}
                onChange={(v) => {
                  setRouting((r) => ({ ...r, monitor_voice: v }));
                  void api.voice.setMonitoring(v);
                }}
              />
            </div>

            <div className="ui-card p-4 flex items-center justify-between gap-4">
              <div>
                <div className="font-bold text-sm">Send Soundboard to Virtual Mic</div>
                <div className="text-xs text-app-dim">
                  Mix soundboard playback into the virtual mic bus for Discord/games.
                </div>
              </div>
              <ToggleSwitch
                checked={routing.soundboard_to_virtual_mic}
                onChange={(v) => {
                  setRouting((r) => ({ ...r, soundboard_to_virtual_mic: v }));
                  void api.routing.setSoundboardToVirtualMic(v);
                }}
              />
            </div>

            <div className="ui-card p-4 flex items-center justify-between gap-4">
              <div>
                <div className="font-bold text-sm">Monitor Soundboard Locally</div>
                <div className="text-xs text-app-dim">
                  Play soundboard clips to local headphones/speakers.
                </div>
              </div>
              <ToggleSwitch
                checked={routing.monitor_soundboard}
                onChange={(v) => {
                  setRouting((r) => ({ ...r, monitor_soundboard: v }));
                  void api.routing.setSoundMonitor(v);
                }}
              />
            </div>
          </div>
        </section>

        {/* Master Bus & Emergency Controls */}
        <section className="lg:col-span-5 ui-card p-5 flex flex-col justify-between gap-4">
          <div className="flex items-center justify-between">
            <div>
              <h2 className="font-display font-bold text-base">Bus Levels &amp; Gain</h2>
              <p className="text-xs text-app-dim">Real-time float32 mixer dengan limiter -1.0 dB.</p>
            </div>
            <span className="font-mono text-xs px-2.5 py-1 rounded-full ui-card text-app-accent">
              Unified Graph
            </span>
          </div>

          <div className="flex flex-col gap-4">
            <label className="ui-card p-4 flex flex-col gap-2">
              <div className="flex justify-between text-xs font-bold">
                <span>Soundboard Master Volume</span>
                <span className="font-mono tabular-nums text-app-accent">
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
              />
            </label>

            <div className="ui-card p-4 flex items-center justify-between">
              <div>
                <div className="text-xs font-bold">Virtual Mic Bus Limiter</div>
                <div className="font-mono text-xs text-app-dim">Soft-clip protection active</div>
              </div>
              <span className="font-mono text-xs px-2.5 py-1 rounded-full ui-card text-app-accent">
                Protected
              </span>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <button
                type="button"
                onClick={() => void api.sounds.stopAll()}
                className="ui-btn ui-card py-2.5 px-3 text-xs font-bold inline-flex items-center justify-center gap-1.5"
              >
                <Icons.StopCircle className="w-4 h-4 text-app-warning" />
                <span>Stop All Sounds</span>
              </button>

              <button
                type="button"
                onClick={() => {
                  const next = !routing.panic_mute;
                  setRouting((r) => ({ ...r, panic_mute: next }));
                  void api.routing.setPanicMute(next);
                }}
                className="ui-btn py-2.5 px-3 text-xs font-bold inline-flex items-center justify-center gap-1.5"
                style={{
                  backgroundColor: "var(--app-danger)",
                  color: "var(--app-danger-fg)",
                }}
              >
                <Icons.VolumeOff className="w-4 h-4" />
                <span>{routing.panic_mute ? "PANIC MUTE: ON" : "Panic Mute"}</span>
              </button>
            </div>
          </div>
        </section>
      </div>
    </div>
  );
}
