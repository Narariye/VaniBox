//! Preset Voice Changer Phase 2 (blueprint §4.3, §8):
//! Seed preset bawaan (`Natural`, `Deep`, `High`, `Robot`, `Radio`, `Monster`,
//! `Chipmunk`) serta CRUD preset di SQLite (`voice_presets` + `voice_effects`).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{
    error::AppError,
    voice_changer::{
        dsp::VoiceChainConfig,
        effects::{Effect, EffectKind},
    },
};

pub const BUILTIN_PRESET_NAMES: [&str; 9] = [
    "Natural", "Female", "Male", "Deep", "High", "Robot", "Radio", "Monster", "Chipmunk",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoicePreset {
    pub id: String,
    pub name: String,
    pub is_builtin: bool,
    pub is_favorite: bool,
    pub input_gain_db: f32,
    pub output_gain_db: f32,
    pub wet_mix: f32,
    pub effects: Vec<Effect>,
}

impl From<&VoicePreset> for VoiceChainConfig {
    fn from(p: &VoicePreset) -> Self {
        Self {
            input_gain_db: p.input_gain_db,
            output_gain_db: p.output_gain_db,
            wet_mix: p.wet_mix,
            effects: p.effects.clone(),
        }
    }
}

fn effect_type_str(kind: &EffectKind) -> &'static str {
    match kind {
        EffectKind::NoiseGate { .. } => "noise_gate",
        EffectKind::PitchShift { .. } => "pitch_shift",
        EffectKind::Eq { .. } => "eq",
        EffectKind::Compressor { .. } => "compressor",
        EffectKind::Limiter { .. } => "limiter",
    }
}

fn builtin_definitions() -> Vec<VoicePreset> {
    vec![
        VoicePreset {
            id: "builtin-natural".into(),
            name: "Natural".into(),
            is_builtin: true,
            is_favorite: true,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -50.0 } },
                Effect { enabled: false, kind: EffectKind::PitchShift { semitones: 0.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "warm".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 2.5 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-wanita".into(),
            name: "Female".into(),
            is_builtin: true,
            is_favorite: true,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -48.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: 4.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "bright".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 2.8 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-pria".into(),
            name: "Male".into(),
            is_builtin: true,
            is_favorite: true,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -48.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: -3.5 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "warm".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 2.8 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-deep".into(),
            name: "Deep".into(),
            is_builtin: true,
            is_favorite: false,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -48.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: -4.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "deep".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 3.0 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-high".into(),
            name: "High".into(),
            is_builtin: true,
            is_favorite: false,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -48.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: 4.5 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "bright".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 3.0 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-robot".into(),
            name: "Robot".into(),
            is_builtin: true,
            is_favorite: false,
            input_gain_db: 2.0,
            output_gain_db: -1.0,
            wet_mix: 0.9,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -45.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: -2.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "radio".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 8.0 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -2.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-radio".into(),
            name: "Radio".into(),
            is_builtin: true,
            is_favorite: true,
            input_gain_db: 1.5,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -46.0 } },
                Effect { enabled: false, kind: EffectKind::PitchShift { semitones: 0.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "radio".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 5.0 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-monster".into(),
            name: "Monster".into(),
            is_builtin: true,
            is_favorite: false,
            input_gain_db: 1.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -46.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: -8.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "deep".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 4.5 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
        VoicePreset {
            id: "builtin-chipmunk".into(),
            name: "Chipmunk".into(),
            is_builtin: true,
            is_favorite: false,
            input_gain_db: 0.0,
            output_gain_db: 0.0,
            wet_mix: 1.0,
            effects: vec![
                Effect { enabled: true, kind: EffectKind::NoiseGate { threshold_db: -48.0 } },
                Effect { enabled: true, kind: EffectKind::PitchShift { semitones: 9.0 } },
                Effect { enabled: true, kind: EffectKind::Eq { profile: "bright".into() } },
                Effect { enabled: true, kind: EffectKind::Compressor { ratio: 3.5 } },
                Effect { enabled: true, kind: EffectKind::Limiter { ceiling_db: -1.0 } },
            ],
        },
    ]
}

fn insert_preset_tx(tx: &rusqlite::Transaction<'_>, preset: &VoicePreset) -> Result<(), AppError> {
    for fx in &preset.effects {
        fx.validate()?;
    }
    tx.execute(
        "INSERT INTO voice_presets (id, name, is_builtin, is_favorite, input_gain_db, output_gain_db, wet_mix)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            preset.id,
            preset.name.trim(),
            if preset.is_builtin { 1 } else { 0 },
            if preset.is_favorite { 1 } else { 0 },
            preset.input_gain_db as f64,
            preset.output_gain_db as f64,
            preset.wet_mix.clamp(0.0, 1.0) as f64,
        ],
    )?;

    for (pos, fx) in preset.effects.iter().enumerate() {
        let fx_id = uuid::Uuid::new_v4().to_string();
        let json = serde_json::to_string(fx)
            .map_err(|e| AppError::Internal(format!("gagal serialize effect: {e}")))?;
        tx.execute(
            "INSERT INTO voice_effects (id, preset_id, position, type, enabled, params_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                fx_id,
                preset.id,
                pos as i64,
                effect_type_str(&fx.kind),
                if fx.enabled { 1 } else { 0 },
                json,
            ],
        )?;
    }
    Ok(())
}

/// Seed preset bawaan secara idempoten (hanya menambahkan yang belum ada).
pub fn seed_builtins(conn: &mut Connection) -> Result<(), AppError> {
    let tx = conn.transaction()?;
    for preset in builtin_definitions() {
        let exists: Option<String> = tx
            .query_row(
                "SELECT id FROM voice_presets WHERE id = ?1",
                params![preset.id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            insert_preset_tx(&tx, &preset)?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn load_effects(conn: &Connection, preset_id: &str) -> Result<Vec<Effect>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT params_json FROM voice_effects WHERE preset_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map(params![preset_id], |r| r.get::<_, String>(0))?;
    let mut effects = Vec::new();
    for row in rows {
        let json = row?;
        let fx: Effect = serde_json::from_str(&json)
            .map_err(|e| AppError::Internal(format!("korup params_json effect: {e}")))?;
        effects.push(fx);
    }
    Ok(effects)
}

pub fn list_presets(conn: &Connection) -> Result<Vec<VoicePreset>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, is_builtin, is_favorite, input_gain_db, output_gain_db, wet_mix
         FROM voice_presets
         ORDER BY is_builtin DESC, name ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)? != 0,
            r.get::<_, i64>(3)? != 0,
            r.get::<_, f64>(4)? as f32,
            r.get::<_, f64>(5)? as f32,
            r.get::<_, f64>(6)? as f32,
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, name, is_builtin, is_favorite, input_gain_db, output_gain_db, wet_mix) = row?;
        let effects = load_effects(conn, &id)?;
        out.push(VoicePreset {
            id,
            name,
            is_builtin,
            is_favorite,
            input_gain_db,
            output_gain_db,
            wet_mix,
            effects,
        });
    }
    Ok(out)
}

pub fn get_preset(conn: &Connection, preset_id: &str) -> Result<VoicePreset, AppError> {
    let row = conn
        .query_row(
            "SELECT id, name, is_builtin, is_favorite, input_gain_db, output_gain_db, wet_mix
             FROM voice_presets WHERE id = ?1",
            params![preset_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                    r.get::<_, i64>(3)? != 0,
                    r.get::<_, f64>(4)? as f32,
                    r.get::<_, f64>(5)? as f32,
                    r.get::<_, f64>(6)? as f32,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| AppError::NotFound(format!("preset {preset_id}")))?;

    let effects = load_effects(conn, &row.0)?;
    Ok(VoicePreset {
        id: row.0,
        name: row.1,
        is_builtin: row.2,
        is_favorite: row.3,
        input_gain_db: row.4,
        output_gain_db: row.5,
        wet_mix: row.6,
        effects,
    })
}

pub fn save_custom_preset(
    conn: &mut Connection,
    name: &str,
    input_gain_db: f32,
    output_gain_db: f32,
    wet_mix: f32,
    effects: Vec<Effect>,
) -> Result<VoicePreset, AppError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(AppError::Validation("nama preset tidak boleh kosong".into()));
    }
    let preset = VoicePreset {
        id: uuid::Uuid::new_v4().to_string(),
        name: clean.to_string(),
        is_builtin: false,
        is_favorite: false,
        input_gain_db: input_gain_db.clamp(-24.0, 24.0),
        output_gain_db: output_gain_db.clamp(-24.0, 24.0),
        wet_mix: wet_mix.clamp(0.0, 1.0),
        effects,
    };
    let tx = conn.transaction()?;
    insert_preset_tx(&tx, &preset)?;
    tx.commit()?;
    Ok(preset)
}

pub fn delete_preset(conn: &Connection, preset_id: &str) -> Result<(), AppError> {
    let is_builtin: Option<i64> = conn
        .query_row(
            "SELECT is_builtin FROM voice_presets WHERE id = ?1",
            params![preset_id],
            |r| r.get(0),
        )
        .optional()?;
    match is_builtin {
        None => Err(AppError::NotFound(format!("preset {preset_id}"))),
        Some(1) => Err(AppError::Validation(
            "preset bawaan tidak dapat dihapus".into(),
        )),
        Some(_) => {
            conn.execute("DELETE FROM voice_presets WHERE id = ?1", params![preset_id])?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::db;

    #[test]
    fn seed_builtins_is_idempotent_and_crud_works() {
        let mut conn = db::open_in_memory();
        seed_builtins(&mut conn).unwrap();
        seed_builtins(&mut conn).unwrap();

        let presets = list_presets(&conn).unwrap();
        assert_eq!(presets.len(), BUILTIN_PRESET_NAMES.len());

        let custom = save_custom_preset(
            &mut conn,
            "My Voice",
            1.5,
            -0.5,
            0.8,
            vec![Effect {
                enabled: true,
                kind: EffectKind::PitchShift { semitones: -3.0 },
            }],
        )
        .unwrap();
        assert!(!custom.is_builtin);
        assert_eq!(list_presets(&conn).unwrap().len(), BUILTIN_PRESET_NAMES.len() + 1);

        assert!(delete_preset(&conn, "builtin-natural").is_err());
        delete_preset(&conn, &custom.id).unwrap();
        assert_eq!(list_presets(&conn).unwrap().len(), BUILTIN_PRESET_NAMES.len());
    }
}
