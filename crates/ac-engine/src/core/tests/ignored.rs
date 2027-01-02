//! Areas of a source's picture that the studio ignores (spec M6): a box
//! that a pass returns inside them, found or faint, makes nothing and
//! speaks for nobody, and the operator is told how many there were; a
//! command replaces a source's areas while the engine runs, gives up the
//! subjects that lie in the new ones (but for the one on air and a pinned
//! one) and is refused whole when its list is none.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ac_core::IgnoredAreas;

use super::*;
use crate::config::SourceEntry;
use crate::snapshot::MatchView;

/// The boxes of the rig's `n` subjects on its first frame, where
/// [`Rig::standing_still`] stops the picture.
fn standing(n: u32) -> Vec<Rect> {
    let pattern = SyntheticPattern::new(W, H, FPS, n).unwrap();
    let first = pattern.frame(&cam(), 0);
    let boxes: Vec<Rect> = pattern
        .ground_truth(first.pts)
        .iter()
        .map(|g| g.bbox)
        .collect();
    // The tests below mark one subject's box and mean that subject alone.
    for (i, a) in boxes.iter().enumerate() {
        let alone = IgnoredAreas::new(vec![*a]).unwrap();
        for (j, b) in boxes.iter().enumerate() {
            assert_eq!(alone.ignores(b), i == j, "{a:?} and {b:?}");
        }
    }
    boxes
}

/// The command that marks `areas` on the rig's source.
fn mark(areas: &[Rect]) -> EngineCommand {
    EngineCommand::SetIgnored {
        source: cam(),
        areas: areas.to_vec(),
    }
}

/// What the newest pass found for the rig's one query.
fn feedback(rig: &Rig) -> MatchView {
    rig.snapshot().queries[0].matches[0].clone()
}

/// The number of the subject listed at `place`, if one is.
fn at(rig: &Rig, place: &Rect) -> Option<SubjectId> {
    let snap = rig.snapshot();
    let mut there = snap.subjects.iter().filter(|s| s.bbox.iou(place) > 0.5);
    let found = there.next().map(|s| s.id);
    assert!(there.next().is_none(), "two subjects at one place");
    found
}

/// The numbers of the subjects listed, in rising order.
fn listed(rig: &Rig) -> Vec<u32> {
    let mut ids: Vec<u32> = rig.snapshot().subjects.iter().map(|s| s.id.0).collect();
    ids.sort_unstable();
    ids
}

/// Puts the wide shot on program and on preview, so that no subject is
/// on air.
fn off_air(rig: &mut Rig) {
    preview_and_cut(rig, "cam/wide");
    rig.apply(EngineCommand::SetPreview {
        shot: shot("cam/wide"),
    })
    .unwrap();
}

/// The ids of the shots of subjects, in catalog order.
fn subject_shots(rig: &Rig) -> Vec<String> {
    let snap = rig.snapshot();
    snap.subject_shots().map(|s| s.id.0.clone()).collect()
}

#[test]
fn a_box_in_an_area_of_the_config_makes_no_subject() {
    let boxes = standing(2);
    let mut c = config(2);
    c.sources[0].ignore = vec![boxes[0]];
    let mut rig = Rig::new(c).standing_still();
    rig.run_secs(2.0);
    assert_eq!(at(&rig, &boxes[0]), None);
    assert_eq!(at(&rig, &boxes[1]), Some(SubjectId(1)));
    assert_eq!(listed(&rig), [1], "the only subject, and the first number");
    assert_eq!(subject_shots(&rig), ["cam/1/medium", "cam/1/close"]);
    let snap = rig.snapshot();
    let src = &snap.sources[0];
    assert_eq!(src.ignore, [boxes[0]]);
    assert_eq!(src.subjects, 1);
    assert_eq!((src.vision.created, src.vision.retired), (1, 0));
    assert!(src.discovery.applied >= 2, "passes were applied throughout");
    // The operator is told what the pass found outside the area, and how
    // many boxes lay in it.
    let told = feedback(&rig);
    assert_eq!((told.count, told.kept, told.ignored), (1, 1, 1));
    assert_eq!(told.best, Some(0.9));
}

#[test]
fn without_areas_nothing_is_left_out() {
    let boxes = standing(2);
    let mut rig = Rig::new(config(2)).standing_still();
    rig.run_secs(2.0);
    assert!(at(&rig, &boxes[0]).is_some() && at(&rig, &boxes[1]).is_some());
    assert!(rig.snapshot().sources[0].ignore.is_empty());
    let told = feedback(&rig);
    assert_eq!((told.count, told.kept, told.ignored), (2, 2, 0));
}

#[test]
fn marking_an_area_gives_up_the_subject_in_it_at_once_and_for_good() {
    let boxes = standing(2);
    let mut rig = Rig::new(config(2)).standing_still();
    rig.run_secs(2.0);
    let gone = at(&rig, &boxes[0]).unwrap();
    let stays = at(&rig, &boxes[1]).unwrap();
    assert_eq!(rig.apply(mark(&[boxes[0]])), Ok(CommandReply::Done));
    // No tick has passed.
    assert_eq!(listed(&rig), [stays.0]);
    let snap = rig.snapshot();
    assert_eq!(snap.sources[0].ignore, [boxes[0]]);
    assert_eq!(snap.sources[0].vision.retired, 1);
    assert_eq!(snap.sources[0].vision.retired_by.ignored, 1);
    rig.step();
    let mine = format!("cam/{}/", stays.0);
    assert!(subject_shots(&rig).iter().all(|id| id.starts_with(&mine)));
    assert_eq!(subject_shots(&rig).len(), 2);
    assert!(
        rig.snapshot()
            .shot(&shot(&format!("cam/{}/medium", gone.0)))
            .is_none()
    );
    // The detector goes on returning the box; nothing is made of it.
    rig.run_secs(6.0);
    assert_eq!(listed(&rig), [stays.0]);
    let snap = rig.snapshot();
    assert_eq!(snap.sources[0].vision.created, 2, "nobody new");
    assert_eq!(snap.sources[0].vision.retired, 1);
    assert_eq!(snap.subjects[0].state, TrackState::Tracking);
    let told = feedback(&rig);
    assert_eq!((told.count, told.kept, told.ignored), (1, 1, 1));
}

#[test]
fn an_empty_list_ignores_nothing_again() {
    let boxes = standing(2);
    let mut c = config(2);
    c.sources[0].ignore = vec![boxes[0]];
    let mut rig = Rig::new(c).standing_still();
    rig.run_secs(2.0);
    assert_eq!(listed(&rig), [1]);
    assert_eq!(rig.apply(mark(&[])), Ok(CommandReply::Done));
    assert!(rig.snapshot().sources[0].ignore.is_empty());
    assert_eq!(listed(&rig), [1], "clearing gives nobody up");
    rig.run_secs(2.0);
    assert_eq!(at(&rig, &boxes[0]), Some(SubjectId(2)), "found as new");
    assert_eq!(at(&rig, &boxes[1]), Some(SubjectId(1)));
    let told = feedback(&rig);
    assert_eq!((told.count, told.kept, told.ignored), (2, 2, 0));
    assert_eq!(rig.snapshot().sources[0].vision.retired, 0);
}

#[test]
fn a_new_list_replaces_the_old_one_whole() {
    let boxes = standing(3);
    let mut c = config(3);
    c.sources[0].ignore = vec![boxes[0]];
    let mut rig = Rig::new(c).standing_still();
    rig.run_secs(2.0);
    assert_eq!(at(&rig, &boxes[0]), None);
    let second = at(&rig, &boxes[1]).unwrap();
    let third = at(&rig, &boxes[2]).unwrap();
    // The second subject's place instead of the first's: the very box
    // the detector gives it. Its tracker has carried the subject's own
    // box a little way out of that by now, and the subject goes all the
    // same, by the box the detector gave it last.
    let own = rig.snapshot().subjects[0].bbox;
    assert_eq!(rig.snapshot().subjects[0].id, second);
    let marked = IgnoredAreas::new(vec![boxes[1]]).unwrap();
    assert!(!marked.ignores(&own), "{own:?} in {:?}", boxes[1]);
    // The snapshot gives that box too, so a window can say beforehand
    // who a list would give up.
    assert_eq!(rig.snapshot().subjects[0].anchor, boxes[1]);
    rig.apply(mark(&[boxes[1]])).unwrap();
    assert_eq!(listed(&rig), [third.0]);
    rig.run_secs(2.0);
    assert!(at(&rig, &boxes[0]).is_some(), "no longer left out");
    assert_eq!(at(&rig, &boxes[1]), None);
    assert_eq!(at(&rig, &boxes[2]), Some(third));
    assert!(listed(&rig).iter().all(|id| *id != second.0));
    let snap = rig.snapshot();
    assert_eq!(snap.sources[0].ignore, [boxes[1]]);
    assert_eq!(snap.sources[0].vision.retired_by.ignored, 1);
    // Two rectangles at once.
    rig.apply(mark(&[boxes[0], boxes[2]])).unwrap();
    rig.run_secs(2.0);
    assert_eq!(at(&rig, &boxes[0]), None);
    assert!(at(&rig, &boxes[1]).is_some());
    assert_eq!(at(&rig, &boxes[2]), None);
    let snap = rig.snapshot();
    assert_eq!(snap.sources[0].ignore, [boxes[0], boxes[2]]);
    assert_eq!(snap.sources[0].vision.retired_by.ignored, 3);
    let told = feedback(&rig);
    assert_eq!((told.count, told.kept, told.ignored), (1, 1, 2));
}

#[test]
fn the_subject_on_air_and_a_pinned_one_stay_until_they_are_neither() {
    let boxes = standing(3);
    let mut rig = Rig::new(config(3)).standing_still();
    rig.run_secs(2.0);
    let ids: Vec<SubjectId> = boxes.iter().map(|b| at(&rig, b).unwrap()).collect();
    preview_and_cut(&mut rig, &format!("cam/{}/medium", ids[0].0));
    rig.apply(EngineCommand::Pin {
        source: cam(),
        subject: ids[1],
        pinned: true,
    })
    .unwrap();
    // The whole picture: every subject lies in it.
    rig.apply(mark(&[Rect::FULL])).unwrap();
    assert_eq!(listed(&rig), [ids[0].0, ids[1].0], "the third is gone");
    assert_eq!(rig.snapshot().sources[0].vision.retired_by.ignored, 1);
    rig.run_secs(1.0);
    assert_eq!(listed(&rig), [ids[0].0, ids[1].0]);
    let snap = rig.snapshot();
    let on_air = snap
        .shot(&shot(&format!("cam/{}/medium", ids[0].0)))
        .unwrap();
    assert!(on_air.tally.program, "the program kept its shot");
    // Marking again while they are on air and pinned changes nothing.
    rig.apply(mark(&[Rect::FULL])).unwrap();
    assert_eq!(listed(&rig), [ids[0].0, ids[1].0]);
    // Off air, the first goes at the next marking; unpinned, the second.
    off_air(&mut rig);
    rig.apply(mark(&[Rect::FULL])).unwrap();
    assert_eq!(listed(&rig), [ids[1].0]);
    rig.apply(EngineCommand::Pin {
        source: cam(),
        subject: ids[1],
        pinned: false,
    })
    .unwrap();
    rig.apply(mark(&[Rect::FULL])).unwrap();
    assert_eq!(listed(&rig), Vec::<u32>::new());
    assert_eq!(rig.snapshot().sources[0].vision.retired_by.ignored, 3);
    rig.run_secs(2.0);
    assert_eq!(listed(&rig), Vec::<u32>::new(), "and nobody comes back");
    assert_eq!(feedback(&rig).ignored, 3);
    assert_eq!(feedback(&rig).count, 0);
    assert_eq!(feedback(&rig).best, None);
}

#[test]
fn a_subject_spared_on_air_is_no_longer_found_and_ends_by_the_clock() {
    let boxes = standing(2);
    let mut rig = Rig::new(config(2)).standing_still();
    rig.run_secs(2.0);
    let first = at(&rig, &boxes[0]).unwrap();
    preview_and_cut(&mut rig, &format!("cam/{}/medium", first.0));
    rig.apply(mark(&[boxes[0]])).unwrap();
    // Nothing speaks for it any more: it is lost where it stands, and
    // stays listed for the program's sake.
    rig.run_secs(8.0);
    let snap = rig.snapshot();
    let kept = snap.subjects.iter().find(|s| s.id == first).unwrap();
    assert_eq!(kept.state, TrackState::Lost);
    assert!(kept.protected);
    // Off air it is given up by the store's own clock, without a marking.
    off_air(&mut rig);
    rig.run_secs(40.0);
    assert!(listed(&rig).iter().all(|id| *id != first.0));
    let by = rig.snapshot().sources[0].vision.retired_by;
    assert_eq!(by.ignored, 0, "the clock's reason, not the marking's");
    assert_eq!(by.expired, 1);
}

#[test]
fn a_command_for_no_source_or_with_no_list_of_areas_changes_nothing() {
    let boxes = standing(2);
    let mut c = config(2);
    c.sources[0].ignore = vec![boxes[0]];
    let mut rig = Rig::new(c).standing_still();
    rig.run_secs(2.0);
    let before = rig.snapshot();
    let nobody = SourceId("side".into());
    assert_eq!(
        rig.apply(EngineCommand::SetIgnored {
            source: nobody.clone(),
            areas: vec![Rect::FULL],
        }),
        Err(CommandError::UnknownSource(nobody))
    );
    let refused = |rig: &mut Rig, areas: Vec<Rect>, why: &str| {
        assert_eq!(
            rig.apply(mark(&areas)),
            Err(CommandError::Invalid(format!("ignore: {why}"))),
        );
    };
    refused(&mut rig, vec![Rect::FULL; 9], "9 areas, at most 8 allowed");
    refused(
        &mut rig,
        vec![Rect::FULL, Rect::new(0.2, 0.2, 0.0, 0.5)],
        "area 2 needs a width and a height above 0",
    );
    refused(
        &mut rig,
        vec![Rect::new(f64::NAN, 0.2, 0.3, 0.5)],
        "area 1 has a number that is none",
    );
    refused(
        &mut rig,
        vec![Rect::new(0.2, 1.0, 0.3, 0.5)],
        "area 1 lies outside the picture (0 to 1 on both axes)",
    );
    // A list with one bad rectangle takes none of its good ones either:
    // the whole picture was the first entry of two refused lists.
    let after = rig.snapshot();
    assert_eq!(after.sources[0].ignore, [boxes[0]]);
    assert_eq!(after.subjects, before.subjects);
    assert_eq!(after.sources[0].vision, before.sources[0].vision);
    rig.run_secs(1.0);
    assert_eq!(listed(&rig), [1]);
}

#[test]
fn a_pass_on_its_way_is_read_with_the_areas_as_they_are_when_it_arrives() {
    let boxes = standing(2);
    // Marked while the first pass is out: its box there makes nothing.
    let mut rig = Rig::new(config(2)).standing_still();
    feedback_pending(&mut rig);
    assert!(listed(&rig).is_empty());
    rig.apply(mark(&[boxes[0]])).unwrap();
    rig.step();
    assert_eq!(at(&rig, &boxes[0]), None);
    assert!(at(&rig, &boxes[1]).is_some());
    assert_eq!(feedback(&rig).ignored, 1);
    // Cleared while a pass is out: its box there is taken.
    let mut c = config(2);
    c.sources[0].ignore = vec![boxes[0]];
    let mut rig = Rig::new(c).standing_still();
    feedback_pending(&mut rig);
    rig.apply(mark(&[])).unwrap();
    rig.step();
    assert!(at(&rig, &boxes[0]).is_some());
    assert!(at(&rig, &boxes[1]).is_some());
    assert_eq!(feedback(&rig).ignored, 0);
}

/// Runs until a pass waits to be applied on the next tick.
fn feedback_pending(rig: &mut Rig) {
    for _ in 0..120 {
        if !rig.pending.is_empty() {
            return;
        }
        rig.step();
    }
    panic!("no discovery request in 4 s");
}

/// A detector that returns the boxes `found` for every query at score 0.9
/// while `on` is set, and nothing otherwise.
fn switched(found: Vec<Rect>, on: Arc<AtomicBool>) -> ScriptedDetector {
    ScriptedDetector::from_fn("switched", move |_, queries| {
        if !on.load(Ordering::SeqCst) {
            return Ok(Vec::new());
        }
        let all = queries.iter().flat_map(|q| {
            found.iter().map(|bbox| Detection {
                query: q.id.clone(),
                bbox: *bbox,
                score: 0.9,
                extent: Extent::Object,
            })
        });
        Ok(all.collect())
    })
}

/// Runs `secs` seconds in which every pass also returns a faint box at
/// each of `places` for the rig's query (score 0.2, under the store's
/// floor).
fn run_with_faint(rig: &mut Rig, secs: f64, places: &[Rect]) {
    let faint: Vec<Detection> = places
        .iter()
        .map(|bbox| Detection {
            query: QueryId("person".into()),
            bbox: *bbox,
            score: 0.2,
            extent: Extent::Object,
        })
        .collect();
    for _ in 0..(secs * FPS).round() as usize {
        rig.step();
        for pass in &mut rig.pending {
            pass.faint = faint.clone();
        }
    }
}

#[test]
fn a_faint_box_in_an_area_speaks_for_nobody() {
    let boxes = standing(2);
    // Both subjects are found and seen again, then the detector finds
    // neither and returns a faint box on the first: `marked` says whether
    // that box lies in an area by then. The first subject is on air
    // throughout, so a marking does not give it up.
    let first_after = |marked: bool| {
        let on = Arc::new(AtomicBool::new(true));
        let mut rig = Rig::new(config(2))
            .standing_still()
            .with_detector(switched(boxes.clone(), on.clone()));
        rig.run_secs(3.0);
        let first = at(&rig, &boxes[0]).unwrap();
        preview_and_cut(&mut rig, &format!("cam/{}/medium", first.0));
        if marked {
            rig.apply(mark(&[boxes[0]])).unwrap();
        }
        on.store(false, Ordering::SeqCst);
        run_with_faint(&mut rig, 8.0, &boxes[..1]);
        let snap = rig.snapshot();
        let kept = snap.subjects.iter().find(|s| s.id == first).unwrap();
        (kept.state, snap.sources[0].vision.glimpses)
    };
    let (state, glimpses) = first_after(false);
    assert_eq!(state, TrackState::Tracking, "faint boxes keep it");
    assert!(glimpses >= 4, "{glimpses} glimpses");
    let (state, glimpses) = first_after(true);
    assert_eq!(state, TrackState::Lost, "nothing speaks for it");
    assert_eq!(glimpses, 0);
}

#[test]
fn each_query_is_told_its_own_boxes_in_the_areas() {
    let boxes = standing(2);
    // A corner of the picture, and two lamps in it that only the second
    // query finds.
    let corner = Rect::new(0.8, 0.0, 0.2, 0.25);
    let lamps = [
        Rect::new(0.82, 0.02, 0.06, 0.1),
        Rect::new(0.9, 0.05, 0.06, 0.1),
    ];
    let people = boxes.clone();
    let detector = ScriptedDetector::from_fn("people-and-lamps", move |_, queries| {
        let all = queries.iter().flat_map(|q| {
            let found: &[Rect] = if q.prompt == "person" {
                &people
            } else {
                &lamps
            };
            found.iter().map(|bbox| Detection {
                query: q.id.clone(),
                bbox: *bbox,
                score: if q.prompt == "person" { 0.9 } else { 0.6 },
                extent: Extent::Object,
            })
        });
        Ok(all.collect())
    });
    let mut c = config(2);
    c.sources[0].ignore = vec![boxes[0], corner];
    let mut rig = Rig::new(c).standing_still().with_detector(detector);
    rig.apply(EngineCommand::AddQuery {
        name: "Lamp".into(),
        prompt: "lamp".into(),
        presets: Some(vec![Preset::new("medium", "Medium", ShotSize::Medium)]),
        literal: false,
    })
    .unwrap();
    rig.run_secs(3.0);
    let snap = rig.snapshot();
    let told = |name: &str| {
        let query = snap.queries.iter().find(|q| q.name == name).unwrap();
        let m = &query.matches[0];
        (m.count, m.kept, m.ignored, m.best)
    };
    assert_eq!(told("Person"), (1, 1, 1, Some(0.9)));
    assert_eq!(told("Lamp"), (0, 0, 2, None));
    assert_eq!(listed(&rig), [1], "one person, and no lamp");
}

#[test]
fn each_source_has_its_own_areas() {
    // Two sources that show the same standing picture.
    let boxes = standing(2);
    let mut c = config(2);
    let side = SourceEntry {
        id: "side".into(),
        ..c.sources[0].clone()
    };
    c.sources.push(side);
    c.sources[1].ignore = vec![boxes[1]];
    let ids = [cam(), SourceId("side".into())];
    let infos = ids.iter().map(|id| SourceInfo {
        id: id.clone(),
        width: W,
        height: H,
        fps: FPS,
        audio: None,
    });
    let mut core = EngineCore::new(&c, infos.collect(), &[true, true]).unwrap();
    let pattern = SyntheticPattern::new(W, H, FPS, 2).unwrap();
    let found = boxes.clone();
    let mut pending: Vec<DiscoveryResult> = Vec::new();
    let mut run = |core: &mut EngineCore, ticks: u64| {
        for _ in 0..ticks {
            let tick = core.ticks();
            let now = Duration::from_secs_f64(tick as f64 / FPS);
            let feeds: Vec<SourceFeed> = ids
                .iter()
                .map(|id| SourceFeed {
                    state: SourceState::Running,
                    frame: Some(VideoFrame {
                        seq: tick,
                        pts: pattern.frame_rate().pts(tick),
                        ..pattern.frame(id, 0)
                    }),
                    detector_loading: false,
                    error: None,
                    info: None,
                })
                .collect();
            let out = core.tick(now, &feeds, std::mem::take(&mut pending));
            for (source, req) in out.requests {
                let dets = req.queries.iter().flat_map(|q| {
                    found.iter().map(|bbox| Detection {
                        query: q.id.clone(),
                        bbox: *bbox,
                        score: 0.9,
                        extent: Extent::Object,
                    })
                });
                pending.push(DiscoveryResult {
                    source,
                    outcome: Ok(dets.collect()),
                    queries: req.queries.iter().map(|q| q.id.clone()).collect(),
                    frame: req.frame,
                    faint: Vec::new(),
                    latency: Duration::ZERO,
                });
            }
        }
    };
    // Where each source has a subject: at the first box, at the second.
    let places = |core: &EngineCore| -> Vec<(bool, bool)> {
        let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
        ids.iter()
            .map(|id| {
                let here = |place: &Rect| {
                    snap.subjects
                        .iter()
                        .any(|s| &s.source == id && s.bbox.iou(place) > 0.5)
                };
                (here(&boxes[0]), here(&boxes[1]))
            })
            .collect()
    };
    let areas = |core: &EngineCore| -> Vec<Vec<Rect>> {
        let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
        snap.sources.iter().map(|s| s.ignore.clone()).collect()
    };
    run(&mut core, 90);
    assert_eq!(places(&core), [(true, true), (true, false)]);
    assert_eq!(areas(&core), [vec![], vec![boxes[1]]]);
    // Marking the first source takes its subject there and leaves the
    // second source as it is, its own area included.
    let first = EngineCommand::SetIgnored {
        source: cam(),
        areas: vec![boxes[0]],
    };
    assert_eq!(core.apply(&first), Ok(CommandReply::Done));
    assert_eq!(places(&core), [(false, true), (true, false)]);
    assert_eq!(areas(&core), [vec![boxes[0]], vec![boxes[1]]]);
    run(&mut core, 90);
    assert_eq!(places(&core), [(false, true), (true, false)]);
    // And clearing the second leaves the first.
    let second = EngineCommand::SetIgnored {
        source: SourceId("side".into()),
        areas: Vec::new(),
    };
    assert_eq!(core.apply(&second), Ok(CommandReply::Done));
    run(&mut core, 90);
    assert_eq!(places(&core), [(false, true), (true, true)]);
    assert_eq!(areas(&core), [vec![boxes[0]], vec![]]);
    let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
    let by: Vec<u64> = snap
        .sources
        .iter()
        .map(|s| s.vision.retired_by.ignored)
        .collect();
    assert_eq!(by, [1, 0]);
    let told: Vec<(usize, usize)> = snap.queries[0]
        .matches
        .iter()
        .map(|m| (m.count, m.ignored))
        .collect();
    assert_eq!(told, [(1, 1), (2, 0)], "each source's own feedback");
}

#[test]
fn a_core_is_not_built_on_a_list_that_is_no_list_of_areas() {
    let mut c = config(1);
    c.sources[0].ignore = vec![Rect::new(0.1, 0.1, 0.5, 0.0)];
    let info = SourceInfo {
        id: cam(),
        width: W,
        height: H,
        fps: FPS,
        audio: None,
    };
    let Err(err) = EngineCore::new(&c, vec![info], &[true]) else {
        panic!("a core on no list of areas");
    };
    assert_eq!(
        err.to_string(),
        r#"invalid config: source "cam": ignore: area 1 needs a width and a height above 0"#
    );
}
