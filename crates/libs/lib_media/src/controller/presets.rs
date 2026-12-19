//! Сериализуемые пресеты `TestEngine` в компактном позиционном MessagePack (`rmp-serde`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::engine::NodeId;
use crate::{Error, Result};

use super::SchemaSnapshot;

/// Границы sanity-проверок для пресета.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SanityBounds {
    pub max_abs_sample: f32,
    pub max_rms_jump: f32,
    pub check_monotonic_ts: bool,
}

/// Ожидания, проверяемые `TestSession` (в release `check` — no-op).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Expectations {
    #[serde(default)]
    pub sanity_bounds: SanityBounds,
    #[serde(default)]
    pub golden_values: Vec<(NodeId, Vec<f32>)>,
    #[serde(default)]
    pub cost_budget_ns: HashMap<NodeId, u64>,
}

impl Expectations {
    #[inline]
    pub fn check(&self) -> Result<()> {
        #[cfg(not(debug_assertions))]
        {
            let _ = self;
            Ok(())
        }
        #[cfg(debug_assertions)]
        {
            if self.sanity_bounds.max_abs_sample < 0.0 {
                return Err(Error::Preset(
                    "sanity_bounds.max_abs_sample must be >= 0".into(),
                ));
            }
            Ok(())
        }
    }
}

/// Пресет диагностики: дифф графа (Tap-ветка) + набор ожиданий.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub diff: SchemaSnapshot,
    #[serde(default)]
    pub expectations: Expectations,
}

impl Preset {
    /// Сериализует пресет в компактный позиционный MessagePack.
    pub fn to_msgpack(&self) -> Result<Vec<u8>> {
        rmp_serde::to_vec(self).map_err(|e| Error::Preset(format!("rmp-serde encode failed: {e}")))
    }

    /// Десериализует пресет из компактного позиционного MessagePack.
    pub fn from_msgpack(bytes: &[u8]) -> Result<Self> {
        rmp_serde::from_slice(bytes)
            .map_err(|e| Error::Preset(format!("rmp-serde decode failed: {e}")))
    }
}

/// Каталог пресетов: `VOXY_PRESETS_DIR` либо `tests/presets`.
pub fn presets_dir() -> PathBuf {
    std::env::var_os("VOXY_PRESETS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tests/presets"))
}

/// Загружает пресет `<presets_dir>/<name>.msgpack`.
pub fn load_preset(name: &str) -> Result<Preset> {
    let file_name = if name.ends_with(".msgpack") {
        name.to_string()
    } else {
        format!("{name}.msgpack")
    };
    let path = presets_dir().join(file_name);
    load_preset_from_path(&path)
}

pub fn load_preset_from_path(path: &Path) -> Result<Preset> {
    let bytes = fs::read(path)
        .map_err(|e| Error::Preset(format!("failed to read {}: {e}", path.display())))?;
    Preset::from_msgpack(&bytes)
}

pub fn save_preset_to_path(preset: &Preset, path: &Path) -> Result<()> {
    let bytes = preset.to_msgpack()?;
    fs::write(path, bytes)
        .map_err(|e| Error::Preset(format!("failed to write {}: {e}", path.display())))
}
