//! What [`super::OnnxOwlDetector`] is told: where the exported graphs are,
//! what their tensors are called, and its tuning.
//!
//! Nothing here touches ONNX Runtime; the types are plain values, checked by
//! [`OwlConfig::validate`] before a graph is loaded. The defaults are OWLv2
//! base's 960 px input, people first, and a pass that also looks at the tiles
//! of a wide frame ([`crate::owl::tiles`]). The crate README says what was
//! measured with them on a real export, and that tiled passes have not been.

use std::collections::HashMap;
use std::path::PathBuf;

use ac_core::QueryId;

use crate::error::VisionError;
use crate::matching::{MIN_KEEP, MatchParams};
use crate::owl::OWL_MAX_TOKENS;
use crate::owl::tiles::Tiling;

/// Where the exported graphs are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwlModel {
    /// One graph taking token ids and pixels.
    Combined {
        /// Path of the `.onnx` file.
        model: PathBuf,
    },
    /// A text encoder plus an image detector that takes query embeddings.
    Split {
        /// Path of the text encoder `.onnx` file.
        text_encoder: PathBuf,
        /// Path of the detector `.onnx` file.
        detector: PathBuf,
    },
}

/// Tensor names in the exported graphs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwlTensorNames {
    /// Token ids, `[queries, tokens]` `i64`.
    pub input_ids: String,
    /// Attention mask, `[queries, tokens]` `i64`.
    pub attention_mask: String,
    /// Normalized image, `[1, 3, side, side]` `f32`.
    pub pixel_values: String,
    /// Detector input of the split layout, `[1, queries, dim]` `f32`.
    pub query_embeds: String,
    /// Text encoder output of the split layout, `[queries, dim]` `f32`.
    pub text_embeds: String,
    /// Logits, `[1, patches, queries]` `f32`.
    pub logits: String,
    /// Boxes, `[1, patches, 4]` `f32` as `(cx, cy, w, h)`.
    pub pred_boxes: String,
}

impl Default for OwlTensorNames {
    fn default() -> Self {
        Self {
            input_ids: "input_ids".into(),
            attention_mask: "attention_mask".into(),
            pixel_values: "pixel_values".into(),
            query_embeds: "query_embeds".into(),
            text_embeds: "text_embeds".into(),
            logits: "logits".into(),
            pred_boxes: "pred_boxes".into(),
        }
    }
}

/// Tuning for [`super::OnnxOwlDetector`].
#[derive(Debug, Clone, PartialEq)]
pub struct OwlConfig {
    /// Side of the square model input: 960 for OWLv2 base, 1008 for large, 768 for OWL-ViT B/32.
    pub input_size: u32,
    /// Token positions per query.
    pub max_tokens: usize,
    /// Padding token id; `None` uses the tokenizer's `!` (OWL's pad token), else 0.
    pub pad_token_id: Option<u32>,
    /// Score threshold for queries without their own (default 0.3). With
    /// `people_first` it applies to the object a prompt names; everyone and
    /// described-person prompts use `person_threshold` (see
    /// [`crate::matching`]).
    pub score_threshold: f32,
    /// Per-query score thresholds.
    pub query_thresholds: HashMap<QueryId, f32>,
    /// IoU above which a lower-scored box of the same query is suppressed.
    pub nms_iou: f64,
    /// Largest number of detections kept per query. The default, 48, is
    /// above the most subjects a store can hold of one query (32: sixteen
    /// slots and as many set aside), so that a store full of hidden
    /// audience heads and screen photos never pushes the performer who
    /// scores below them out of the pass before the store sees them.
    pub max_per_query: usize,
    /// Try the platform's accelerator: CoreML on macOS, CUDA on a build
    /// with the `cuda` feature (`coreml` module docs).
    pub use_coreml: bool,
    /// Intra-op CPU threads; `None` lets ONNX Runtime decide.
    pub intra_threads: Option<usize>,
    /// Most prompts kept in the tokenization/embedding caches.
    pub max_cached_prompts: usize,
    /// Tensor names in the graphs.
    pub names: OwlTensorNames,
    /// Return whole people chosen by each prompt instead of the prompt's
    /// own boxes ([`crate::matching`]).
    pub people_first: bool,
    /// The prompt that finds people when `people_first` is set.
    pub person_prompt: String,
    /// Lowest person score kept when `people_first` is set, and the
    /// threshold of everyone and described-person prompts without their own.
    pub person_threshold: f32,
    /// Fraction of the smaller of an object's and a person's box that must
    /// lie inside the other for the person to be chosen, when `people_first`
    /// is set.
    pub min_overlap: f64,
    /// Whether a pass also looks at magnified tiles of a wide frame, which
    /// finds small and distant subjects at one more inference per tile
    /// ([`crate::owl::tiles`]). On ([`Tiling::Auto`]) by default.
    pub tiles: Tiling,
    /// How far under its threshold a box is still handed over as faint
    /// ([`crate::Seen`]): down to the threshold times this, from
    /// [`MIN_KEEP`] to 1. At 1 a pass has no faint boxes
    /// ([`crate::matching`], "Faint boxes").
    pub keep: f32,
}

impl Default for OwlConfig {
    fn default() -> Self {
        let matching = MatchParams::default();
        Self {
            input_size: 960,
            max_tokens: OWL_MAX_TOKENS,
            pad_token_id: None,
            score_threshold: matching.object_threshold,
            query_thresholds: HashMap::new(),
            nms_iou: 0.3,
            max_per_query: 48,
            use_coreml: true,
            intra_threads: None,
            max_cached_prompts: 256,
            names: OwlTensorNames::default(),
            people_first: true,
            person_prompt: matching.person_prompt,
            person_threshold: matching.person_threshold,
            min_overlap: matching.min_overlap,
            tiles: Tiling::Auto,
            keep: matching.keep,
        }
    }
}

impl OwlConfig {
    /// Checks that every value is in range.
    pub fn validate(&self) -> Result<(), VisionError> {
        let unit = |v: f32| (0.0..=1.0).contains(&v);
        let ok = self.input_size >= 16
            && self.max_tokens >= 2
            && unit(self.score_threshold)
            && self.query_thresholds.values().all(|&t| unit(t))
            && (0.0..=1.0).contains(&self.nms_iou)
            && self.max_per_query >= 1
            && self.max_cached_prompts >= 1
            && unit(self.person_threshold)
            && self.min_overlap > 0.0
            && self.min_overlap <= 1.0
            && !self.person_prompt.trim().is_empty()
            && (MIN_KEEP..=1.0).contains(&self.keep);
        if ok {
            Ok(())
        } else {
            Err(VisionError::InvalidConfig(format!(
                "out-of-range OWL configuration: {self:?}"
            )))
        }
    }
}
