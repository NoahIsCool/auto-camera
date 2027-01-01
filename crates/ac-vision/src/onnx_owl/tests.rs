//! Runtime tests for [`OnnxOwlDetector`] against the synthetic graphs in
//! `tests/fixtures/owl` (see `make_fixtures.py` there). They need ONNX
//! Runtime, which the `onnx` feature provides, but no model download; they
//! skip when the fixtures are missing.
//!
//! The fixture graphs answer with the same four boxes whatever they are
//! shown, so every view of a tiled pass "finds" them again in its own place.
//! The tests of the detector's plumbing therefore turn tiles off
//! ([`config`]) and check the one whole-frame inference; the tiled tests
//! ([`tiled_config`]) check that every view reaches the session with its own
//! pixels and that its boxes come back mapped and merged. What a tile does
//! to real subjects (the edge rule, the merge of one subject seen twice) is
//! tested without a session in `crate::owl::pass`. The faint boxes of a
//! pass are in [`faint`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId};

use super::*;
use crate::owl::tiles::{Tiles, Tiling};
use crate::owl::{CLIP_MEAN, CLIP_STD, PAD_VALUE, sigmoid};

mod faint;
mod tiled;

/// The folder of the synthetic graphs, or `None` (with a note) when they are
/// not there.
fn fixtures() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/owl");
    if dir.join("combined.onnx").is_file() {
        Some(dir)
    } else {
        eprintln!("skipping: OWL fixtures not found in {}", dir.display());
        None
    }
}

/// The fixtures' configuration, returning each prompt's own boxes from one
/// whole-frame inference per pass (tiles off; see the module docs).
fn config() -> OwlConfig {
    OwlConfig {
        input_size: 32,
        use_coreml: false,
        people_first: false,
        tiles: Tiling::Off,
        ..OwlConfig::default()
    }
}

/// The fixtures' configuration with tiles on, as by default: a 64x32 frame
/// is looked at whole and through three 32 px tiles, at x 0, 16 and 32.
fn tiled_config() -> OwlConfig {
    OwlConfig {
        tiles: Tiling::Auto,
        ..config()
    }
}

/// The fixtures' configuration with people-first matching (the default).
fn people_config() -> OwlConfig {
    OwlConfig {
        people_first: true,
        ..config()
    }
}

/// The one-graph export in `dir`.
fn combined(dir: &Path) -> OwlModel {
    OwlModel::Combined {
        model: dir.join("combined.onnx"),
    }
}

/// The text encoder and detector export in `dir`.
fn split(dir: &Path) -> OwlModel {
    OwlModel::Split {
        text_encoder: dir.join("text_encoder.onnx"),
        detector: dir.join("detector.onnx"),
    }
}

/// A 64x32 frame of one grey level.
fn frame(level: u8) -> VideoFrame {
    sized(64, 32, |_| level)
}

/// A `w x h` grey frame whose level is a function of the column.
fn sized(w: u32, h: u32, level: impl Fn(u32) -> u8) -> VideoFrame {
    let data: Vec<u8> = (0..h)
        .flat_map(|_| (0..w).flat_map(|x| [level(x), level(x), level(x), 255]))
        .collect();
    VideoFrame::new(
        SourceId("cam".into()),
        0,
        Duration::ZERO,
        w,
        h,
        Arc::from(data),
    )
    .unwrap()
}

/// The prompts the fixtures know, one of them respelled.
fn queries() -> Vec<PromptQuery> {
    vec![
        PromptQuery::new("p", "person"),
        PromptQuery::new("g", "Guitar"),
        PromptQuery::new("d", "drum"),
    ]
}

/// Whether `a` and `b` are the same box up to `f32` rounding.
fn near(a: Rect, b: Rect) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(u, v)| (u - v).abs() < 1e-5)
}

/// Whether `a` and `b` are one detection up to rounding: the same prompt
/// and extent, the same box ([`near`]) and scores within a millionth.
fn alike(a: &Detection, b: &Detection) -> bool {
    a.query == b.query
        && a.extent == b.extent
        && near(a.bbox, b.bbox)
        && (a.score - b.score).abs() < 1e-6
}

/// Whether `a` and `b` are the same detections in the same order, each
/// up to rounding ([`alike`]).
///
/// Not to the bit: ONNX Runtime does not promise the same bits for the
/// same input from one session, or one pass, to the next. Two sessions
/// were seen one unit in the last place apart in the drum's score, which
/// is a mean over the whole input, on one CI run in five.
fn same(a: &[Detection], b: &[Detection]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b))
}

/// Checks the detections the fixtures are built to produce.
fn assert_expected(dets: &[Detection], bright: bool) {
    let by = |q: &str| dets.iter().filter(|d| d.query.0 == q).collect::<Vec<_>>();
    assert!(
        dets.iter().all(|d| d.extent == ac_core::Extent::Object),
        "each prompt's own boxes: {dets:?}"
    );
    let person = by("p");
    assert_eq!(
        person.len(),
        1,
        "overlapping person box suppressed: {dets:?}"
    );
    assert!(
        near(person[0].bbox, Rect::new(0.15, 0.1, 0.2, 0.4)),
        "{:?}",
        person[0].bbox
    );
    assert!((person[0].score - sigmoid(3.0)).abs() < 1e-5);
    let guitar = by("g");
    assert_eq!(guitar.len(), 1);
    assert!(
        near(guitar[0].bbox, Rect::new(0.65, 0.1, 0.2, 0.4)),
        "{:?}",
        guitar[0].bbox
    );
    let drum = by("d");
    if bright {
        assert_eq!(drum.len(), 1, "bright frame lights the drum patch");
        assert!(
            near(drum[0].bbox, Rect::new(0.4, 0.4, 0.2, 0.4)),
            "{:?}",
            drum[0].bbox
        );
    } else {
        assert!(drum.is_empty(), "dark frame: {drum:?}");
    }
}

#[test]
fn combined_graph_detects_and_decodes() {
    let Some(dir) = fixtures() else { return };
    let mut det =
        OnnxOwlDetector::load(combined(&dir), &dir.join("tokenizer.json"), config()).unwrap();
    assert_eq!(det.name(), "owl-onnx");
    assert_eq!(det.provider(), "CPU");
    assert_expected(&det.detect(&frame(255), &queries()).unwrap(), true);
    assert_expected(&det.detect(&frame(0), &queries()).unwrap(), false);
    assert!(det.detect(&frame(255), &[]).unwrap().is_empty());
}

#[test]
fn split_graphs_cache_text_embeddings() {
    let Some(dir) = fixtures() else { return };
    let mut det =
        OnnxOwlDetector::load(split(&dir), &dir.join("tokenizer.json"), config()).unwrap();
    assert_eq!(det.cached_embeddings(), 0);
    assert_expected(&det.detect(&frame(255), &queries()).unwrap(), true);
    assert_eq!(det.cached_embeddings(), 3);
    // Same prompts up to case and spacing reuse the cache.
    let respelled = vec![
        PromptQuery::new("p", "  PERSON "),
        PromptQuery::new("g", "guitar"),
    ];
    let dets = det.detect(&frame(0), &respelled).unwrap();
    assert_eq!(det.cached_embeddings(), 3);
    assert_eq!(dets.len(), 2);
}

#[test]
fn per_query_thresholds_apply() {
    let Some(dir) = fixtures() else { return };
    let mut cfg = config();
    cfg.query_thresholds.insert(QueryId("p".into()), 0.99);
    let mut det = OnnxOwlDetector::load(combined(&dir), &dir.join("tokenizer.json"), cfg).unwrap();
    let dets = det.detect(&frame(255), &queries()).unwrap();
    assert!(dets.iter().all(|d| d.query.0 != "p"));
    assert!(dets.iter().any(|d| d.query.0 == "g"));
}

#[test]
fn duplicate_prompts_get_their_own_columns() {
    let Some(dir) = fixtures() else { return };
    let mut det =
        OnnxOwlDetector::load(split(&dir), &dir.join("tokenizer.json"), config()).unwrap();
    let q = vec![
        PromptQuery::new("a", "person"),
        PromptQuery::new("b", "person"),
    ];
    let dets = det.detect(&frame(255), &q).unwrap();
    assert_eq!(dets.len(), 2);
    assert_eq!(det.cached_embeddings(), 1);
}

#[test]
fn load_reports_missing_files_and_wrong_names() {
    let Some(dir) = fixtures() else { return };
    let tok = dir.join("tokenizer.json");
    let missing = OwlModel::Combined {
        model: dir.join("nope.onnx"),
    };
    assert!(matches!(
        OnnxOwlDetector::load(missing, &tok, config()),
        Err(VisionError::ModelNotFound(_))
    ));
    assert!(matches!(
        OnnxOwlDetector::load(combined(&dir), &dir.join("nope.json"), config()),
        Err(VisionError::ModelNotFound(_))
    ));
    assert!(matches!(
        OnnxOwlDetector::load(combined(&dir), &dir.join("make_fixtures.py"), config()),
        Err(VisionError::Tokenizer(_))
    ));
    let mut renamed = config();
    renamed.names.pixel_values = "images".into();
    let err = OnnxOwlDetector::load(combined(&dir), &tok, renamed).unwrap_err();
    assert!(err.to_string().contains("images"), "{err}");
    let bad = OwlConfig {
        nms_iou: 2.0,
        ..config()
    };
    assert!(matches!(
        OnnxOwlDetector::load(combined(&dir), &tok, bad),
        Err(VisionError::InvalidConfig(_))
    ));
}

#[test]
fn wrong_input_size_is_a_runtime_error_not_a_panic() {
    let Some(dir) = fixtures() else { return };
    let cfg = OwlConfig {
        input_size: 48,
        ..config()
    };
    let mut det = OnnxOwlDetector::load(combined(&dir), &dir.join("tokenizer.json"), cfg).unwrap();
    assert!(matches!(
        det.detect(&frame(255), &queries()),
        Err(VisionError::Model(_))
    ));
}

#[test]
fn shape_check_rejects_mismatches() {
    assert_eq!(check_shapes(&[1, 4, 3], &[1, 4, 4], 3).unwrap(), 4);
    assert!(check_shapes(&[1, 4, 2], &[1, 4, 4], 3).is_err());
    assert!(check_shapes(&[1, 4, 3], &[1, 5, 4], 3).is_err());
    assert!(check_shapes(&[2, 4, 3], &[2, 4, 4], 3).is_err());
    assert!(check_shapes(&[4, 3], &[4, 4], 3).is_err());
}

#[test]
fn people_first_returns_people_chosen_by_their_objects() {
    let Some(dir) = fixtures() else { return };
    let mut det =
        OnnxOwlDetector::load(split(&dir), &dir.join("tokenizer.json"), people_config()).unwrap();
    let q = vec![
        PromptQuery::new("all", "person"),
        PromptQuery::new("gtr", "a person playing guitar"),
        PromptQuery::new("drm", "the drum"),
        // An unknown word scores 0.5 everywhere, so its box on the person
        // patch lies inside the person: the person is picked.
        PromptQuery::new("any", "a woman"),
    ];
    let dets = det.detect(&frame(255), &q).unwrap();
    let person = Rect::new(0.15, 0.1, 0.2, 0.4);
    let by = |id: &str| dets.iter().filter(|d| d.query.0 == id).collect::<Vec<_>>();
    assert_eq!(by("all").len(), 1, "{dets:?}");
    assert!(near(by("all")[0].bbox, person));
    assert!(by("gtr").is_empty(), "the guitar is on no one: {dets:?}");
    assert!(by("drm").is_empty(), "the drum is on no one: {dets:?}");
    assert_eq!(by("any").len(), 1, "{dets:?}");
    assert!(near(by("any")[0].bbox, person));
    assert!(
        (by("any")[0].score - 0.5).abs() < 1e-5,
        "the object's score"
    );
    assert!(
        dets.iter().all(|d| d.extent == ac_core::Extent::Person),
        "whole people: {dets:?}"
    );
    // Model queries: the person, "a guitar", "the drum" and "a woman".
    assert_eq!(det.cached_embeddings(), 4);
}

#[test]
fn people_first_thresholds_apply_to_people_and_objects() {
    let Some(dir) = fixtures() else { return };
    let mut strict = people_config();
    strict.person_threshold = 0.99;
    let mut det =
        OnnxOwlDetector::load(combined(&dir), &dir.join("tokenizer.json"), strict).unwrap();
    let q = vec![
        PromptQuery::new("all", "person"),
        PromptQuery::new("any", "a woman"),
    ];
    assert!(
        det.detect(&frame(255), &q).unwrap().is_empty(),
        "no one passes 0.99"
    );
    let mut picky = people_config();
    picky.query_thresholds.insert(QueryId("any".into()), 0.6);
    let mut det =
        OnnxOwlDetector::load(combined(&dir), &dir.join("tokenizer.json"), picky).unwrap();
    let dets = det.detect(&frame(255), &q).unwrap();
    assert!(
        dets.iter().all(|d| d.query.0 == "all"),
        "0.5 objects fail 0.6: {dets:?}"
    );
}

#[test]
fn people_first_settings_are_validated() {
    let bad = [
        OwlConfig {
            person_threshold: 1.5,
            ..people_config()
        },
        OwlConfig {
            min_overlap: 0.0,
            ..people_config()
        },
        OwlConfig {
            person_prompt: "  ".into(),
            ..people_config()
        },
    ];
    for c in bad {
        assert!(c.validate().is_err(), "{c:?}");
    }
    assert!(people_config().validate().is_ok());
}

/// A CUDA provider that cannot be registered says what it needs and how to
/// run on the CPU instead, whatever the error says; other providers'
/// errors are passed on as they are.
#[test]
fn a_cuda_provider_that_cannot_start_says_what_it_needs() {
    let failed = "libcublasLt.so.13: cannot open shared object file".to_owned();
    let hinted = coreml::provider_hint("CUDA", true, failed.clone());
    assert!(hinted.starts_with(&failed), "{hinted}");
    assert!(hinted.contains("CUDA 13 and cuDNN 9"), "{hinted}");
    assert!(hinted.contains("use_coreml = false"), "{hinted}");
    let plain = "no such thing".to_owned();
    assert_ne!(coreml::provider_hint("CUDA", true, plain.clone()), plain);
    for other in ["CPU", "CoreML"] {
        assert_eq!(coreml::provider_hint(other, true, failed.clone()), failed);
        assert_eq!(coreml::provider_hint(other, false, failed.clone()), failed);
    }
}

/// An error of making the session gets the same advice only when it is
/// CUDA's own, in whatever case it spells the name: a missing device or a
/// cuDNN that does not fit, but not a graph that cannot be read.
#[test]
fn a_session_error_gets_the_cuda_advice_only_when_it_names_cuda() {
    for cudas in [
        "CUDA failure 100: no CUDA-capable device is detected",
        "CUDNN failure 4: CUDNN_STATUS_INTERNAL_ERROR",
        "Failed to load libonnxruntime_providers_cuda.so",
    ] {
        let hinted = coreml::provider_hint("CUDA", false, cudas.to_owned());
        assert!(hinted.starts_with(cudas), "{hinted}");
        assert!(hinted.contains("use_coreml = false"), "{hinted}");
    }
    let broken = "Load model failed: Protobuf parsing failed".to_owned();
    assert_eq!(coreml::provider_hint("CUDA", false, broken.clone()), broken);
}

/// On a `cuda` build with the accelerator asked for, a detector that would
/// run on the CPU does not start, and the reason says how to run there on
/// purpose. Every other combination may start.
#[test]
fn a_cuda_build_never_starts_on_the_cpu_unasked() {
    let why = coreml::no_accelerator(true, true, "CPU").expect("must not start");
    assert!(why.contains("no CUDA provider"), "{why}");
    assert!(why.contains("use_coreml = false"), "{why}");
    assert_eq!(
        coreml::no_accelerator(true, false, "CPU"),
        None,
        "asked for the CPU"
    );
    assert_eq!(coreml::no_accelerator(true, true, "CUDA"), None);
    assert_eq!(coreml::no_accelerator(true, true, "CoreML"), None);
    assert_eq!(
        coreml::no_accelerator(false, true, "CPU"),
        None,
        "not a cuda build"
    );
    assert_eq!(coreml::no_accelerator(false, false, "CPU"), None);
}

/// Without the `cuda` feature nothing but CoreML (on the Mac) or the CPU is
/// ever chosen, so the default build is unchanged.
#[cfg(not(feature = "cuda"))]
#[test]
fn only_a_cuda_build_chooses_cuda() {
    assert_ne!(coreml::provider_name(true), "CUDA");
    assert_eq!(coreml::provider_name(false), "CPU");
}

/// The fixtures on a `cuda` build with the accelerator asked for: they run
/// on CUDA and answer as they do on the CPU, or the detector does not start
/// and says why. Which of the two depends on the machine (a GPU with its
/// libraries, or none), so both are checked; what never happens is a
/// detector on the CPU. Asked for the CPU, the same build runs there.
#[cfg(feature = "cuda")]
#[test]
fn a_cuda_build_runs_the_fixtures_on_cuda_or_says_why_not() {
    let Some(dir) = fixtures() else { return };
    let tokenizer = dir.join("tokenizer.json");
    let asked = OwlConfig {
        use_coreml: true,
        ..config()
    };
    for model in [combined(&dir), split(&dir)] {
        match OnnxOwlDetector::load(model.clone(), &tokenizer, asked.clone()) {
            Ok(mut det) => {
                assert_ne!(det.provider(), "CPU", "on the CPU unasked");
                assert_expected(&det.detect(&frame(255), &queries()).unwrap(), true);
                assert_expected(&det.detect(&frame(0), &queries()).unwrap(), false);
            }
            Err(e) => {
                let said = e.to_string();
                eprintln!("no accelerator here: {said}");
                assert!(said.contains("CUDA"), "{said}");
                assert!(said.contains("use_coreml = false"), "{said}");
            }
        }
        let det = OnnxOwlDetector::load(model, &tokenizer, config()).unwrap();
        assert_eq!(det.provider(), "CPU");
    }
}

/// A failed CoreML compile names the cache folder to delete; other errors,
/// and sessions without a CoreML cache, are passed on as they are.
#[test]
fn a_failed_coreml_compile_names_the_cache_to_delete() {
    let dir = Path::new("/models/owl/coreml-cache/detector-123-456");
    let failed = "Error compiling model: compiler error".to_owned();
    let hinted = with_cache_hint(failed.clone(), Some(dir));
    assert!(hinted.starts_with(&failed), "{hinted}");
    assert!(
        hinted.ends_with("delete /models/owl/coreml-cache/detector-123-456 and restart)"),
        "{hinted}"
    );
    assert_eq!(with_cache_hint(failed.clone(), None), failed);
    let other = "Invalid model".to_owned();
    assert_eq!(with_cache_hint(other.clone(), Some(dir)), other);
    assert_eq!(
        cache_in_use("CPU", Path::new("/models/owl/detector.onnx")),
        None
    );
}
