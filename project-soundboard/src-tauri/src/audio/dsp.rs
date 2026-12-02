//! Primitif DSP real-time safe untuk Phase 0:
//! - `ParamSmoother`: interpolasi 5–10 ms untuk mencegah zipper noise (blueprint §5).
//! - `MicroFade`: transisi 2–5 ms untuk mute/bypass/play/stop anti-klik (blueprint §5).
//! - `SpikeVoiceProcessor`: efek sederhana Phase 0 (input gain + 1-pole low-pass
//!   tone filter + soft limiter) untuk membuktikan jalur DSP click-free.

/// Smoother eksponensial satu-kutub untuk parameter gain/filter.
#[derive(Debug, Clone)]
pub struct ParamSmoother {
    current: f32,
    target: f32,
    coeff: f32,
}

impl ParamSmoother {
    /// Buat smoother dengan waktu ramp `time_ms` (disarankan 5–10 ms).
    pub fn new(initial: f32, sample_rate_hz: u32, time_ms: f32) -> Self {
        let samples = (sample_rate_hz as f32 * (time_ms.max(0.5) / 1000.0)).max(1.0);
        let coeff = 1.0 - (-1.0 / samples).exp();
        Self {
            current: initial,
            target: initial,
            coeff,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        self.current += (self.target - self.current) * self.coeff;
        self.current
    }

    #[inline]
    pub fn current(&self) -> f32 {
        self.current
    }
}

/// Micro-fade linear (2–5 ms) untuk mencegah bunyi klik saat mute atau bypass.
#[derive(Debug, Clone)]
pub struct MicroFade {
    gain: f32,
    target: f32,
    step: f32,
}

impl MicroFade {
    pub fn new(initially_active: bool, sample_rate_hz: u32, fade_ms: f32) -> Self {
        let samples = (sample_rate_hz as f32 * (fade_ms.max(1.0) / 1000.0)).max(1.0);
        let val = if initially_active { 1.0 } else { 0.0 };
        Self {
            gain: val,
            target: val,
            step: 1.0 / samples,
        }
    }

    pub fn set_active(&mut self, active: bool) {
        self.target = if active { 1.0 } else { 0.0 };
    }

    #[inline]
    pub fn next_gain(&mut self) -> f32 {
        if self.gain < self.target {
            self.gain = (self.gain + self.step).min(self.target);
        } else if self.gain > self.target {
            self.gain = (self.gain - self.step).max(self.target);
        }
        self.gain
    }
}

/// Prosesor suara sederhana untuk Phase 0 spike.
/// Mengolah audio mono/interleaved per sample tanpa alokasi memori.
pub struct SpikeVoiceProcessor {
    gain_smoother: ParamSmoother,
    mute_fade: MicroFade,
    wet_fade: MicroFade,
    lpf_coeff: f32,
    lpf_state: [f32; 2],
    tone_enabled: bool,
}

impl SpikeVoiceProcessor {
    pub fn new(sample_rate_hz: u32) -> Self {
        // Cutoff ~1800 Hz untuk efek "warm/radio tone" sederhana pada spike Phase 0.
        let cutoff_hz = 1800.0f32;
        let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff_hz);
        let dt = 1.0 / sample_rate_hz.max(1) as f32;
        let lpf_coeff = dt / (rc + dt);

        Self {
            gain_smoother: ParamSmoother::new(1.0, sample_rate_hz, 8.0),
            mute_fade: MicroFade::new(true, sample_rate_hz, 3.0),
            wet_fade: MicroFade::new(true, sample_rate_hz, 3.0),
            lpf_coeff,
            lpf_state: [0.0; 2],
            tone_enabled: true,
        }
    }

    pub fn set_input_gain(&mut self, gain: f32) {
        self.gain_smoother.set_target(gain.clamp(0.0, 4.0));
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.mute_fade.set_active(!muted);
    }

    pub fn set_bypass(&mut self, bypass: bool) {
        self.wet_fade.set_active(!bypass);
    }

    pub fn set_tone_enabled(&mut self, enabled: bool) {
        self.tone_enabled = enabled;
    }

    /// Proses buffer interleaved (1 atau 2 channel) secara in-place.
    pub fn process_interleaved(&mut self, buffer: &mut [f32], channels: usize) {
        let ch_count = channels.max(1).min(2);
        for frame in buffer.chunks_mut(ch_count) {
            let gain = self.gain_smoother.next();
            let mute_g = self.mute_fade.next_gain();
            let wet_g = self.wet_fade.next_gain();

            for (ch_idx, sample) in frame.iter_mut().enumerate() {
                let dry = *sample * gain;
                let wet = if self.tone_enabled {
                    let prev = self.lpf_state[ch_idx];
                    let filtered = prev + self.lpf_coeff * (dry - prev);
                    self.lpf_state[ch_idx] = filtered;
                    // Sedikit saturasi hangat + kompensasi level
                    (filtered * 1.25).tanh()
                } else {
                    dry
                };

                let mixed = dry * (1.0 - wet_g) + wet * wet_g;
                // Soft limiter agar tidak clipping digital > 1.0
                *sample = (mixed * mute_g).clamp(-0.98, 0.98);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn micro_fade_transitions_smoothly_without_step_jump() {
        let mut fade = MicroFade::new(true, 48_000, 3.0);
        assert_eq!(fade.next_gain(), 1.0);
        fade.set_active(false);
        let first_step = fade.next_gain();
        assert!(first_step < 1.0 && first_step > 0.98);
        for _ in 0..200 {
            fade.next_gain();
        }
        assert_eq!(fade.next_gain(), 0.0);
    }

    #[test]
    fn processor_respects_mute() {
        let mut proc = SpikeVoiceProcessor::new(48_000);
        proc.set_muted(true);
        let mut buf = vec![0.5f32; 512];
        proc.process_interleaved(&mut buf, 1);
        assert!(buf.last().unwrap().abs() < 1e-4);
    }
}
