//! OWLv2 / OWL-ViT open-vocabulary detection through ONNX Runtime.
//!
//! Compiled with the `onnx` feature. [`OnnxOwlDetector`] tokenizes prompts
//! with the model's CLIP tokenizer (`tokenizer.json`), preprocesses the frame
//! and decodes the outputs with the pure functions in [`crate::owl`], so only
//! the runtime calls live here.
//!
//! A pass is [`crate::owl::pass::run`] with the session as its model: one
//! inference on the whole frame and, for a wide frame unless
//! [`OwlConfig::tiles`] is off, one more on each magnified tile of it
//! ([`crate::owl::tiles`]), merged by one NMS. The text side is prepared once
//! per pass and fed to every one of those inferences by reference, and the
//! input and output buffers are reused from view to view and pass to pass.
//!
//! Two export layouts are supported (see the crate README for how to make
//! them):
//!
//! * [`OwlModel::Combined`]: one graph with inputs `input_ids`,
//!   `attention_mask` and `pixel_values` and outputs `logits` and `pred_boxes`,
//!   as produced by `optimum-cli export onnx --task zero-shot-object-detection`.
//!   The text tower runs with every inference; tokenizations are cached per
//!   prompt.
//! * [`OwlModel::Split`]: a text encoder (`input_ids`, `attention_mask` ->
//!   `text_embeds`) and an image detector (`pixel_values`, `query_embeds` ->
//!   `logits`, `pred_boxes`). Text embeddings are cached per normalized prompt,
//!   so steady-state detection runs only the image side.
//!
//! By default (`OwlConfig::people_first`) the detector returns whole people
//! (`Extent::Person`): each pass asks for people and the prompts' objects, and
//! [`crate::matching`] picks, per prompt, the people holding its object, from
//! the merged detections of the pass, so someone found only in a tile is
//! still matched with what they hold. With `people_first` off it returns each
//! prompt's own boxes (`Extent::Object`).
//!
//! A pass also hands over its faint boxes ([`Detector::see`]): the model's
//! outputs are decoded down to each query's keep floor (`OwlConfig::keep`
//! times its threshold), and [`crate::matching`] says which of the boxes
//! were found and which are faint. What is found is the same as without
//! them: duplicate boxes are suppressed best first, so a box under a
//! threshold never costs one above it its place.
//!
//! The execution provider is CoreML on macOS when the loaded ONNX Runtime has
//! it, CUDA on a build with the `cuda` feature, and the CPU elsewhere; the
//! `coreml` submodule says how each is set up, where CoreML's compiled model
//! is cached, and why a `cuda` build never runs on the CPU unasked.
//!
//! Status: the tests here run against synthetic graphs with the documented
//! names and shapes. The crate README records what was run against a real
//! OWLv2 export on a Mac, one inference per pass. Tiled passes have not been
//! run against one: what they find on a real stage and how long they take
//! there are not yet measured.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use ac_media::VideoFrame;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::{Session, SessionOutputs};
use ort::value::{Tensor, TensorRef};
use tokenizers::Tokenizer;

mod config;
mod coreml;

pub use config::{OwlConfig, OwlModel, OwlTensorNames};

use crate::api::{Detection, Detector, PromptQuery, Seen};
use crate::error::VisionError;
use crate::matching::{MatchParams, MatchPlan, floors, split};
use crate::owl::pass::{self, RawOutputs, Scratch};
use crate::owl::{DecodeParams, normalize_prompt, pack_tokens};
use coreml::{
    cache_in_use, execution_providers, no_accelerator, provider_hint, provider_name,
    with_cache_hint,
};

/// The loaded graphs.
enum Graphs {
    /// One graph for text and image.
    Combined(Session),
    /// Text encoder and image detector.
    Split {
        /// Text encoder.
        text: Session,
        /// Image detector.
        detector: Session,
    },
}

/// The text side of one pass: built once, then fed to every inference of
/// the pass by reference.
enum TextInputs {
    /// Packed tokens for the combined graph, whose text tower runs with
    /// every image.
    Tokens {
        /// Token ids, `[queries, tokens]`.
        ids: Tensor<i64>,
        /// Attention mask, `[queries, tokens]`.
        mask: Tensor<i64>,
    },
    /// The queries' cached embeddings, `[1, queries, dim]`, for the split
    /// layout's detector.
    Embeds(Tensor<f32>),
}

/// OWLv2 / OWL-ViT detector on ONNX Runtime; see the [module docs](self).
pub struct OnnxOwlDetector {
    /// Tuning.
    config: OwlConfig,
    /// Loaded graphs.
    graphs: Graphs,
    /// CLIP tokenizer.
    tokenizer: Tokenizer,
    /// Padding token id.
    pad_id: u32,
    /// Name of the execution provider in use.
    provider: &'static str,
    /// Token ids per normalized prompt.
    tokens: HashMap<String, Vec<u32>>,
    /// Text embeddings per normalized prompt (split layout).
    embeddings: HashMap<String, Vec<f32>>,
    /// The input and output buffers, reused by every view of every pass.
    scratch: Scratch,
}

impl std::fmt::Debug for OnnxOwlDetector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnnxOwlDetector")
            .field("provider", &self.provider)
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Wraps a runtime error.
fn model_err(e: impl std::fmt::Display) -> VisionError {
    VisionError::Model(e.to_string())
}

/// Loads one graph and checks that it has the expected inputs.
fn load_session(
    path: &Path,
    inputs: &[&str],
    provider: &str,
    threads: Option<usize>,
) -> Result<Session, VisionError> {
    if !path.is_file() {
        return Err(VisionError::ModelNotFound(path.to_path_buf()));
    }
    // ONNX Runtime keys CoreML's compiled-model cache on the path, so spell
    // it the same way however the caller did.
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut builder = Session::builder()
        .map_err(model_err)?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(model_err)?;
    if let Some(n) = threads {
        builder = builder.with_intra_threads(n).map_err(model_err)?;
    }
    let eps = execution_providers(provider, path);
    if !eps.is_empty() {
        builder = builder
            .with_execution_providers(eps)
            .map_err(|e| VisionError::Model(provider_hint(provider, true, e.to_string())))?;
    }
    let session = builder.commit_from_file(path).map_err(|e| {
        let cache = cache_in_use(provider, path);
        let said = with_cache_hint(e.to_string(), cache.as_deref());
        VisionError::Model(provider_hint(provider, false, said))
    })?;
    let present: Vec<&str> = session.inputs().iter().map(|o| o.name()).collect();
    if let Some(missing) = inputs.iter().find(|n| !present.contains(n)) {
        return Err(VisionError::Model(format!(
            "{} has no input {missing:?}; inputs are {present:?}",
            path.display()
        )));
    }
    Ok(session)
}

/// Borrows an `f32` output and its shape.
fn tensor<'a>(
    outputs: &'a SessionOutputs<'_>,
    name: &str,
) -> Result<(&'a [i64], &'a [f32]), VisionError> {
    let value = outputs
        .get(name)
        .ok_or_else(|| VisionError::Shape(format!("missing output {name:?}")))?;
    let (shape, data) = value.try_extract_tensor::<f32>().map_err(model_err)?;
    Ok((shape, data))
}

/// Checks `[1, patches, queries]` logits and `[1, patches, 4]` boxes; returns
/// the number of patches.
fn check_shapes(logits: &[i64], boxes: &[i64], queries: usize) -> Result<usize, VisionError> {
    match (logits, boxes) {
        ([1, p, q], [1, pb, 4]) if p == pb && *q as usize == queries => Ok(*p as usize),
        _ => Err(VisionError::Shape(format!(
            "logits {logits:?} and boxes {boxes:?} for {queries} queries"
        ))),
    }
}

impl OnnxOwlDetector {
    /// Loads the graphs and the tokenizer (`tokenizer.json`).
    pub fn load(model: OwlModel, tokenizer: &Path, config: OwlConfig) -> Result<Self, VisionError> {
        config.validate()?;
        if !tokenizer.is_file() {
            return Err(VisionError::ModelNotFound(tokenizer.to_path_buf()));
        }
        let mut tok =
            Tokenizer::from_file(tokenizer).map_err(|e| VisionError::Tokenizer(e.to_string()))?;
        // Padding and truncation are done by `pack_tokens`.
        tok.with_padding(None);
        tok.with_truncation(None)
            .map_err(|e| VisionError::Tokenizer(e.to_string()))?;
        let pad_id = config
            .pad_token_id
            .or_else(|| tok.token_to_id("!"))
            .unwrap_or(0);
        let provider = provider_name(config.use_coreml);
        if let Some(why) = no_accelerator(cfg!(feature = "cuda"), config.use_coreml, provider) {
            return Err(VisionError::Model(why));
        }
        let n = &config.names;
        let threads = config.intra_threads;
        let graphs = match &model {
            OwlModel::Combined { model } => Graphs::Combined(load_session(
                model,
                &[&n.input_ids, &n.attention_mask, &n.pixel_values],
                provider,
                threads,
            )?),
            OwlModel::Split {
                text_encoder,
                detector,
            } => Graphs::Split {
                text: load_session(
                    text_encoder,
                    &[&n.input_ids, &n.attention_mask],
                    provider,
                    threads,
                )?,
                detector: load_session(
                    detector,
                    &[&n.pixel_values, &n.query_embeds],
                    provider,
                    threads,
                )?,
            },
        };
        Ok(Self {
            config,
            graphs,
            tokenizer: tok,
            pad_id,
            provider,
            tokens: HashMap::new(),
            embeddings: HashMap::new(),
            scratch: Scratch::default(),
        })
    }

    /// Name of the execution provider in use (`"CoreML"`, `"CUDA"` or
    /// `"CPU"`).
    pub fn provider(&self) -> &str {
        self.provider
    }

    /// The detector's tuning.
    pub fn config(&self) -> &OwlConfig {
        &self.config
    }

    /// Number of prompts with a cached text embedding (split layout).
    pub fn cached_embeddings(&self) -> usize {
        self.embeddings.len()
    }

    /// Token ids of a normalized prompt, cached.
    fn token_ids(&mut self, key: &str) -> Result<Vec<u32>, VisionError> {
        if let Some(ids) = self.tokens.get(key) {
            return Ok(ids.clone());
        }
        let enc = self
            .tokenizer
            .encode(key, true)
            .map_err(|e| VisionError::Tokenizer(e.to_string()))?;
        let ids = enc.get_ids().to_vec();
        if self.tokens.len() >= self.config.max_cached_prompts {
            self.tokens.clear();
        }
        self.tokens.insert(key.to_owned(), ids.clone());
        Ok(ids)
    }

    /// Packed `[n, max_tokens]` id and mask tensors for `keys`.
    fn text_tensors(&mut self, keys: &[&str]) -> Result<(Tensor<i64>, Tensor<i64>), VisionError> {
        let seqs = keys
            .iter()
            .map(|k| self.token_ids(k))
            .collect::<Result<Vec<_>, _>>()?;
        let (ids, mask) = pack_tokens(&seqs, self.config.max_tokens, self.pad_id);
        let shape = [keys.len(), self.config.max_tokens];
        Ok((
            Tensor::from_array((shape, ids)).map_err(model_err)?,
            Tensor::from_array((shape, mask)).map_err(model_err)?,
        ))
    }

    /// Runs the text encoder for prompts missing from the embedding cache.
    fn embed_missing(&mut self, keys: &[String]) -> Result<(), VisionError> {
        let mut seen = HashSet::new();
        let missing: Vec<&str> = keys
            .iter()
            .filter(|k| !self.embeddings.contains_key(*k) && seen.insert(k.as_str()))
            .map(String::as_str)
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        if self.embeddings.len() + missing.len() > self.config.max_cached_prompts {
            self.embeddings.retain(|k, _| keys.contains(k));
        }
        let (ids, mask) = self.text_tensors(&missing)?;
        let Graphs::Split { text, .. } = &mut self.graphs else {
            return Ok(());
        };
        let n = &self.config.names;
        let outputs = text
            .run(ort::inputs![n.input_ids.as_str() => ids, n.attention_mask.as_str() => mask])
            .map_err(model_err)?;
        let (shape, data) = tensor(&outputs, &n.text_embeds)?;
        let dim = match shape {
            [m, d] if *m as usize == missing.len() && *d > 0 => *d as usize,
            _ => {
                return Err(VisionError::Shape(format!(
                    "text_embeds {shape:?} for {} prompts",
                    missing.len()
                )));
            }
        };
        for (key, row) in missing.iter().zip(data.chunks_exact(dim)) {
            self.embeddings.insert((*key).to_owned(), row.to_vec());
        }
        Ok(())
    }

    /// The text side of a pass for the normalized prompts `keys`: their
    /// packed tokens for the combined graph; for the split layout their
    /// embeddings, running the text encoder for those not yet cached.
    fn text_inputs(&mut self, keys: &[String]) -> Result<TextInputs, VisionError> {
        if matches!(self.graphs, Graphs::Combined(_)) {
            let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
            let (ids, mask) = self.text_tensors(&refs)?;
            return Ok(TextInputs::Tokens { ids, mask });
        }
        self.embed_missing(keys)?;
        let rows: Vec<&Vec<f32>> = keys.iter().filter_map(|k| self.embeddings.get(k)).collect();
        let dim = rows.first().map_or(0, |r| r.len());
        if rows.len() != keys.len() || rows.iter().any(|r| r.len() != dim) {
            return Err(VisionError::Shape(
                "inconsistent cached text embeddings".into(),
            ));
        }
        let flat: Vec<f32> = rows.into_iter().flatten().copied().collect();
        Tensor::from_array(([1, keys.len(), dim], flat))
            .map(TextInputs::Embeds)
            .map_err(model_err)
    }
}

/// Runs the image side once, for one view of a pass.
///
/// `pixels` is the view's normalized `[3, side, side]` input and `text` the
/// pass's text side for `queries` queries. Appends the logits and the boxes
/// to `raw`'s buffers, which the pass hands over empty, and sets its number
/// of patches; nothing is written when the outputs are missing or misshapen.
fn run_view(
    graphs: &mut Graphs,
    names: &OwlTensorNames,
    side: usize,
    text: &TextInputs,
    queries: usize,
    pixels: &[f32],
    raw: &mut RawOutputs,
) -> Result<(), VisionError> {
    let image = TensorRef::from_array_view(([1usize, 3, side, side], pixels)).map_err(model_err)?;
    let outputs = match (graphs, text) {
        (Graphs::Combined(session), TextInputs::Tokens { ids, mask }) => session
            .run(ort::inputs![
                names.input_ids.as_str() => ids,
                names.attention_mask.as_str() => mask,
                names.pixel_values.as_str() => image,
            ])
            .map_err(model_err)?,
        (Graphs::Split { detector, .. }, TextInputs::Embeds(query)) => detector
            .run(ort::inputs![
                names.pixel_values.as_str() => image,
                names.query_embeds.as_str() => query,
            ])
            .map_err(model_err)?,
        _ => {
            return Err(VisionError::Model(
                "text inputs built for the other export layout".into(),
            ));
        }
    };
    let (logit_shape, logits) = tensor(&outputs, &names.logits)?;
    let (box_shape, boxes) = tensor(&outputs, &names.pred_boxes)?;
    raw.patches = check_shapes(logit_shape, box_shape, queries)?;
    raw.logits.extend_from_slice(logits);
    raw.boxes.extend_from_slice(boxes);
    Ok(())
}

impl Detector for OnnxOwlDetector {
    fn name(&self) -> &str {
        "owl-onnx"
    }

    fn detect(
        &mut self,
        frame: &VideoFrame,
        queries: &[PromptQuery],
    ) -> Result<Vec<Detection>, VisionError> {
        Ok(self.see(frame, queries)?.found)
    }

    fn see(&mut self, frame: &VideoFrame, queries: &[PromptQuery]) -> Result<Seen, VisionError> {
        if queries.is_empty() {
            return Ok(Seen::default());
        }
        let keep = self.config.keep;
        if !self.config.people_first {
            let (own, default) = (
                self.config.query_thresholds.clone(),
                self.config.score_threshold,
            );
            let threshold = |id: &ac_core::QueryId| *own.get(id).unwrap_or(&default);
            let thresholds: Vec<f32> = queries.iter().map(|q| threshold(&q.id)).collect();
            let max = self.config.max_per_query;
            let decoded = self.detect_queries(frame, queries, floors(&thresholds, keep), max)?;
            return Ok(split(decoded, threshold));
        }
        let plan = MatchPlan::new(
            queries,
            |id| self.config.query_thresholds.get(id).copied(),
            MatchParams {
                person_prompt: self.config.person_prompt.clone(),
                person_threshold: self.config.person_threshold,
                object_threshold: self.config.score_threshold,
                min_overlap: self.config.min_overlap,
                max_per_query: self.config.max_per_query,
                keep,
            },
        );
        // Keep enough people for a crowd; the plan caps each query again.
        let max = self.config.max_per_query.max(MAX_PEOPLE);
        let decoded = self.detect_queries(frame, plan.queries(), plan.floors(), max)?;
        Ok(plan.see(&decoded))
    }
}

/// Most people kept per pass when `people_first` is set.
const MAX_PEOPLE: usize = 64;

impl OnnxOwlDetector {
    /// Runs one pass for `queries` ([`pass::run`]): the model on every view
    /// of the frame, each query's boxes decoded down to its entry of
    /// `thresholds`, and the views merged, keeping at most `max_per_query`
    /// per query, the best first.
    fn detect_queries(
        &mut self,
        frame: &VideoFrame,
        queries: &[PromptQuery],
        thresholds: Vec<f32>,
        max_per_query: usize,
    ) -> Result<Vec<Detection>, VisionError> {
        let keys: Vec<String> = queries
            .iter()
            .map(|q| normalize_prompt(&q.prompt))
            .collect();
        // Once per pass, whatever the number of views.
        let text = self.text_inputs(&keys)?;
        let params = DecodeParams {
            thresholds,
            nms_iou: self.config.nms_iou,
            max_per_query,
        };
        let Self {
            graphs,
            scratch,
            config,
            ..
        } = self;
        let (side, names) = (config.input_size as usize, &config.names);
        pass::run(
            frame,
            config.input_size,
            config.tiles,
            queries,
            &params,
            scratch,
            |pixels, raw| run_view(graphs, names, side, &text, queries.len(), pixels, raw),
        )
    }
}

#[cfg(test)]
mod tests;
