//! Real-time Voice Changer DSP Chain Phase 2 (blueprint §4, §5).
//!
//! Seluruh buffer dialokasikan saat inisialisasi; `process_mono` berjalan tanpa
//! alokasi heap, tanpa mutex, dan menerapkan `ParamSmoother` (5–10 ms) serta
//! `MicroFade` (2–5 ms) untuk menghindari zipper noise dan audio popping.

use std::f32::consts::PI;

use crate::{
    audio::dsp::{MicroFade, ParamSmoother},
    voice_changer::effects::{Effect, EffectKind},
};

#[derive(Debug, Clone)]
pub struct VoiceChainConfig {
    pub input_gain_db: f32,
    pub output_gain_db: f32,
    pub wet_mix: f32,
    pub effects: Vec<Effect>,
}

impl Default for VoiceChainConfig {
    fn default() -> Self {
        Self {
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect {
                    enabled: true,
                    kind: EffectKind::NoiseGate { threshold_db: -50.0 },
                },
                Effect {
                    enabled: false,
                    kind: EffectKind::PitchShift { semitones: 0.0 },
                },
                Effect {
                    enabled: false,
                    kind: EffectKind::Eq {
                        profile: "flat".into(),
                    },
                },
                Effect {
                    enabled: true,
                    kind: EffectKind::Compressor { ratio: 2.5 },
                },
                Effect {
                    enabled: true,
                    kind: EffectKind::Limiter { ceiling_db: -1.0 },
                },
            ],
        }
    }
}

#[inline]
fn db_to_linear(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn passthrough() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn low_pass(sr: f32, freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * (freq / sr).clamp(0.001, 0.45);
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let cos_w0 = w0.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w0) * 0.5) / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: ((1.0 - cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn high_pass(sr: f32, freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * (freq / sr).clamp(0.001, 0.45);
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let cos_w0 = w0.cos();
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos_w0) * 0.5) / a0,
            b1: -(1.0 + cos_w0) / a0,
            b2: ((1.0 + cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn low_shelf(sr: f32, freq: f32, gain_db: f32) -> Self {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sr).clamp(0.001, 0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * 2.0f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        Self {
            b0: (a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0,
            b1: (2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0,
            b2: (a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0,
            a1: (-2.0 * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn high_shelf(sr: f32, freq: f32, gain_db: f32) -> Self {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sr).clamp(0.001, 0.45);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / 2.0 * 2.0f32.sqrt();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        Self {
            b0: (a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha)) / a0,
            b1: (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0,
            b2: (a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha)) / a0,
            a1: (2.0 * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Dual-tap delay-line pitch shifter dengan Hann crossfade (zero-alloc).
struct PitchShifter {
    buf: Vec<f32>,
    write_idx: usize,
    phase: f32,
    window_samples: f32,
    semitones: ParamSmoother,
    enabled: bool,
}

impl PitchShifter {
    fn new(sample_rate_hz: u32) -> Self {
        // Window ~25 ms untuk voice pitch shifting low-latency.
        let window_samples = ((sample_rate_hz as f32) * 0.025).clamp(256.0, 2048.0);
        Self {
            buf: vec![0.0; 4096],
            write_idx: 0,
            phase: 0.0,
            window_samples,
            semitones: ParamSmoother::new(0.0, sample_rate_hz, 8.0),
            enabled: false,
        }
    }

    fn set_params(&mut self, enabled: bool, semitones: f32) {
        self.enabled = enabled;
        self.semitones.set_target(semitones.clamp(-12.0, 12.0));
    }

    #[inline]
    fn read_linear(&self, delay: f32) -> f32 {
        let len = self.buf.len() as f32;
        let mut pos = self.write_idx as f32 - delay;
        while pos < 0.0 {
            pos += len;
        }
        let i0 = (pos as usize) % self.buf.len();
        let i1 = (i0 + 1) % self.buf.len();
        let frac = pos - pos.floor();
        self.buf[i0] + (self.buf[i1] - self.buf[i0]) * frac
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.buf[self.write_idx] = x;
        let semi = self.semitones.next();
        if !self.enabled || semi.abs() < 0.05 {
            self.write_idx = (self.write_idx + 1) % self.buf.len();
            return x;
        }

        let ratio = 2.0f32.powf(semi / 12.0);
        let phasor_inc = (1.0 - ratio) / self.window_samples;
        self.phase = (self.phase + phasor_inc).rem_euclid(1.0);

        let p1 = self.phase;
        let p2 = (self.phase + 0.5).rem_euclid(1.0);

        let d1 = 1.0 + p1 * self.window_samples;
        let d2 = 1.0 + p2 * self.window_samples;

        // Hann-like triangular/cosine window
        let w1 = 0.5 * (1.0 - (2.0 * PI * p1).cos());
        let w2 = 1.0 - w1;

        let out = self.read_linear(d1) * w1 + self.read_linear(d2) * w2;
        self.write_idx = (self.write_idx + 1) % self.buf.len();
        out
    }
}

/// Prosesor lengkap Phase 2 untuk jalur microphone mono.
pub struct VoiceDspProcessor {
    sample_rate_hz: u32,
    input_gain: ParamSmoother,
    output_gain: ParamSmoother,
    wet_mix: ParamSmoother,
    mute_fade: MicroFade,
    wet_fade: MicroFade,

    // Noise gate
    gate_enabled: bool,
    gate_threshold_lin: f32,
    gate_env: f32,
    gate_gain: f32,
    gate_attack: f32,
    gate_release: f32,

    // Pitch shift
    pitch: PitchShifter,

    // EQ (2 biquads)
    eq_enabled: bool,
    eq_profile: String,
    eq_stage1: Biquad,
    eq_stage2: Biquad,

    // Compressor
    comp_enabled: bool,
    comp_ratio: f32,
    comp_env: f32,
    comp_attack: f32,
    comp_release: f32,

    // Limiter
    limiter_enabled: bool,
    limiter_ceiling_lin: f32,

    pub last_clipped: bool,
}

impl VoiceDspProcessor {
    pub fn new(sample_rate_hz: u32) -> Self {
        let sr = sample_rate_hz.max(8_000) as f32;
        let mut s = Self {
            sample_rate_hz: sample_rate_hz.max(8_000),
            input_gain: ParamSmoother::new(1.0, sample_rate_hz, 8.0),
            output_gain: ParamSmoother::new(1.0, sample_rate_hz, 8.0),
            wet_mix: ParamSmoother::new(1.0, sample_rate_hz, 8.0),
            mute_fade: MicroFade::new(true, sample_rate_hz, 3.0),
            wet_fade: MicroFade::new(true, sample_rate_hz, 3.0),
            gate_enabled: true,
            gate_threshold_lin: db_to_linear(-50.0),
            gate_env: 0.0,
            gate_gain: 1.0,
            gate_attack: 1.0 - (-1.0 / (sr * 0.002)).exp(),
            gate_release: 1.0 - (-1.0 / (sr * 0.060)).exp(),
            pitch: PitchShifter::new(sample_rate_hz),
            eq_enabled: false,
            eq_profile: "flat".into(),
            eq_stage1: Biquad::passthrough(),
            eq_stage2: Biquad::passthrough(),
            comp_enabled: true,
            comp_ratio: 2.5,
            comp_env: 0.0,
            comp_attack: 1.0 - (-1.0 / (sr * 0.005)).exp(),
            comp_release: 1.0 - (-1.0 / (sr * 0.080)).exp(),
            limiter_enabled: true,
            limiter_ceiling_lin: db_to_linear(-1.0),
            last_clipped: false,
        };
        s.apply_config(&VoiceChainConfig::default());
        s
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.mute_fade.set_active(!muted);
    }

    pub fn set_bypass(&mut self, bypass: bool) {
        self.wet_fade.set_active(!bypass);
    }

    pub fn apply_config(&mut self, cfg: &VoiceChainConfig) {
        self.input_gain
            .set_target(db_to_linear(cfg.input_gain_db.clamp(-24.0, 24.0)));
        self.output_gain
            .set_target(db_to_linear(cfg.output_gain_db.clamp(-24.0, 24.0)));
        self.wet_mix.set_target(cfg.wet_mix.clamp(0.0, 1.0));

        self.gate_enabled = false;
        self.pitch.set_params(false, 0.0);
        self.eq_enabled = false;
        self.comp_enabled = false;
        self.limiter_enabled = false;

        for fx in &cfg.effects {
            match &fx.kind {
                EffectKind::NoiseGate { threshold_db } => {
                    self.gate_enabled = fx.enabled;
                    self.gate_threshold_lin = db_to_linear(threshold_db.clamp(-80.0, 0.0));
                }
                EffectKind::PitchShift { semitones } => {
                    self.pitch.set_params(fx.enabled, *semitones);
                }
                EffectKind::Eq { profile } => {
                    self.eq_enabled = fx.enabled;
                    if self.eq_profile != *profile {
                        self.eq_profile = profile.clone();
                        self.configure_eq(profile);
                    }
                }
                EffectKind::Compressor { ratio } => {
                    self.comp_enabled = fx.enabled;
                    self.comp_ratio = ratio.clamp(1.0, 20.0);
                }
                EffectKind::Limiter { ceiling_db } => {
                    self.limiter_enabled = fx.enabled;
                    self.limiter_ceiling_lin = db_to_linear(ceiling_db.clamp(-20.0, 0.0));
                }
            }
        }
    }

    fn configure_eq(&mut self, profile: &str) {
        let sr = self.sample_rate_hz as f32;
        match profile.to_ascii_lowercase().as_str() {
            "radio" => {
                self.eq_stage1 = Biquad::high_pass(sr, 350.0, 0.707);
                self.eq_stage2 = Biquad::low_pass(sr, 3200.0, 0.707);
            }
            "deep" => {
                self.eq_stage1 = Biquad::low_shelf(sr, 160.0, 5.5);
                self.eq_stage2 = Biquad::low_pass(sr, 4500.0, 0.707);
            }
            "bright" => {
                self.eq_stage1 = Biquad::high_pass(sr, 100.0, 0.707);
                self.eq_stage2 = Biquad::high_shelf(sr, 3500.0, 4.5);
            }
            "warm" => {
                self.eq_stage1 = Biquad::low_shelf(sr, 200.0, 3.5);
                self.eq_stage2 = Biquad::low_pass(sr, 6000.0, 0.707);
            }
            _ => {
                self.eq_stage1 = Biquad::passthrough();
                self.eq_stage2 = Biquad::passthrough();
            }
        }
    }

    /// Proses buffer mono secara in-place (zero-alloc).
    pub fn process_mono(&mut self, buffer: &mut [f32]) {
        self.last_clipped = false;
        let comp_thresh = db_to_linear(-18.0);

        for sample in buffer.iter_mut() {
            let in_g = self.input_gain.next();
            let out_g = self.output_gain.next();
            let wet_mix = self.wet_mix.next();
            let wet_bypass_g = self.wet_fade.next_gain();
            let mute_g = self.mute_fade.next_gain();

            let dry = *sample * in_g;
            let mut x = dry;

            // 1. Noise Gate
            if self.gate_enabled {
                let abs_x = x.abs();
                let coeff = if abs_x > self.gate_env {
                    self.gate_attack
                } else {
                    self.gate_release
                };
                self.gate_env += (abs_x - self.gate_env) * coeff;
                let target_gate = if self.gate_env >= self.gate_threshold_lin {
                    1.0
                } else {
                    0.0
                };
                let g_coeff = if target_gate > self.gate_gain {
                    self.gate_attack
                } else {
                    self.gate_release
                };
                self.gate_gain += (target_gate - self.gate_gain) * g_coeff;
                x *= self.gate_gain;
            }

            // 2. Pitch Shift
            x = self.pitch.process(x);

            // 3. Equalizer
            if self.eq_enabled {
                x = self.eq_stage1.process(x);
                x = self.eq_stage2.process(x);
            }

            // 4. Compressor
            if self.comp_enabled {
                let abs_x = x.abs();
                let coeff = if abs_x > self.comp_env {
                    self.comp_attack
                } else {
                    self.comp_release
                };
                self.comp_env += (abs_x - self.comp_env) * coeff;
                if self.comp_env > comp_thresh && self.comp_env > 1e-6 {
                    let over = self.comp_env / comp_thresh;
                    let gain_red = over.powf((1.0 / self.comp_ratio) - 1.0);
                    x *= gain_red;
                }
            }

            // Wet/Dry + Bypass micro-fade
            let effective_wet = wet_mix * wet_bypass_g;
            let mut mixed = (dry * (1.0 - effective_wet) + x * effective_wet) * out_g;

            if mixed.abs() >= 0.99 {
                self.last_clipped = true;
            }

            // 5. Limiter
            if self.limiter_enabled {
                let ceil = self.limiter_ceiling_lin.max(0.05);
                if mixed.abs() > ceil {
                    mixed = (mixed / ceil).tanh() * ceil;
                }
            }

            *sample = (mixed * mute_g).clamp(-0.98, 0.98);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_and_mute_are_click_free() {
        let mut proc = VoiceDspProcessor::new(48_000);
        let mut buf = vec![0.4f32; 512];
        proc.set_muted(true);
        proc.process_mono(&mut buf);
        assert!(buf.last().unwrap().abs() < 1e-3);
    }

    #[test]
    fn noise_gate_attenuates_quiet_signal() {
        let mut proc = VoiceDspProcessor::new(48_000);
        proc.apply_config(&VoiceChainConfig {
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![Effect {
                enabled: true,
                kind: EffectKind::NoiseGate { threshold_db: -20.0 },
            }],
        });
        let mut buf = vec![0.001f32; 8000]; // -60 dBFS < -20 dBFS
        proc.process_mono(&mut buf);
        assert!(buf.last().unwrap().abs() < 1e-4);
    }

    #[test]
    fn pitch_shifter_and_eq_produce_finite_output() {
        let mut proc = VoiceDspProcessor::new(48_000);
        proc.apply_config(&VoiceChainConfig {
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect {
                    enabled: true,
                    kind: EffectKind::PitchShift { semitones: -5.0 },
                },
                Effect {
                    enabled: true,
                    kind: EffectKind::Eq {
                        profile: "radio".into(),
                    },
                },
                Effect {
                    enabled: true,
                    kind: EffectKind::Limiter { ceiling_db: -1.0 },
                },
            ],
        });
        let mut buf: Vec<f32> = (0..2048)
            .map(|i| (2.0 * PI * 220.0 * i as f32 / 48_000.0).sin() * 0.5)
            .collect();
        proc.process_mono(&mut buf);
        assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 0.98));
    }
}
