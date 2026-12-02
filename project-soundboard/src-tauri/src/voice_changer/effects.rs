//! Model parameter efek + validasi. Ini data, bukan DSP: tidak ada
//! pemrosesan sinyal di sini. Bentuk JSON mengikuti contoh preset di
//! blueprint §8 (`{"type": "pitch_shift", "enabled": true, "semitones": -4}`).
//!
//! Batas nilai di bawah adalah USULAN AWAL dari scaffold (blueprint hanya
//! meminta "batas aman" tanpa angka) — sesuaikan setelah uji dengar.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::error::AppError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub enabled: bool,
    #[serde(flatten)]
    pub kind: EffectKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EffectKind {
    NoiseGate { threshold_db: f32 },
    PitchShift { semitones: f32 },
    Eq { profile: String },
    Compressor { ratio: f32 },
    Limiter { ceiling_db: f32 },
}

const THRESHOLD_DB: RangeInclusive<f32> = -80.0..=0.0;
const SEMITONES: RangeInclusive<f32> = -12.0..=12.0;
const RATIO: RangeInclusive<f32> = 1.0..=20.0;
const CEILING_DB: RangeInclusive<f32> = -20.0..=0.0;

fn check(name: &str, value: f32, range: &RangeInclusive<f32>) -> Result<(), AppError> {
    // NaN tidak pernah "contained", jadi ikut ditolak.
    if range.contains(&value) {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "{name}={value} di luar rentang {}..{}",
            range.start(),
            range.end()
        )))
    }
}

impl Effect {
    pub fn validate(&self) -> Result<(), AppError> {
        match &self.kind {
            EffectKind::NoiseGate { threshold_db } => check("threshold_db", *threshold_db, &THRESHOLD_DB),
            EffectKind::PitchShift { semitones } => check("semitones", *semitones, &SEMITONES),
            EffectKind::Compressor { ratio } => check("ratio", *ratio, &RATIO),
            EffectKind::Limiter { ceiling_db } => check("ceiling_db", *ceiling_db, &CEILING_DB),
            EffectKind::Eq { profile } => {
                let ok = !profile.is_empty()
                    && profile.len() <= 32
                    && profile.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if ok {
                    Ok(())
                } else {
                    Err(AppError::Validation("profil EQ tidak valid".into()))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blueprint_example_roundtrips() {
        let json = r#"[
          { "type": "noise_gate", "enabled": true, "threshold_db": -48 },
          { "type": "pitch_shift", "enabled": true, "semitones": -4 },
          { "type": "eq", "enabled": true, "profile": "radio" },
          { "type": "compressor", "enabled": true, "ratio": 3.0 },
          { "type": "limiter", "enabled": true, "ceiling_db": -1.0 }
        ]"#;
        let chain: Vec<Effect> = serde_json::from_str(json).unwrap();
        assert_eq!(chain.len(), 5);
        assert!(chain.iter().all(|e| e.validate().is_ok()));
    }

    #[test]
    fn out_of_range_and_nan_rejected() {
        let bad = Effect { enabled: true, kind: EffectKind::PitchShift { semitones: 40.0 } };
        assert!(bad.validate().is_err());
        let nan = Effect { enabled: true, kind: EffectKind::Compressor { ratio: f32::NAN } };
        assert!(nan.validate().is_err());
    }
}
