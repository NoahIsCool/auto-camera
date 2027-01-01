//! Faint boxes through the real session: a pass decodes the fixtures'
//! boxes down to each prompt's keep floor and says which it found and
//! which are faint, and what it finds does not depend on the floor.
//!
//! The fixtures' person scores `sigmoid(3)`, about 0.953, and a word they
//! do not know scores 0.5 on every box (see the parent module).

use ac_core::Extent;

use super::*;
use crate::matching::MIN_KEEP;

/// The fixtures' person, in a 64x32 frame.
const PERSON: Rect = Rect {
    x: 0.15,
    y: 0.1,
    w: 0.2,
    h: 0.4,
};

/// A detector on the combined graph in `dir` with `config`.
fn detector(dir: &Path, config: OwlConfig) -> OnnxOwlDetector {
    OnnxOwlDetector::load(combined(dir), &dir.join("tokenizer.json"), config).unwrap()
}

/// `config` with the keep fraction `keep`.
fn keeping(config: &OwlConfig, keep: f32) -> OwlConfig {
    OwlConfig {
        keep,
        ..config.clone()
    }
}

/// The boxes of query `id` among `boxes`.
fn of<'a>(boxes: &'a [Detection], id: &str) -> Vec<&'a Detection> {
    boxes.iter().filter(|d| d.query.0 == id).collect()
}

#[test]
fn a_box_under_its_prompts_threshold_is_faint_down_to_the_keep_floor() {
    let Some(dir) = fixtures() else { return };
    // The person's 0.953 is under a threshold of 0.99 and above its half.
    let mut strict = config();
    strict.query_thresholds.insert(QueryId("p".into()), 0.99);
    let mut det = detector(&dir, keeping(&strict, 0.5));
    let seen = det.see(&frame(255), &queries()).unwrap();
    assert!(of(&seen.found, "p").is_empty(), "{:?}", seen.found);
    assert_eq!(of(&seen.found, "g").len(), 1, "{:?}", seen.found);
    let faint = of(&seen.faint, "p");
    assert_eq!(
        faint.len(),
        1,
        "the overlapping box stays suppressed: {:?}",
        seen.faint
    );
    assert!(near(faint[0].bbox, PERSON), "{:?}", faint[0].bbox);
    assert!((faint[0].score - sigmoid(3.0)).abs() < 1e-5);
    assert_eq!(faint[0].extent, Extent::Object);
    // What `detect` answers is what the pass found.
    let found = det.detect(&frame(255), &queries()).unwrap();
    assert!(
        same(&found, &seen.found),
        "{found:?} against {:?}",
        seen.found
    );
    // A keep floor above the box's score (0.97 of 0.99): not faint either.
    let mut det = detector(&dir, keeping(&strict, 0.97));
    let seen = det.see(&frame(255), &queries()).unwrap();
    assert!(of(&seen.faint, "p").is_empty(), "{:?}", seen.faint);
    // A keep fraction of 1: a pass has no faint boxes.
    let mut det = detector(&dir, keeping(&strict, 1.0));
    let seen = det.see(&frame(255), &queries()).unwrap();
    assert!(seen.faint.is_empty(), "{:?}", seen.faint);
    assert!(same(&seen.found, &found));
    assert!(det.see(&frame(255), &[]).unwrap() == Seen::default());
}

#[test]
fn people_under_the_person_threshold_are_faint_people() {
    let Some(dir) = fixtures() else { return };
    let q = vec![
        PromptQuery::new("all", "person"),
        // A word the fixtures do not know: its box on the person picks
        // the person, with the box's score of 0.5.
        PromptQuery::new("any", "a woman"),
    ];
    let mut strict = people_config();
    strict.person_threshold = 0.99;
    let mut det = detector(&dir, keeping(&strict, 0.5));
    let seen = det.see(&frame(255), &q).unwrap();
    assert!(
        seen.found.is_empty(),
        "no one passes 0.99: {:?}",
        seen.found
    );
    let (all, any) = (of(&seen.faint, "all"), of(&seen.faint, "any"));
    assert_eq!((all.len(), any.len()), (1, 1), "{:?}", seen.faint);
    assert!(near(all[0].bbox, PERSON) && near(any[0].bbox, PERSON));
    assert!((all[0].score - sigmoid(3.0)).abs() < 1e-5);
    assert!((any[0].score - 0.5).abs() < 1e-5, "the object's score");
    assert!(seen.faint.iter().all(|d| d.extent == Extent::Person));

    // A prompt with a threshold of its own: 0.5 fails 0.6 and is faint
    // down to 0.3, on the person who was found.
    let mut picky = people_config();
    picky.query_thresholds.insert(QueryId("any".into()), 0.6);
    let mut det = detector(&dir, keeping(&picky, 0.5));
    let seen = det.see(&frame(255), &q).unwrap();
    assert_eq!(seen.found.len(), 1, "{:?}", seen.found);
    assert_eq!(seen.found[0].query.0, "all");
    assert_eq!(seen.faint.len(), 1, "{:?}", seen.faint);
    assert_eq!(seen.faint[0].query.0, "any");
    assert!(near(seen.faint[0].bbox, PERSON));
    // With a keep floor above 0.5 (0.9 of 0.6) the prompt has nothing.
    let mut det = detector(&dir, keeping(&picky, 0.9));
    let seen = det.see(&frame(255), &q).unwrap();
    assert_eq!((seen.found.len(), seen.faint.len()), (1, 0), "{seen:?}");
}

/// Whatever the keep fraction, a pass finds what it finds without faint
/// boxes, in the same order, and none of it is among its faint boxes:
/// each prompt's own boxes, people first, and through the tiles.
#[test]
fn what_a_pass_finds_does_not_depend_on_its_keep_floor() {
    let Some(dir) = fixtures() else { return };
    let configs = [
        ("own boxes", config()),
        ("people first", people_config()),
        ("tiled", tiled_config()),
    ];
    let q = vec![
        PromptQuery::new("p", "person"),
        PromptQuery::new("g", "Guitar"),
        PromptQuery::new("d", "drum"),
        PromptQuery::new("w", "a woman"),
    ];
    let mut faint_boxes = 0;
    for (name, config) in configs {
        let mut plain = detector(&dir, keeping(&config, 1.0));
        for keep in [MIN_KEEP, 0.5, 0.9] {
            let mut keeper = detector(&dir, keeping(&config, keep));
            for level in [255, 0] {
                let found = plain.detect(&frame(level), &q).unwrap();
                let seen = keeper.see(&frame(level), &q).unwrap();
                let told = format!("{name}, keep {keep}, level {level}");
                assert!(
                    same(&seen.found, &found),
                    "{told}: {:?} against {found:?}",
                    seen.found
                );
                for f in &seen.faint {
                    let twice = found
                        .iter()
                        .any(|d| d.query == f.query && near(d.bbox, f.bbox));
                    assert!(!twice, "{told}: found and faint: {f:?}");
                }
                faint_boxes += seen.faint.len();
            }
        }
    }
    assert!(faint_boxes > 0, "the fixtures gave no faint box at all");
}

#[test]
fn the_keep_fraction_is_validated() {
    for keep in [0.0, 0.2, 0.249, 1.01, -0.5, f32::NAN, f32::INFINITY] {
        assert!(keeping(&config(), keep).validate().is_err(), "{keep}");
    }
    for keep in [MIN_KEEP, 0.5, 1.0] {
        assert!(keeping(&config(), keep).validate().is_ok(), "{keep}");
    }
    assert_eq!(OwlConfig::default().keep, MatchParams::default().keep);
    assert!(OwlConfig::default().validate().is_ok());
}
