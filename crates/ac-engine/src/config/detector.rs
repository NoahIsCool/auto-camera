//! The `[detector]` table: the open-vocabulary detector used for discovery
//! on every source.
//!
//! The table is tagged by `kind`: `"none"`, `"synthetic"`, `"owl"` or
//! `"sidecar"` (whose keys are [`SidecarSettings`]). Besides holding the
//! settings, [`DetectorSettings`] answers what the rest of the engine needs
//! to know about the detector, read from its kind and never from a model
//! name: the lowest score its detections carry
//! ([`DetectorSettings::score_floor`]), whether one process serves every
//! source ([`DetectorSettings::is_shared`]), whether it sees actions
//! ([`DetectorSettings::sees_actions`]) and whether its passes also look
//! at tiles ([`DetectorSettings::looks_at_tiles`]).
//!
//! # Tiles
//!
//! OWLv2's `tiles` key says whether a pass also looks at magnified tiles of
//! a wide frame (`ac_vision::owl::tiles`): `"auto"` or `"off"`. A table
//! without the key is read as `"auto"`, so studio files written before the
//! key existed gain it: small and distant subjects are found, at one more
//! inference per tile (three per pass instead of one for a 16:9 source).
//! Any other value fails the load with a message naming the key
//! ([`read_tiles`]). The synthetic and sidecar kinds have no such key: with
//! them it is an unknown field, like any typo. (`"none"` reads no key at
//! all, so it does not notice this one either.)

use std::path::PathBuf;

use ac_vision::owl::tiles::Tiling;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::SidecarSettings;

/// Default score of the synthetic detector.
fn default_score() -> f32 {
    0.9
}

/// Reads OWLv2's `tiles` key: `"auto"` or `"off"`, or nothing (JSON's
/// `null`) for a key left out.
///
/// Written by hand for its error. The `[detector]` table is told apart by
/// its `kind`, so serde reads the whole table before any of its keys, and
/// an error in a key is then reported at the table's first line, not at
/// the key's. The message therefore names the key itself and says what it
/// takes and what it found.
fn read_tiles<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Tiling>, D::Error> {
    match Option::<Value>::deserialize(deserializer)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(mode)) if mode == "auto" => Ok(Some(Tiling::Auto)),
        Some(Value::String(mode)) if mode == "off" => Ok(Some(Tiling::Off)),
        Some(other) => Err(D::Error::custom(format!(
            "detector.tiles must be \"auto\" or \"off\", not {other}"
        ))),
    }
}

/// The open-vocabulary detector used for discovery on every source.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DetectorSettings {
    /// No detector: only wide shots and operator reacquires.
    #[default]
    None,
    /// Ground truth of synthetic sources, answering every query with every
    /// moving box. For demos and tests without a model.
    Synthetic {
        /// Score given to every box.
        #[serde(default = "default_score")]
        score: f32,
    },
    /// OWLv2 / OWL-ViT through ONNX Runtime (needs the `onnx` feature).
    Owl {
        /// The combined graph, or the image detector when `text_encoder` is set.
        model: PathBuf,
        /// Text encoder of a split export.
        #[serde(default)]
        text_encoder: Option<PathBuf>,
        /// `tokenizer.json` of the model.
        tokenizer: PathBuf,
        /// Model input side (960 for OWLv2 base).
        #[serde(default)]
        input_size: Option<u32>,
        /// Score threshold for every query.
        #[serde(default)]
        score_threshold: Option<f32>,
        /// Use the platform's accelerator (the default): CoreML on macOS,
        /// CUDA on a build with the `cuda` feature. `false` runs on the CPU.
        #[serde(default)]
        use_coreml: Option<bool>,
        /// Return whole people chosen by each prompt (the default) instead
        /// of the prompt's own boxes; see `ac_vision::matching`.
        #[serde(default)]
        people_first: Option<bool>,
        /// Lowest "a person" score kept when matching people first.
        #[serde(default)]
        person_threshold: Option<f32>,
        /// Whether a pass also looks at magnified tiles of a wide frame,
        /// which finds small and distant subjects at one more inference
        /// per tile: `"auto"` (also when the key is absent) or `"off"`.
        /// See "Tiles" in the module docs.
        #[serde(default, deserialize_with = "read_tiles")]
        tiles: Option<Tiling>,
    },
    /// A detector in its own process (SAM 3.1 on MLX first), started once
    /// and shared by every source; see [`SidecarSettings`].
    Sidecar(SidecarSettings),
}

impl DetectorSettings {
    /// The lowest score this detector's detections can carry, for the
    /// subject store's floor to follow when it is below the store's
    /// default, which would otherwise silently drop them:
    ///
    /// * OWL matching people first scores everyone and described-person
    ///   prompts on the person scale (default 0.15; see
    ///   `ac_vision::matching`);
    /// * the sidecar returns boxes down to its `score_threshold`.
    pub fn score_floor(&self) -> Option<f32> {
        match self {
            DetectorSettings::Owl {
                people_first,
                person_threshold,
                ..
            } if people_first.unwrap_or(true) => Some(
                person_threshold
                    .unwrap_or(ac_vision::matching::MatchParams::default().person_threshold),
            ),
            DetectorSettings::Sidecar(s) => Some(s.score_threshold),
            _ => None,
        }
    }

    /// True when one detector process serves every source, one pass at a
    /// time (the sidecar), so the engine keeps one request in flight for
    /// the whole studio instead of one per source (see `crate::core`).
    pub fn is_shared(&self) -> bool {
        matches!(self, DetectorSettings::Sidecar(_))
    }

    /// True when the detector sees what a person is doing, not only people
    /// and objects, so a role whose phrase names an action
    /// ([`ac_core::RoleNeeds::Action`]) needs no notice
    /// ([`crate::queries`]). This is the one capability of the design's
    /// contract (Phase 2, "Capability contract"; §4.2: each role "carries a
    /// `needs` tag ..., and the UI warns when the chosen model lacks the
    /// capability") that the engine reads so far, and it reads it from the
    /// detector's kind, never from a model name:
    ///
    /// * the sidecar runs SAM 3.1, which found the speaker for "a person
    ///   speaking" with no false subjects (`sam31-vs-owlv2.md`); until a
    ///   sidecar's hello declares capabilities, every sidecar is taken to
    ///   see actions;
    /// * OWLv2 boxes people and objects: "a person speaking" picked every
    ///   person (benchmark B0);
    /// * the synthetic detector gives every query every box, and no
    ///   detector sees nothing.
    pub fn sees_actions(&self) -> bool {
        matches!(self, DetectorSettings::Sidecar(_))
    }

    /// True when a pass also looks at magnified tiles of a wide frame:
    /// OWLv2 whose `tiles` key is not `"off"`, so also a table without
    /// the key (see "Tiles" in the module docs). Such a pass is about
    /// three looks instead of one, and the switch that turns the tiles
    /// off is then the first way to make a slow detector faster, which
    /// its alarms say ([`crate::alarms`]). This is the setting, not what
    /// one frame gets: a small or narrow frame is not tiled either way.
    pub fn looks_at_tiles(&self) -> bool {
        matches!(self, DetectorSettings::Owl { tiles, .. } if *tiles != Some(Tiling::Off))
    }

    /// Checks scores and sizes, failing on the first of [`Self::problems`].
    pub fn validate(&self) -> Result<(), String> {
        self.problems().into_iter().next().map_or(Ok(()), Err)
    }

    /// Every score and size out of range, each message naming its key.
    pub fn problems(&self) -> Vec<String> {
        match self {
            DetectorSettings::None => Vec::new(),
            DetectorSettings::Synthetic { score } => {
                if *score > 0.0 && *score <= 1.0 {
                    Vec::new()
                } else {
                    vec![format!("detector.score {score} must be in (0, 1]")]
                }
            }
            DetectorSettings::Owl {
                input_size,
                score_threshold,
                person_threshold,
                ..
            } => {
                let mut out = Vec::new();
                if input_size.is_some_and(|s| !(32..=4096).contains(&s)) {
                    out.push("detector.input_size must be in 32..=4096".into());
                }
                if score_threshold.is_some_and(|t| !(0.0..=1.0).contains(&t)) {
                    out.push("detector.score_threshold must be in 0..=1".into());
                }
                if person_threshold.is_some_and(|t| !(0.0..=1.0).contains(&t)) {
                    out.push("detector.person_threshold must be in 0..=1".into());
                }
                out
            }
            DetectorSettings::Sidecar(s) => s.problems(),
        }
    }
}
