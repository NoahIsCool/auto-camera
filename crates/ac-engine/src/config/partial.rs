//! The `tracker` and `framing` tables: partial tables over another crate's
//! defaults.
//!
//! Their types, [`ac_vision::TemplateTrackerConfig`] and [`FramerConfig`],
//! belong to the crates that use them and have many tuning keys, so a config
//! file gives only the keys it changes. [`partial`] overlays those keys on
//! the serialized default and deserializes the result; a key the default
//! does not have is an error, so a typo cannot pass as a setting. The
//! tracker's type checks itself; [`validate_framing`] checks the framing
//! table, whose type has no check of its own.

use ac_framing::FramerConfig;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer, Serialize};

/// Deserializes a partial table onto `T::default()`, rejecting unknown keys.
pub(super) fn partial<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Serialize + DeserializeOwned + Default,
{
    let patch = serde_json::Value::deserialize(deserializer)?;
    merge_onto_default(patch).map_err(D::Error::custom)
}

/// Overlays the keys of `patch` on the serialized default of `T`. A value
/// that is refused is named by its key where the patch itself shows which
/// it is: a number that is none (a file's `nan` or `inf`, which reads as
/// null here and is a setting of no key), or the first value of another
/// kind than the default it replaces.
fn merge_onto_default<T>(patch: serde_json::Value) -> Result<T, String>
where
    T: Serialize + DeserializeOwned + Default,
{
    let mut base = serde_json::to_value(T::default()).map_err(|e| e.to_string())?;
    let (serde_json::Value::Object(fields), serde_json::Value::Object(patch)) = (&mut base, patch)
    else {
        return Err("expected a table".into());
    };
    let mut odd = None;
    for (key, value) in patch {
        let Some(default) = fields.get(&key) else {
            return Err(format!("unknown field `{key}`"));
        };
        if value.is_null() {
            return Err(format!(
                "`{key}` is given a number that is none (`nan` or `inf`)"
            ));
        }
        if odd.is_none() && std::mem::discriminant(default) != std::mem::discriminant(&value) {
            odd = Some(key.clone());
        }
        fields.insert(key, value);
    }
    serde_json::from_value(base).map_err(|e| match odd {
        Some(key) => format!("`{key}`: {e}"),
        None => e.to_string(),
    })
}

/// Checks that every framing parameter is a positive finite number, but
/// for three that may also be zero: `max_follow_speed` (a camera that
/// carries nothing of its subject's pace), and `max_pan_accel` and
/// `max_zoom_accel` (no cap on what a camera picks up).
pub(super) fn validate_framing(f: &FramerConfig) -> Result<(), String> {
    let values = [
        ("pan_half_life", f.pan_half_life),
        ("zoom_half_life", f.zoom_half_life),
        ("max_pan_speed", f.max_pan_speed),
        ("max_zoom_speed", f.max_zoom_speed),
        ("dead_zone_x", f.dead_zone_x),
        ("dead_zone_y", f.dead_zone_y),
        ("dead_zone_zoom", f.dead_zone_zoom),
        ("head_half_life", f.head_half_life),
    ];
    for (name, v) in values {
        if !(v.is_finite() && v > 0.0) {
            return Err(format!("framing.{name} must be a positive number, got {v}"));
        }
    }
    let or_zero = [
        ("max_follow_speed", f.max_follow_speed),
        ("max_pan_accel", f.max_pan_accel),
        ("max_zoom_accel", f.max_zoom_accel),
    ];
    for (name, v) in or_zero {
        if !(v.is_finite() && v >= 0.0) {
            return Err(format!(
                "framing.{name} must be zero or a positive number, got {v}"
            ));
        }
    }
    Ok(())
}
