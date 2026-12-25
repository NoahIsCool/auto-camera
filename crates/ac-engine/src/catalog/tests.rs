//! Tests for the shot catalog.

use super::*;
use ac_core::ShotSize;

/// Output and source aspect (16:9).
const A: f64 = 16.0 / 9.0;

/// Medium and close presets.
fn presets() -> Vec<Preset> {
    vec![
        Preset::new("medium", "Medium", ShotSize::Medium),
        Preset::new("close", "Close", ShotSize::Close),
    ]
}

/// A person-sized box at horizontal position `x`.
fn person(x: f64) -> Rect {
    Rect::new(x, 0.3, 0.08, 0.3)
}

/// Plans for `presets` from query "Person" on `basis`.
fn plans(presets: &[Preset], basis: Basis) -> Vec<ShotPlan> {
    presets
        .iter()
        .map(|p| ShotPlan {
            preset: p.clone(),
            basis,
            query: QueryId("person".into()),
            query_name: "Person".into(),
        })
        .collect()
}

/// Shot specs for subjects `ids` with `presets` on one source.
fn specs(ids: &[u32], presets: &[Preset]) -> Vec<ShotSpec> {
    let source = SourceId("cam".into());
    let subjects = ids
        .iter()
        .map(|&i| SubjectShots {
            id: SubjectId(i),
            bbox: person(0.2 + 0.1 * i as f64),
            extent: Extent::Object,
            plans: plans(presets, Basis::Object),
        })
        .collect();
    desired_shots(&[SourceShots {
        id: &source,
        name: "Stage",
        subjects,
    }])
}

/// Facts of a live 16:9 source.
fn live(_: usize) -> SourceFacts {
    SourceFacts {
        aspect: A,
        available: true,
    }
}

#[test]
fn ids_and_names_derive_from_what_is_framed() {
    let p = presets();
    let s = specs(&[1, 2], &p);
    let ids: Vec<&str> = s.iter().map(|s| s.shot.id.0.as_str()).collect();
    assert_eq!(
        ids,
        [
            "cam/wide",
            "cam/1/medium",
            "cam/1/close",
            "cam/2/medium",
            "cam/2/close"
        ]
    );
    assert_eq!(s[0].shot.name, "Wide");
    assert_eq!(s[1].shot.name, "Person 1 Medium");
    assert_eq!(s[1].preset.as_ref().unwrap().id, "medium");
    assert_eq!((s[0].basis, s[1].basis), (Basis::Object, Basis::Object));
}

#[test]
fn each_shot_is_named_after_and_measured_by_its_own_query() {
    let source = SourceId("cam".into());
    let mut both = plans(&presets()[..1], Basis::Person);
    both.push(ShotPlan {
        preset: Preset::new("full", "Full", ShotSize::Full),
        basis: Basis::Object,
        query: QueryId("guitar".into()),
        query_name: "Guitar".into(),
    });
    let s = desired_shots(&[SourceShots {
        id: &source,
        name: "Stage",
        subjects: vec![SubjectShots {
            id: SubjectId(1),
            bbox: person(0.4),
            extent: Extent::Person,
            plans: both,
        }],
    }]);
    let named: Vec<(&str, Basis)> = s[1..]
        .iter()
        .map(|s| (s.shot.name.as_str(), s.basis))
        .collect();
    assert_eq!(
        named,
        [
            ("Person 1 Medium", Basis::Person),
            ("Guitar 1 Full", Basis::Object)
        ]
    );
}

#[test]
fn a_subject_shot_remembers_the_query_it_is_named_after() {
    let p = presets();
    let made = specs(&[1], &p);
    let queries: Vec<Option<&str>> = made
        .iter()
        .map(|s| s.query.as_ref().map(|q| q.0.as_str()))
        .collect();
    assert_eq!(queries, [None, Some("person"), Some("person")]);
    let mut c = Catalog::new();
    c.sync(made, &[A], A, &FramerConfig::default());
    let (wide, close) = (ShotId("cam/wide".into()), ShotId("cam/1/close".into()));
    assert_eq!(c.get(&wide).unwrap().query, None);
    assert_eq!(c.get(&close).unwrap().query, Some(QueryId("person".into())));
    // Another query takes the close-up over, with a basis of its own: the
    // entry survives the sync and is that query's from then on.
    let source = SourceId("cam".into());
    let taken = desired_shots(&[SourceShots {
        id: &source,
        name: "Stage",
        subjects: vec![SubjectShots {
            id: SubjectId(1),
            bbox: person(0.3),
            extent: Extent::Object,
            plans: vec![ShotPlan {
                preset: p[1].clone(),
                basis: Basis::Person,
                query: QueryId("singer".into()),
                query_name: "Singer".into(),
            }],
        }],
    }]);
    let (added, removed) = c.sync(taken, &[A], A, &FramerConfig::default());
    assert!(added.is_empty());
    assert_eq!(removed, [ShotId("cam/1/medium".into())]);
    let e = c.get(&close).unwrap();
    assert_eq!(e.query, Some(QueryId("singer".into())));
    assert_eq!(
        (e.shot.name.as_str(), e.basis),
        ("Singer 1 Close", Basis::Person)
    );
}

#[test]
fn several_sources_prefix_names_with_the_source() {
    let (a, b) = (SourceId("a".into()), SourceId("b".into()));
    let s = desired_shots(&[
        SourceShots {
            id: &a,
            name: "Left",
            subjects: vec![],
        },
        SourceShots {
            id: &b,
            name: "Right",
            subjects: vec![],
        },
    ]);
    assert_eq!(s[0].shot.name, "Left Wide");
    assert_eq!(s[1].shot.name, "Right Wide");
    assert_eq!(s[1].source, 1);
}

#[test]
fn sync_keeps_surviving_entries_and_reports_changes() {
    let p = presets();
    let mut c = Catalog::new();
    let (added, removed) = c.sync(specs(&[1], &p), &[A], A, &FramerConfig::default());
    assert_eq!(added.len(), 3);
    assert!(removed.is_empty());
    c.mark_on_program(&ShotId("cam/1/medium".into()), Duration::from_secs(3));
    let (added, removed) = c.sync(specs(&[1, 2], &p), &[A], A, &FramerConfig::default());
    assert_eq!(added.len(), 2);
    assert!(removed.is_empty());
    let kept = c.get(&ShotId("cam/1/medium".into())).unwrap();
    assert_eq!(kept.last_on_program, Some(Duration::from_secs(3)));
    let (added, removed) = c.sync(specs(&[2], &p), &[A], A, &FramerConfig::default());
    assert!(added.is_empty());
    assert_eq!(
        removed,
        [ShotId("cam/1/close".into()), ShotId("cam/1/medium".into())]
    );
    assert_eq!(c.len(), 3);
    assert!(c.get(&ShotId("cam/1/medium".into())).is_none());
}

#[test]
fn tracking_shots_follow_their_subject_and_settle() {
    let p = presets();
    let mut c = Catalog::new();
    c.sync(specs(&[1], &p), &[A], A, &FramerConfig::default());
    let moved = person(0.6);
    let facts = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: moved,
            extent: Extent::Object,
            tracking: true,
            sure: true,
        })
    };
    c.step(1.0 / 30.0, &[live(0)], facts, A);
    let early = c.get(&ShotId("cam/1/medium".into())).unwrap().clone();
    assert_eq!(early.status, ShotStatus::Tracking);
    assert!(early.settled < 0.5, "{}", early.settled);
    // The subject jumped out of the picture: the shot shows too little of
    // it for the director (whose floor is 0.3) until the camera gets there.
    assert!(early.quality < 0.3, "{}", early.quality);
    // The picture holds the subject well before the camera comes to rest
    // (within two thirds of a second, against over a second more to
    // settle), and from then on the shot counts in full: quality is about
    // what is in the picture, settledness about the camera.
    let (mut shown_from, mut settled_from) = (None, None);
    for i in 0..300 {
        c.step(1.0 / 30.0, &[live(0)], facts, A);
        let e = c.get(&ShotId("cam/1/medium".into())).unwrap();
        if e.quality == 1.0 {
            shown_from.get_or_insert(i);
        } else {
            assert!(shown_from.is_none(), "tick {i}: {}", e.quality);
        }
        if e.settled > 0.6 {
            settled_from.get_or_insert(i);
        }
    }
    let (shown_from, settled_from) = (shown_from.unwrap(), settled_from.unwrap());
    assert!(shown_from < 20, "{shown_from}");
    assert!(
        settled_from > shown_from + 20,
        "{shown_from} {settled_from}"
    );
    let late = c.get(&ShotId("cam/1/medium".into())).unwrap();
    assert!(late.settled > 0.8, "{}", late.settled);
    assert_eq!(late.quality, 1.0);
    assert!(late.crop.contains_rect(&moved));
    assert!(late.available);
}

#[test]
fn a_subject_that_is_not_believed_is_framed_as_before_and_scores_nothing() {
    let p = presets();
    let mut c = Catalog::new();
    c.sync(specs(&[1, 2], &p), &[A], A, &FramerConfig::default());
    // Subject 1 is believed, subject 2 is not (its tracker is in doubt, or
    // the detector has stopped vouching for it); both stand where they
    // stood.
    let facts = |_: usize, id: SubjectId| {
        Some(SubjectFacts {
            bbox: person(0.2 + 0.1 * id.0 as f64),
            extent: Extent::Object,
            tracking: true,
            sure: id == SubjectId(1),
        })
    };
    for _ in 0..30 {
        c.step(1.0 / 30.0, &[live(0)], facts, A);
    }
    for size in ["medium", "close"] {
        let sure = c.get(&ShotId(format!("cam/1/{size}"))).unwrap();
        let unsure = c.get(&ShotId(format!("cam/2/{size}"))).unwrap();
        assert_eq!((sure.status, sure.quality), (ShotStatus::Tracking, 1.0));
        assert_eq!((unsure.status, unsure.quality), (ShotStatus::Tracking, 0.0));
        // Doubt changes the score and nothing else: the shot stays
        // framed, settled and available for the operator.
        assert_eq!(unsure.settled, 1.0);
        assert!(unsure.available);
        assert!(unsure.crop.contains_rect(&person(0.4)));
    }
}

/// A catalog for one object at `bbox` with a close shot, `cam/1/close`.
fn close_on(bbox: Rect) -> Catalog {
    let source = SourceId("cam".into());
    let close = [Preset::new("close", "Close", ShotSize::Close)];
    let specs = desired_shots(&[SourceShots {
        id: &source,
        name: "Stage",
        subjects: vec![SubjectShots {
            id: SubjectId(1),
            bbox,
            extent: Extent::Object,
            plans: plans(&close, Basis::Object),
        }],
    }]);
    let mut c = Catalog::new();
    c.sync(specs, &[A], A, &FramerConfig::default());
    c
}

#[test]
fn a_shot_at_rest_scores_in_full_wherever_in_its_dead_zone_it_rests() {
    // A close shot of a thing as wide as it is high in the picture: it
    // fills the crop to 92 % both ways. The thing shifts by a little less
    // than the pan's and the tilt's dead zones and grows by less than the
    // zoom's: the camera stays where it is, off its ideal framing, which
    // is what a dead zone is for, and now cuts a strip off the thing on
    // two sides.
    let thing = Rect::new(0.3, 0.3, 0.3, 0.3);
    let mut c = close_on(thing);
    let id = ShotId("cam/1/close".into());
    let before = c.get(&id).unwrap().crop;
    assert!((thing.w / before.w - 0.92).abs() < 1e-9, "{before:?}");
    let nudged = Rect::new(
        thing.x + 0.07 * before.w - 0.03 * thing.w,
        thing.y + 0.045 * before.h - 0.03 * thing.h,
        thing.w * 1.06,
        thing.h * 1.06,
    );
    let facts = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: nudged,
            extent: Extent::Object,
            tracking: true,
            sure: true,
        })
    };
    // The shot shows as much as its framer means it to, and scores the
    // same as its neighbours that happen to rest dead on target.
    for _ in 0..90 {
        c.step(1.0 / 30.0, &[live(0)], facts, A);
        assert_eq!(c.get(&id).unwrap().quality, 1.0);
    }
    let e = c.get(&id).unwrap();
    assert_eq!(e.crop, before, "the camera rested");
    assert!(e.settled < 0.8, "and it rests off its ideal: {}", e.settled);
    assert_ne!(e.ideal, Some(e.crop));
    // That is the framer's slack at work: by the picture alone the shot
    // is short of showing its subject in full.
    let ideal = e.ideal.unwrap();
    let bare = score::shown(&nudged, &ideal, &e.crop, (0.0, 0.0));
    assert!(bare < score::FULL, "{bare}");
    assert!(score::quality(true, bare) < 1.0);
}

#[test]
fn a_close_shot_of_a_whole_person_is_scored_by_what_it_is_meant_to_show() {
    // The close shot of a standing person holds their head and shoulders
    // and leaves the rest of them out, as it should: it shows all it is
    // meant to and scores in full, at rest and on the way.
    let p = presets();
    let mut c = person_catalog(&p, Basis::Person, 3.0);
    let id = ShotId("cam/1/close".into());
    let e = c.get(&id).unwrap().clone();
    assert!(!e.crop.contains_rect(&person(0.4)), "{:?}", e.crop);
    assert!(e.crop.bottom() < person(0.4).bottom());
    assert_eq!((e.quality, e.settled), (1.0, 1.0));
    // They are a fifth of the picture to the side at once. The camera
    // travels; its picture has their head and shoulders again well before
    // it is back within reach of its ideal framing, and from then on the
    // shot scores in full, though the picture never holds the whole of
    // them.
    let moved = person(0.6);
    let facts = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: moved,
            extent: Extent::Person,
            tracking: true,
            sure: true,
        })
    };
    c.step(1.0 / 30.0, &[live(0)], facts, A);
    assert_eq!(c.get(&id).unwrap().quality, 0.0, "gone from the picture");
    let mut in_full_from = None;
    for i in 0..120 {
        c.step(1.0 / 30.0, &[live(0)], facts, A);
        let e = c.get(&id).unwrap();
        assert!(!e.crop.contains_rect(&moved));
        if e.quality == 1.0 && in_full_from.is_none() {
            in_full_from = Some(i);
            assert!(e.settled < 0.5, "tick {i}: {}", e.settled);
        }
        assert!(in_full_from.is_none() || e.quality == 1.0, "tick {i}");
    }
    assert!(
        in_full_from.is_some_and(|i| (20..45).contains(&i)),
        "{in_full_from:?}"
    );
}

#[test]
fn a_crop_never_leaves_the_source_picture() {
    // A subject at the right edge of the picture steps toward the camera
    // and grows 10%: enough to make its shots zoom out, too little to make
    // them pan. Their crops hug the edge, and used to hang 4.5% of their
    // width over it for as long as the subject stood there.
    let p = presets();
    let source = SourceId("cam".into());
    let at_the_edge = |scale: f64| Rect::new(0.9, 0.3, 0.08, 0.3 * scale);
    let mut c = Catalog::new();
    let specs = desired_shots(&[SourceShots {
        id: &source,
        name: "Stage",
        subjects: vec![SubjectShots {
            id: SubjectId(1),
            bbox: at_the_edge(1.0),
            extent: Extent::Object,
            plans: plans(&p, Basis::Object),
        }],
    }]);
    c.sync(specs, &[A], A, &FramerConfig::default());
    let medium = ShotId("cam/1/medium".into());
    let before = c.get(&medium).unwrap().crop;
    assert!((before.right() - 1.0).abs() < 1e-12, "{before:?}");
    let facts = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: at_the_edge(1.1),
            extent: Extent::Object,
            tracking: true,
            sure: true,
        })
    };
    for tick in 0..300 {
        c.step(1.0 / 30.0, &[live(0)], facts, A);
        for e in c.entries() {
            let r = e.crop;
            let outside = [-r.x, -r.y, r.right() - 1.0, r.bottom() - 1.0]
                .into_iter()
                .fold(0.0, f64::max);
            assert!(outside < 1e-12, "tick {tick}, {:?}: {r:?}", e.shot.id);
        }
    }
    // The shot did zoom out, and its crop still hugs the edge, like its
    // ideal crop.
    let after = c.get(&medium).unwrap();
    let ideal = after.ideal.unwrap();
    assert!((after.crop.w - 1.1 * before.w).abs() < 1e-3, "{after:?}");
    assert!((after.crop.w - ideal.w).abs() < 1e-3, "{after:?}");
    assert!((after.crop.x - ideal.x).abs() < 1e-3, "{after:?}");
    assert!((after.crop.right() - 1.0).abs() < 1e-12, "{after:?}");
}

#[test]
fn whole_people_too_small_for_their_size_are_flagged_from_the_start() {
    let p = presets();
    let source = SourceId("cam".into());
    let subject = |extent| SubjectShots {
        id: SubjectId(1),
        bbox: person(0.4),
        extent,
        plans: plans(&p, Basis::Person),
    };
    let sync = |extent| {
        let mut c = Catalog::new();
        let specs = desired_shots(&[SourceShots {
            id: &source,
            name: "Stage",
            subjects: vec![subject(extent)],
        }]);
        c.sync(specs, &[A], A, &FramerConfig::default());
        c
    };
    let close = ShotId("cam/1/close".into());
    // A whole person 0.3 high needs about 16x for a close-up; 4x is the cap.
    let mut c = sync(Extent::Person);
    assert!(c.get(&close).unwrap().limited_by_zoom);
    let facts = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: person(0.4),
            extent: Extent::Person,
            tracking: true,
            sure: true,
        })
    };
    c.step(1.0 / 30.0, &[live(0)], facts, A);
    assert!(c.get(&close).unwrap().limited_by_zoom);
    assert!(!c.get(&ShotId("cam/wide".into())).unwrap().limited_by_zoom);
    // The same box as an object fills the frame by the fill rule.
    assert!(!sync(Extent::Object).get(&close).unwrap().limited_by_zoom);
}

/// A catalog for one subject at `person(0.4)`, a whole person, with
/// `presets` on `basis`, stepped for `secs` while tracking.
fn person_catalog(presets: &[Preset], basis: Basis, secs: f64) -> Catalog {
    let source = SourceId("cam".into());
    let mut c = Catalog::new();
    let specs = desired_shots(&[SourceShots {
        id: &source,
        name: "Stage",
        subjects: vec![SubjectShots {
            id: SubjectId(1),
            bbox: person(0.4),
            extent: Extent::Person,
            plans: plans(presets, basis),
        }],
    }]);
    c.sync(specs, &[A], A, &FramerConfig::default());
    let facts = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: person(0.4),
            extent: Extent::Person,
            tracking: true,
            sure: true,
        })
    };
    for _ in 0..(secs * 30.0) as usize {
        c.step(1.0 / 30.0, &[live(0)], facts, A);
    }
    c
}

#[test]
fn an_object_basis_keeps_the_fill_rule_on_a_person_box() {
    // "guitar close-up" answered with the whole player: the fill rule.
    let p = presets();
    let object = person_catalog(&p, Basis::Object, 2.0);
    let person = person_catalog(&p, Basis::Person, 2.0);
    let close = ShotId("cam/1/close".into());
    let fill = object.get(&close).unwrap();
    assert!(
        (fill.crop.h - 0.3 / ShotSize::Close.fill()).abs() < 0.02,
        "{:?}",
        fill.crop
    );
    assert!(!fill.limited_by_zoom);
    assert!(person.get(&close).unwrap().limited_by_zoom);
}

#[test]
fn zoom_limited_shots_that_look_alike_are_marked_once() {
    // A whole person 0.3 high: Medium needs about 7.7x and Medium close
    // about 10x, so both are drawn at the 4x ceiling.
    let p = vec![
        Preset::new("medium", "Medium", ShotSize::Medium),
        Preset::new("medium_close", "Medium close", ShotSize::MediumClose),
        Preset::new("full", "Full", ShotSize::Full),
    ];
    let c = person_catalog(&p, Basis::Person, 6.0);
    let get = |id: &str| c.get(&ShotId(id.into())).unwrap();
    assert!(get("cam/1/medium").limited_by_zoom && get("cam/1/medium_close").limited_by_zoom);
    assert_eq!(get("cam/1/medium").same_picture_as, None);
    assert_eq!(
        get("cam/1/medium_close").same_picture_as,
        Some(ShotId("cam/1/medium".into()))
    );
    // A reachable shot and the wide are never marked.
    assert!(!get("cam/1/full").limited_by_zoom);
    assert_eq!(get("cam/1/full").same_picture_as, None);
    assert_eq!(get("cam/wide").same_picture_as, None);
    // A different ceiling makes a different picture.
    let wider = vec![
        Preset::new("medium", "Medium", ShotSize::Medium),
        Preset {
            max_zoom: 8.0,
            ..Preset::new("close", "Close", ShotSize::Close)
        },
    ];
    let c = person_catalog(&wider, Basis::Person, 6.0);
    assert_eq!(
        c.get(&ShotId("cam/1/close".into()))
            .unwrap()
            .same_picture_as,
        None
    );
}

#[test]
fn lost_subjects_hold_and_score_zero() {
    let p = presets();
    let mut c = Catalog::new();
    c.sync(specs(&[1], &p), &[A], A, &FramerConfig::default());
    let before = c.get(&ShotId("cam/1/close".into())).unwrap().crop;
    let lost = |_: usize, _: SubjectId| {
        Some(SubjectFacts {
            bbox: person(0.9),
            extent: Extent::Object,
            tracking: false,
            sure: true,
        })
    };
    for _ in 0..60 {
        c.step(1.0 / 30.0, &[live(0)], lost, A);
    }
    let e = c.get(&ShotId("cam/1/close".into())).unwrap();
    assert_eq!(e.status, ShotStatus::Lost);
    assert_eq!(e.quality, 0.0);
    assert_eq!(e.crop, before);
    assert!(e.available);
}

#[test]
fn unavailable_sources_make_every_shot_unavailable() {
    let p = presets();
    let mut c = Catalog::new();
    c.sync(specs(&[1], &p), &[A], A, &FramerConfig::default());
    let down = [SourceFacts {
        aspect: A,
        available: false,
    }];
    c.step(1.0 / 30.0, &down, |_, _| None, A);
    assert!(c.entries().iter().all(|e| !e.available && e.quality == 0.0));
    assert!(!c.is_available(&ShotId("cam/wide".into())));
    assert!(!c.is_available(&ShotId("nope".into())));
    c.step(1.0 / 30.0, &[live(0)], |_, _| None, A);
    let wide = c.get(&ShotId("cam/wide".into())).unwrap();
    assert_eq!((wide.status, wide.quality), (ShotStatus::Wide, 1.0));
    assert_eq!(wide.crop, Rect::FULL);
}

#[test]
fn wide_crop_fits_the_output_aspect() {
    let r = wide_crop(A, 1.0);
    assert!((r.h - 1.0).abs() < 1e-12);
    assert!((r.w - 9.0 / 16.0).abs() < 1e-12);
    assert!(Rect::FULL.contains_rect(&r));
    let r = wide_crop(4.0 / 3.0, A);
    assert!((r.w - 1.0).abs() < 1e-12 && r.h < 1.0);
}
