import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/api";
import { useLangStore, useT } from "../lib/i18n";
import { useThemeStore, type ColorMode, type UiStyle } from "../lib/theme";
import type { DeviceInfo } from "../types";
import { Icons } from "./Icons";

interface OnboardingWizardProps {
  open: boolean;
  initialStep?: number;
  onClose: () => void;
}

const TOTAL_STEPS = 4;

function FlowConnector() {
  return (
    <svg
      viewBox="0 0 32 16"
      fill="none"
      aria-hidden="true"
      className="w-7 h-4 shrink-0 text-app-accent"
    >
      <line
        x1="2"
        y1="8"
        x2="24"
        y2="8"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeDasharray="4 4"
        className="ps-flow-line"
      />
      <path
        d="M21 4L26 8L21 12"
        stroke="currentColor"
        strokeWidth="2"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

const STYLE_CARDS: { id: UiStyle; name: string; desc: string }[] = [
  { id: "signal", name: "Studio Signal", desc: "Crisp, technical audio console." },
  { id: "glass", name: "Aurora Glass", desc: "Frosted translucent panes." },
  { id: "cartoon", name: "Cartoon Arcade", desc: "Tactile 3D & bold outlines." },
];

export function OnboardingWizard({
  open,
  initialStep = 0,
  onClose,
}: OnboardingWizardProps) {
  const { style, mode, setStyle, setMode } = useThemeStore();
  const { lang, setLang } = useLangStore();
  const t = useT();
  const [step, setStep] = useState(initialStep);
  const [outputs, setOutputs] = useState<DeviceInfo[]>([]);
  const [checking, setChecking] = useState(false);

  const checkVirtualMic = useCallback(async () => {
    setChecking(true);
    try {
      const outs = await api.voice.listOutputDevices();
      setOutputs(outs);
    } catch {
      // ignore in preview
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    if (open) {
      setStep(initialStep);
      void checkVirtualMic();
    }
  }, [open, initialStep, checkVirtualMic]);

  if (!open) return null;

  const virtualCable = outputs.find((d) => d.is_virtual_cable);

  const finish = () => {
    localStorage.setItem("ps_onboarding_done", "1");
    onClose();
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/60 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="VaniBox Setup Tutorial"
    >
      <div className="ui-surface w-full max-w-2xl p-6 flex flex-col gap-5 overflow-hidden">
        {/* Top Progress Header */}
        <div className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-2.5">
            <div
              className="w-8 h-8 rounded-lg flex items-center justify-center shrink-0 p-1 border border-[var(--app-border)]"
              style={{ backgroundColor: "var(--app-panel)" }}
            >
              <img
                src="/vanibox-logo.png"
                alt="VaniBox"
                className="w-full h-full object-contain"
              />
            </div>
            <div>
              <div className="font-display font-bold text-sm">
                {t("ob_title")}
              </div>
              <div className="font-mono text-[11px] text-app-dim tabular-nums">
                {t("ob_step")} {step + 1} {t("ob_step_of")} {TOTAL_STEPS}
              </div>
            </div>
          </div>

          <div className="flex items-center gap-2">
            <div className="flex items-center p-0.5 ui-card rounded-lg">
              {(["en", "id"] as const).map((code) => (
                <button
                  key={code}
                  type="button"
                  onClick={() => setLang(code)}
                  className="px-2 py-0.5 text-[11px] font-mono font-bold rounded-md transition-colors"
                  style={
                    lang === code
                      ? {
                          backgroundColor: "var(--app-accent)",
                          color: "var(--app-accent-fg)",
                        }
                      : { color: "var(--app-dim)" }
                  }
                >
                  {code.toUpperCase()}
                </button>
              ))}
            </div>
            <button
              type="button"
              onClick={finish}
              className="ui-btn px-3 py-1 text-xs font-semibold text-app-muted"
            >
              {t("ob_skip")}
            </button>
          </div>
        </div>

        {/* Animated Progress Bar */}
        <div className="w-full h-1.5 rounded-full bg-[var(--app-tile)] overflow-hidden">
          <div
            className="h-full rounded-full transition-all duration-300 ease-out"
            style={{
              width: `${((step + 1) / TOTAL_STEPS) * 100}%`,
              backgroundColor: "var(--app-accent)",
            }}
          />
        </div>

        {/* Step Content with GPU-composited entrance animation */}
        <div key={step} className="ps-step-enter min-h-[270px] flex flex-col justify-between gap-4">
          {step === 0 && (
            <div className="space-y-4">
              <div>
                <h2 className="font-display text-xl font-bold tracking-tight">
                  {t("ob_s1_title")}
                </h2>
                <p className="text-sm text-app-muted mt-1">
                  {t("ob_s1_sub")}
                </p>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                {STYLE_CARDS.map((c) => {
                  const active = style === c.id;
                  return (
                    <button
                      key={c.id}
                      type="button"
                      onClick={() => setStyle(c.id)}
                      className="ui-btn p-3.5 text-left flex flex-col gap-1"
                      style={
                        active
                          ? {
                              backgroundColor: "var(--app-accent)",
                              color: "var(--app-accent-fg)",
                            }
                          : { backgroundColor: "var(--app-tile)" }
                      }
                    >
                      <span className="font-bold text-sm">{c.name}</span>
                      <span className="text-xs opacity-80">{c.desc}</span>
                    </button>
                  );
                })}
              </div>

              <div className="flex items-center justify-between ui-card p-3">
                <span className="text-xs font-semibold">Color Mode</span>
                <div className="flex gap-2">
                  {(["dark", "light"] as ColorMode[]).map((m) => (
                    <button
                      key={m}
                      type="button"
                      onClick={() => setMode(m)}
                      className="ui-btn px-3 py-1 text-xs font-bold inline-flex items-center gap-1.5"
                      style={
                        mode === m
                          ? {
                              backgroundColor: "var(--app-accent)",
                              color: "var(--app-accent-fg)",
                            }
                          : undefined
                      }
                    >
                      {m === "dark" ? (
                        <Icons.Moon className="w-3.5 h-3.5" />
                      ) : (
                        <Icons.Sun className="w-3.5 h-3.5" />
                      )}
                      {m === "dark" ? "Dark" : "Bright"}
                    </button>
                  ))}
                </div>
              </div>
            </div>
          )}

          {step === 1 && (
            <div className="space-y-4">
              <div>
                <h2 className="font-display text-xl font-bold tracking-tight">
                  {t("ob_s2_title")}
                </h2>
                <p className="text-sm text-app-muted mt-1">
                  {t("ob_s2_sub")}
                </p>
              </div>

              {/* Animated Signal Flow Diagram */}
              <div className="ui-card p-4 grid grid-cols-[1fr_auto_1fr_auto_1fr_auto_1fr] items-center gap-1.5 text-center">
                <div className="p-2.5 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)]">
                  <Icons.Mic className="w-4 h-4 mx-auto text-app-accent mb-1" />
                  <div className="text-[11px] font-bold whitespace-nowrap">Physical Mic</div>
                </div>
                <FlowConnector />
                <div className="p-2.5 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)]">
                  <Icons.Sliders className="w-4 h-4 mx-auto text-app-accent mb-1" />
                  <div className="text-[11px] font-bold whitespace-nowrap">VaniBox DSP</div>
                </div>
                <FlowConnector />
                <div className="p-2.5 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)]">
                  <Icons.ShieldCheck className="w-4 h-4 mx-auto text-app-accent mb-1" />
                  <div className="text-[11px] font-bold whitespace-nowrap">VB-Cable</div>
                </div>
                <FlowConnector />
                <div className="p-2.5 rounded-lg bg-[var(--app-panel)] border border-[var(--app-border)]">
                  <Icons.Activity className="w-4 h-4 mx-auto text-app-accent mb-1" />
                  <div className="text-[11px] font-bold whitespace-nowrap">Discord / OBS</div>
                </div>
              </div>

              {/* Live Detection Status */}
              {virtualCable ? (
                <div className="ui-card p-3.5 border-[var(--app-success)] flex items-center justify-between gap-3">
                  <div className="text-xs">
                    <span className="font-bold text-[var(--app-success)]">
                      {t("ob_s2_ok")}
                    </span>{" "}
                    <span className="font-mono">{virtualCable.name}</span>
                  </div>
                  <button
                    type="button"
                    onClick={() => void checkVirtualMic()}
                    className="ui-btn px-2.5 py-1 text-xs font-semibold shrink-0"
                  >
                    {checking ? "..." : t("ob_s2_recheck")}
                  </button>
                </div>
              ) : (
                <div className="ui-card p-3.5 border-[var(--app-warning)] flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                  <div className="text-xs">
                    <div className="font-bold text-[var(--app-warning)]">
                      {t("ob_s2_missing")}
                    </div>
                    <div className="text-app-muted mt-0.5">
                      {t("ob_s2_missing_sub")}
                    </div>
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
                      {t("ob_s2_dl")}
                    </button>
                    <button
                      type="button"
                      onClick={() => void checkVirtualMic()}
                      className="ui-btn px-2.5 py-1.5 text-xs font-semibold"
                    >
                      {checking ? "..." : t("ob_s2_recheck")}
                    </button>
                  </div>
                </div>
              )}

              <div className="ui-card p-3 text-xs text-app-muted">
                <strong className="text-[var(--app-text)]">{t("ob_s2_tip_title")}</strong>{" "}
                {t("ob_s2_tip_body")}
              </div>
            </div>
          )}

          {step === 2 && (
            <div className="space-y-4">
              <div>
                <h2 className="font-display text-xl font-bold tracking-tight">
                  {t("ob_s3_title")}
                </h2>
                <p className="text-sm text-app-muted mt-1">
                  {t("ob_s3_sub")}
                </p>
              </div>

              <div className="space-y-2.5">
                <div className="ui-card p-3 flex items-start gap-3">
                  <span
                    className="w-6 h-6 rounded-full flex items-center justify-center text-xs font-mono font-bold shrink-0"
                    style={{
                      backgroundColor: "var(--app-accent)",
                      color: "var(--app-accent-fg)",
                    }}
                  >
                    1
                  </span>
                  <div className="text-xs">
                    <div className="font-bold">{t("ob_s3_1_t")}</div>
                    <div className="text-app-muted mt-0.5">{t("ob_s3_1_b")}</div>
                  </div>
                </div>

                <div className="ui-card p-3 flex items-start gap-3">
                  <span
                    className="w-6 h-6 rounded-full flex items-center justify-center text-xs font-mono font-bold shrink-0"
                    style={{
                      backgroundColor: "var(--app-accent)",
                      color: "var(--app-accent-fg)",
                    }}
                  >
                    2
                  </span>
                  <div className="text-xs">
                    <div className="font-bold">{t("ob_s3_2_t")}</div>
                    <div className="text-app-muted mt-0.5">{t("ob_s3_2_b")}</div>
                  </div>
                </div>

                <div className="ui-card p-3 flex items-start gap-3">
                  <span
                    className="w-6 h-6 rounded-full flex items-center justify-center text-xs font-mono font-bold shrink-0"
                    style={{
                      backgroundColor: "var(--app-accent)",
                      color: "var(--app-accent-fg)",
                    }}
                  >
                    3
                  </span>
                  <div className="text-xs">
                    <div className="font-bold">{t("ob_s3_3_t")}</div>
                    <div className="text-app-muted mt-0.5">{t("ob_s3_3_b")}</div>
                  </div>
                </div>
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="space-y-4">
              <div>
                <h2 className="font-display text-xl font-bold tracking-tight">
                  {t("ob_s4_title")}
                </h2>
                <p className="text-sm text-app-muted mt-1">
                  {t("ob_s4_sub")}
                </p>
              </div>

              <div className="grid grid-cols-2 gap-3 text-xs">
                <div className="ui-card p-3.5">
                  <div className="font-bold flex items-center gap-1.5">
                    <Icons.StopCircle className="w-4 h-4 text-[var(--app-danger)]" />
                    Emergency Controls
                  </div>
                  <p className="text-app-muted mt-1">
                    Use <strong>Stop All Sounds</strong> or <strong>Panic Mute Virtual Mic</strong> in the top bar anytime.
                  </p>
                </div>
                <div className="ui-card p-3.5">
                  <div className="font-bold flex items-center gap-1.5">
                    <Icons.Smartphone className="w-4 h-4 text-app-accent" />
                    Mobile Remote
                  </div>
                  <p className="text-app-muted mt-1">
                    Start the server in <strong>Remote</strong> to trigger sounds from your phone over local Wi-Fi.
                  </p>
                </div>
              </div>
            </div>
          )}
        </div>

        {/* Footer Navigation */}
        <div className="flex items-center justify-between pt-3 border-t border-[var(--app-border)]">
          <button
            type="button"
            disabled={step === 0}
            onClick={() => setStep((s) => Math.max(0, s - 1))}
            className="ui-btn px-4 py-2 text-xs font-semibold disabled:opacity-40"
          >
            {t("ob_back")}
          </button>

          <div className="flex items-center gap-1.5">
            {Array.from({ length: TOTAL_STEPS }).map((_, i) => (
              <span
                key={i}
                className="h-2 rounded-full transition-all duration-200"
                style={{
                  width: i === step ? "20px" : "8px",
                  backgroundColor:
                    i === step ? "var(--app-accent)" : "var(--app-border)",
                }}
              />
            ))}
          </div>

          {step < TOTAL_STEPS - 1 ? (
            <button
              type="button"
              onClick={() => setStep((s) => Math.min(TOTAL_STEPS - 1, s + 1))}
              className="ui-btn px-4 py-2 text-xs font-bold"
              style={{
                backgroundColor: "var(--app-accent)",
                color: "var(--app-accent-fg)",
              }}
            >
              {t("ob_next")}
            </button>
          ) : (
            <button
              type="button"
              onClick={finish}
              className="ui-btn px-4 py-2 text-xs font-bold"
              style={{
                backgroundColor: "var(--app-accent)",
                color: "var(--app-accent-fg)",
              }}
            >
              {t("ob_done")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
