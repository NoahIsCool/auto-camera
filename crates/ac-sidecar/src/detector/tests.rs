//! Unit tests of the detector's pure parts: the configuration's ranges,
//! the plan (queries grouped by phrase, thresholds, extents), the mapping
//! of the sidecar's boxes back to queries, and how host errors become
//! vision errors. Nothing here starts a process; the detector against the
//! fake sidecar is tested in `tests/detector.rs`.

use super::*;

/// A query.
fn q(id: &str, prompt: &str) -> PromptQuery {
    PromptQuery::new(id, prompt)
}

/// A box for phrase `phrase` at `score`.
fn found(phrase: u32, score: f32) -> Found {
    Found {
        phrase,
        bbox: [0.1, 0.2, 0.3, 0.4],
        score,
    }
}

#[test]
fn defaults_are_valid() {
    let c = DetectorConfig::default();
    assert!(c.validate().is_ok());
    assert_eq!((c.threshold, c.send_side), (0.5, 1008));
    assert_eq!(c.request_timeout, Duration::from_secs(5));
}

#[test]
fn out_of_range_settings_are_rejected() {
    let base = DetectorConfig::default();
    let cases = [
        DetectorConfig {
            threshold: 1.2,
            ..base.clone()
        },
        DetectorConfig {
            threshold: f32::NAN,
            ..base.clone()
        },
        DetectorConfig {
            thresholds: HashMap::from([(QueryId("speaker".into()), -0.1)]),
            ..base.clone()
        },
        DetectorConfig {
            send_side: 0,
            ..base.clone()
        },
        DetectorConfig {
            send_side: MAX_SEND_SIDE + 1,
            ..base.clone()
        },
        DetectorConfig {
            request_timeout: Duration::ZERO,
            ..base
        },
    ];
    for c in cases {
        assert!(
            matches!(c.validate(), Err(VisionError::InvalidConfig(_))),
            "{c:?}"
        );
    }
}

#[test]
fn overrides_replace_the_default_threshold() {
    let c = DetectorConfig {
        threshold: 0.5,
        thresholds: HashMap::from([(QueryId("speaker".into()), 0.3)]),
        ..DetectorConfig::default()
    };
    assert_eq!(c.threshold_for(&QueryId("speaker".into())), 0.3);
    assert_eq!(c.threshold_for(&QueryId("guitar".into())), 0.5);
}

#[test]
fn queries_sharing_a_phrase_share_one_slot_at_the_lowest_threshold() {
    let c = DetectorConfig {
        thresholds: HashMap::from([(QueryId("pastor".into()), 0.3)]),
        ..DetectorConfig::default()
    };
    let queries = [
        q("speaker", "a person speaking"),
        q("guitar", " a guitar "),
        q("pastor", "a person speaking "),
        q("blank", "   "),
        q("speaker", "a person speaking"),
    ];
    let plan = Plan::new(&queries, &c);
    assert_eq!(
        plan.phrases(),
        [
            Phrase {
                text: "a person speaking".into(),
                threshold: 0.3
            },
            Phrase {
                text: "a guitar".into(),
                threshold: 0.5
            },
        ]
    );
    assert_eq!(plan.phrases[0].queries.len(), 2, "duplicates once");
}

#[test]
fn nothing_to_send_without_phrases() {
    let c = DetectorConfig::default();
    assert!(Plan::new(&[], &c).is_empty());
    assert!(Plan::new(&[q("a", " "), q("b", "")], &c).is_empty());
}

#[test]
fn each_query_keeps_its_own_threshold() {
    let c = DetectorConfig {
        thresholds: HashMap::from([(QueryId("pastor".into()), 0.3)]),
        ..DetectorConfig::default()
    };
    let queries = [
        q("speaker", "a person speaking"),
        q("pastor", "a person speaking"),
    ];
    let plan = Plan::new(&queries, &c);
    let out = plan.detections(&[found(0, 0.4), found(0, 0.6)], &queries);
    let ids: Vec<&str> = out.iter().map(|d| d.query.0.as_str()).collect();
    assert_eq!(ids, ["pastor", "speaker", "pastor"]);
}

#[test]
fn people_are_whole_people_and_things_are_objects() {
    let c = DetectorConfig::default();
    let queries = [
        q("speaker", "a person speaking"),
        q("guitar", "a guitar"),
        q("body", "person's upper body"),
        q("players", "guitarists"),
    ];
    let plan = Plan::new(&queries, &c);
    let found: Vec<Found> = (0..4).map(|i| found(i, 0.9)).collect();
    let extents: Vec<Extent> = plan
        .detections(&found, &queries)
        .iter()
        .map(|d| d.extent)
        .collect();
    assert_eq!(
        extents,
        [
            Extent::Person,
            Extent::Object,
            Extent::Object,
            Extent::Person
        ]
    );
}

#[test]
fn the_lexicon_decides_who_is_a_person() {
    let mut lexicon = Lexicon::builtin();
    let queries = [q("w", "a worship leader"), q("z", "a zookeeper")];
    let before = Plan::new(
        &queries,
        &DetectorConfig {
            lexicon: lexicon.clone(),
            ..DetectorConfig::default()
        },
    );
    assert_eq!(before.phrases[1].extent, Extent::Object);
    lexicon.add_person_word("zookeeper");
    let after = Plan::new(
        &queries,
        &DetectorConfig {
            lexicon,
            ..DetectorConfig::default()
        },
    );
    assert_eq!(after.phrases[0].extent, Extent::Person);
    assert_eq!(after.phrases[1].extent, Extent::Person);
}

#[test]
fn boxes_are_clamped_and_bad_values_dropped() {
    let c = DetectorConfig {
        threshold: 0.0,
        ..DetectorConfig::default()
    };
    let queries = [q("a", "a guitar")];
    let plan = Plan::new(&queries, &c);
    let raw = [
        Found {
            phrase: 0,
            bbox: [-0.1, 0.9, 0.3, 0.3],
            score: 1.4,
        },
        Found {
            phrase: 0,
            bbox: [1.2, 0.1, 0.1, 0.1],
            score: 0.9,
        },
        Found {
            phrase: 0,
            bbox: [0.1, 0.1, 0.1, 0.1],
            score: f32::NAN,
        },
        Found {
            phrase: 3,
            bbox: [0.1, 0.1, 0.1, 0.1],
            score: 0.9,
        },
        Found {
            phrase: 0,
            bbox: [0.1, 0.1, 0.0, 0.1],
            score: 0.9,
        },
    ];
    let out = plan.detections(&raw, &queries);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].score, 1.0);
    assert!(Rect::FULL.contains_rect(&out[0].bbox));
    assert!((out[0].bbox.w - 0.2).abs() < 1e-9 && (out[0].bbox.h - 0.1).abs() < 1e-9);
}

#[test]
fn only_requested_queries_are_answered() {
    let c = DetectorConfig::default();
    let plan = Plan::new(&[q("a", "a guitar")], &c);
    // Mapped against a narrower query list (the engine removed one).
    assert!(plan.detections(&[found(0, 0.9)], &[q("b", "x")]).is_empty());
}

#[test]
fn host_errors_map_to_vision_errors() {
    let timeout = VisionError::from(HostError::Timeout {
        what: "the sidecar's result".into(),
        after: Duration::from_secs(5),
    });
    assert!(matches!(timeout, VisionError::Timeout { .. }));
    let down = VisionError::from(HostError::Unavailable {
        reason: "crashed".into(),
        retry_in: None,
    });
    assert!(matches!(down, VisionError::Unavailable(m) if m.contains("crashed")));
    assert!(matches!(
        VisionError::from(HostError::Stopped),
        VisionError::Unavailable(_)
    ));
    let busy = VisionError::from(HostError::Busy {
        running: Duration::from_millis(6240),
    });
    assert!(
        matches!(&busy, VisionError::Unavailable(m)
            if m == "the sidecar is still working on an earlier request (6.2 s so far)"),
        "{busy}"
    );
    assert!(matches!(
        VisionError::from(HostError::Rejected("oom".into())),
        VisionError::Model(m) if m.contains("oom")
    ));
    assert!(matches!(
        VisionError::from(HostError::Invalid("x".into())),
        VisionError::InvalidConfig(_)
    ));
}
