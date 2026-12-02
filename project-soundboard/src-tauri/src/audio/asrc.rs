//! Dynamic Clock Drift Compensation (ASRC) untuk Phase 0 (blueprint §5).
//!
//! Mic USB, headphone monitor, dan virtual cable memiliki clock terpisah.
//! `PidDriftCompensator` memantau tingkat isi ring buffer (`fill_ratio`) dan
//! menyetel rasio resampling secara halus agar tidak terjadi overrun/underrun
//! pada sesi jangka panjang.

use rubato::{FastFixedIn, PolynomialDegree, Resampler};

use crate::error::AppError;

/// Kontrak kompensasi drift (dipertahankan dari scaffold).
pub trait DriftCompensator {
    /// Beri tahu tingkat isi buffer (`0.0` = kosong, `1.0` = penuh) dan
    /// dapatkan rasio resampling yang disarankan (`~1.0`).
    fn update(&mut self, fill_ratio: f32) -> f64;
}

/// Kontroler PI (Proportional-Integral) untuk menjaga isi ring buffer di ~50%.
#[derive(Debug, Clone)]
pub struct PidDriftCompensator {
    target_fill: f64,
    kp: f64,
    ki: f64,
    integral: f64,
    max_deviation: f64,
    last_ratio: f64,
}

impl PidDriftCompensator {
    pub fn new() -> Self {
        Self {
            target_fill: 0.5,
            // Gain kecil agar perubahan pitch tidak terdengar oleh telinga.
            kp: 0.008,
            ki: 0.0002,
            integral: 0.0,
            // Batas deviasi ±0.5% (5000 ppm); clock hardware umumnya < 100 ppm.
            max_deviation: 0.005,
            last_ratio: 1.0,
        }
    }

    /// Deviasi clock saat ini dalam parts-per-million (ppm).
    pub fn drift_ppm(&self) -> f64 {
        (self.last_ratio - 1.0) * 1_000_000.0
    }
}

impl Default for PidDriftCompensator {
    fn default() -> Self {
        Self::new()
    }
}

impl DriftCompensator for PidDriftCompensator {
    fn update(&mut self, fill_ratio: f32) -> f64 {
        let clamped_fill = (fill_ratio as f64).clamp(0.0, 1.0);
        // Jika buffer > 50% penuh, kita perlu membaca/mengonsumsi lebih cepat
        // (rasio output/input < 1.0 menghasilkan lebih sedikit sample output per
        // chunk input, atau > 1.0 tergantung arah; di sini kita pakai sebagai
        // faktor kecepatan konsumsi input: > 1.0 = konsumsi input lebih cepat).
        let error = clamped_fill - self.target_fill;

        // Deadband ±2% di sekitar 50% agar stabil saat steady-state.
        let effective_err = if error.abs() < 0.02 { 0.0 } else { error };
        self.integral = (self.integral + effective_err).clamp(-5.0, 5.0);

        let delta = (self.kp * effective_err + self.ki * self.integral)
            .clamp(-self.max_deviation, self.max_deviation);

        // Rasio rubato = out_rate / in_rate.
        // Bila buffer penuh (error > 0), kita ingin mengonsumsi lebih banyak input
        // untuk menghasilkan jumlah frame output yang sama -> ratio sedikit < 1.0.
        self.last_ratio = 1.0 - delta;
        self.last_ratio
    }
}

/// Resampler adaptif berbasis `rubato::FastFixedIn` dengan buffer preallocated.
pub struct AdaptiveResampler {
    resampler: FastFixedIn<f32>,
    channels: usize,
    chunk_size: usize,
    in_scratch: Vec<Vec<f32>>,
    out_scratch: Vec<Vec<f32>>,
    base_ratio: f64,
}

impl AdaptiveResampler {
    pub fn new(
        in_rate_hz: u32,
        out_rate_hz: u32,
        chunk_size: usize,
        channels: usize,
    ) -> Result<Self, AppError> {
        let ch = channels.max(1);
        let chunk = chunk_size.max(32);
        let base_ratio = out_rate_hz.max(1) as f64 / in_rate_hz.max(1) as f64;

        let resampler = FastFixedIn::<f32>::new(
            base_ratio,
            1.05, // izinkan variasi hingga ±5% untuk ASRC & drift
            PolynomialDegree::Linear,
            chunk,
            ch,
        )
        .map_err(|e| AppError::Internal(format!("gagal inisialisasi rubato ASRC: {e}")))?;

        let max_out = resampler.output_frames_max();
        let in_scratch = vec![vec![0.0f32; chunk]; ch];
        let out_scratch = vec![vec![0.0f32; max_out]; ch];

        Ok(Self {
            resampler,
            channels: ch,
            chunk_size: chunk,
            in_scratch,
            out_scratch,
            base_ratio,
        })
    }

    pub fn chunk_size(&self) -> usize {
        self.chunk_size
    }

    /// Proses satu chunk interleaved (`chunk_size * channels`) dengan rasio drift
    /// `drift_ratio` (~1.0), lalu salin hasilnya (interleaved) ke `out_interleaved`.
    pub fn process_interleaved(
        &mut self,
        in_interleaved: &[f32],
        drift_ratio: f64,
        out_interleaved: &mut Vec<f32>,
    ) -> Result<usize, AppError> {
        let frames = (in_interleaved.len() / self.channels).min(self.chunk_size);
        if frames < self.chunk_size {
            return Ok(0);
        }

        let target_ratio = self.base_ratio * drift_ratio.clamp(0.95, 1.05);
        self.resampler
            .set_resample_ratio(target_ratio, true)
            .map_err(|e| AppError::Internal(format!("gagal set rasio ASRC: {e}")))?;

        for frame_idx in 0..self.chunk_size {
            let base = frame_idx * self.channels;
            for ch in 0..self.channels {
                self.in_scratch[ch][frame_idx] = in_interleaved[base + ch];
            }
        }

        let (_in_frames, out_frames) = self
            .resampler
            .process_into_buffer(&self.in_scratch, &mut self.out_scratch, None)
            .map_err(|e| AppError::Internal(format!("error proses ASRC: {e}")))?;

        out_interleaved.clear();
        for frame_idx in 0..out_frames {
            for ch in 0..self.channels {
                out_interleaved.push(self.out_scratch[ch][frame_idx]);
            }
        }
        Ok(out_frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_compensator_stays_within_bounds() {
        let mut pid = PidDriftCompensator::new();
        assert!((pid.update(0.5) - 1.0).abs() < 1e-6);

        let high = pid.update(0.95);
        assert!(high < 1.0 && high >= 0.995);

        let low = pid.update(0.05);
        assert!(low > 1.0 && low <= 1.005);
    }

    #[test]
    fn adaptive_resampler_processes_48k_chunk() {
        let mut asrc = AdaptiveResampler::new(48_000, 48_000, 256, 1).unwrap();
        let input = vec![0.25f32; 256];
        let mut output = Vec::with_capacity(512);
        let out_frames = asrc.process_interleaved(&input, 1.0, &mut output).unwrap();
        assert!(out_frames > 0);
        assert_eq!(output.len(), out_frames);
    }
}
