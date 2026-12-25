//! Alias shots: a second prompt that finds a subject makes its shots only
//! once two looks have found the subject under it, stops when 120 looks
//! running have found the subject without it, and neither renames nor
//! removes a shot that is on air (`ac_subjects::shot_queries` for the
//! count, [`crate::core`]'s shot planning for the air).
//!
//! Every scene is a still picture and a scripted detector, so a look is
//! counted by the tick that applies its answer ([`run_looks`]). The
//! detector looks once a second, as the rig does, except in the scenes
//! that count to 120 ([`QUICK_HZ`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ac_subjects::shot_queries;

use super::*;
use crate::config::preset_for;

/// Looks that must have found a subject under a second prompt before that
/// prompt makes shots for it: two.
const SHOT_LOOKS: u64 = shot_queries::SHOT_LOOKS as u64;

/// Looks running that found a subject without a second prompt, after
/// which that prompt makes no shots for it: 120.
const STALE_LOOKS: u64 = shot_queries::STALE_LOOKS as u64;

/// Looks a second in the scenes that count to [`STALE_LOOKS`]. Looks are
/// counted, not seconds, and at one look a second each of those scenes
/// would run through two minutes of ticks.
const QUICK_HZ: f64 = 10.0;

/// A speaker prompt that frames medium shots and a guitarist prompt that
/// frames close-ups.
const BAND: [(&str, &[ShotSize]); 2] = [
    ("Speaker", &[ShotSize::Medium]),
    ("Guitarist", &[ShotSize::Close]),
];

/// [`config`] for `people` people, with one query per `(name, sizes)`: its
/// id and its prompt the lowercase name, its presets the standard ones of
/// those sizes.
fn studio(people: u32, queries: &[(&str, &[ShotSize])]) -> StudioConfig {
    let mut c = config(people);
    c.queries = queries
        .iter()
        .map(|&(name, sizes)| QuerySettings {
            presets: Some(sizes.iter().map(|&s| PresetSpec::Size(s)).collect()),
            ..QuerySettings::new(name, &name.to_lowercase())
        })
        .collect();
    c
}

/// A rig for `c` on a still picture, whose detector answers its `n`th
/// look (from 1) with `script(n)`: `(query id, person)` pairs, each a
/// whole-person box of that query on that person of the picture (by
/// index, in the pattern's order). A pair whose query the look did not
/// ask for is left out, as a detector leaves out a prompt it was not
/// given.
fn stage(
    c: StudioConfig,
    mut script: impl FnMut(usize) -> Vec<(&'static str, usize)> + Send + 'static,
) -> Rig {
    let mut rig = Rig::new(c);
    let still = rig.pattern.frame(&cam(), 0);
    let boxes: Vec<Rect> = rig
        .pattern
        .ground_truth(still.pts)
        .iter()
        .map(|g| g.bbox)
        .collect();
    rig.still = Some(still);
    let mut look = 0;
    let detector = ScriptedDetector::from_fn("scripted-looks", move |_, asked| {
        look += 1;
        let found = script(look)
            .into_iter()
            .filter(|(query, _)| asked.iter().any(|q| q.id.0 == *query))
            .map(|(query, person)| Detection {
                query: QueryId(query.into()),
                bbox: boxes[person],
                score: 0.9,
                extent: Extent::Person,
            });
        Ok(found.collect())
    });
    rig.with_detector(detector)
}

/// One person: the speaker prompt finds them on every look, the guitarist
/// prompt from the second look on while `playing` is set. The first look
/// is the speaker's alone, so "speaker" is the subject's primary query.
fn player(playing: &Arc<AtomicBool>) -> Rig {
    player_at(playing, 1.0)
}

/// [`player`] with [`QUICK_HZ`] looks a second.
fn quick_player(playing: &Arc<AtomicBool>) -> Rig {
    player_at(playing, QUICK_HZ)
}

/// [`player`] with `rate_hz` looks a second.
fn player_at(playing: &Arc<AtomicBool>, rate_hz: f64) -> Rig {
    let playing = playing.clone();
    let mut c = studio(1, &BAND);
    c.discovery.rate_hz = rate_hz;
    stage(c, move |look| {
        let mut found = vec![("speaker", 0)];
        if look > 1 && playing.load(Ordering::SeqCst) {
            found.push(("guitarist", 0));
        }
        found
    })
}

/// Has the guitarist prompt of a scene find nobody from the next look on.
/// One more look is run first: at [`QUICK_HZ`] an answer with the guitar
/// may be on its way after a few ticks without a look.
fn put_the_guitar_down(rig: &mut Rig, playing: &AtomicBool) {
    run_looks(rig, 1);
    playing.store(false, Ordering::SeqCst);
}

/// How many of the detector's answers the core has applied.
fn looks(rig: &Rig) -> u64 {
    rig.snapshot().sources[0].discovery.applied
}

/// Runs until `n` more looks have been applied. The tick that applies the
/// last of them is the last one run, and no answer is on its way then, so
/// what the scene changes next holds from the next look on.
fn run_looks(rig: &mut Rig, n: u64) {
    let until = looks(rig) + n;
    while looks(rig) < until {
        rig.step();
    }
    assert!(rig.pending.is_empty(), "an answer is on its way");
}

/// The name of the shot `id`, if it exists.
fn name(rig: &Rig, id: &str) -> Option<String> {
    rig.core
        .catalog()
        .get(&shot(id))
        .map(|e| e.shot.name.clone())
}

/// The names of all shots, in display order.
fn names(rig: &Rig) -> Vec<String> {
    let entries = rig.core.catalog().entries();
    entries.iter().map(|e| e.shot.name.clone()).collect()
}

/// The guitarist query's id.
fn guitarist() -> QueryId {
    QueryId("guitarist".into())
}

/// Takes the rig's subject off program and preview: the wide goes on both.
fn leave_the_air(rig: &mut Rig) {
    preview_and_cut(rig, "cam/wide");
    rig.apply(EngineCommand::SetPreview {
        shot: shot("cam/wide"),
    })
    .unwrap();
    rig.run(2);
}

/// A guitarist, whom both prompts box, and a listener, whom the speaker
/// prompt boxes. On the twentieth look the detector gives the guitarist's
/// box to the listener (people-first matching picked the wrong person).
/// The listener answers "guitarist" from then on, and never gets a
/// guitarist's close-up: one look is a claim.
#[test]
fn one_stray_look_of_another_prompt_makes_none_of_its_shots() {
    let mut rig = stage(studio(2, &BAND), |look| {
        let guitar = if look == 20 { 1 } else { 0 };
        vec![("guitarist", guitar), ("speaker", 0), ("speaker", 1)]
    });
    for _ in 0..(60.0 * FPS) as usize {
        rig.step();
        let stray = name(&rig, "cam/2/close");
        assert_eq!(stray, None, "after {} looks", looks(&rig));
    }
    assert!(looks(&rig) >= 55);
    // "guitarist" sorts first, so it admitted the guitarist as subject 1.
    // Their speaker box made an alias, which every look but one has found.
    assert_eq!(
        names(&rig),
        [
            "Wide",
            "Guitarist 1 Close",
            "Speaker 1 Medium",
            "Speaker 2 Medium"
        ]
    );
    let store = rig.core.store(0).unwrap();
    assert_eq!(store.len(), 2);
    // The stray box was the listener, seen under another prompt: nothing
    // else was made of it.
    assert!(store.record(SubjectId(2)).unwrap().answers(&guitarist()));
}

/// Two prompts that box the same person on every look. The second
/// prompt's shots come with the second look and never flicker.
#[test]
fn two_prompts_that_always_find_one_person_keep_both_prompts_shots() {
    let mut rig = stage(studio(1, &BAND), |_| vec![("speaker", 0), ("guitarist", 0)]);
    run_looks(&mut rig, SHOT_LOOKS - 1);
    // "guitarist" sorts first and is the primary query. That the person
    // is a speaker too is one look's claim so far.
    assert_eq!(names(&rig), ["Wide", "Guitarist 1 Close"]);
    run_looks(&mut rig, 1);
    let both = ["Wide", "Guitarist 1 Close", "Speaker 1 Medium"];
    assert_eq!(names(&rig), both);
    for _ in 0..(60.0 * FPS) as usize {
        rig.step();
        assert_eq!(names(&rig), both, "after {} looks", looks(&rig));
    }
    assert_eq!(rig.core.store(0).unwrap().len(), 1);
}

/// A prompt that finds the person on every other look makes its shots
/// with the second look that finds them, and keeps them.
#[test]
fn a_prompt_that_finds_the_subject_on_every_other_look_keeps_its_shots() {
    let mut rig = stage(studio(1, &BAND), |look| {
        if look % 2 == 0 {
            vec![("speaker", 0), ("guitarist", 0)]
        } else {
            vec![("speaker", 0)]
        }
    });
    // Looks 1 to 3: the guitarist prompt found the speaker once.
    run_looks(&mut rig, 3);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
    run_looks(&mut rig, 1);
    let both = ["Wide", "Speaker 1 Medium", "Guitarist 1 Close"];
    assert_eq!(names(&rig), both);
    for _ in 0..(40.0 * FPS) as usize {
        rig.step();
        assert_eq!(names(&rig), both, "after {} looks", looks(&rig));
    }
}

/// A speaker who plays the guitar for a while and then puts it down. The
/// guitarist's close-up stays through 119 looks that find them without
/// the guitar and goes with the 120th, for good; for matching they
/// answer "guitarist" as before.
#[test]
fn the_shots_of_a_prompt_that_stopped_finding_the_subject_go() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = quick_player(&playing);
    run_looks(&mut rig, 4);
    assert_eq!(
        names(&rig),
        ["Wide", "Speaker 1 Medium", "Guitarist 1 Close"]
    );
    put_the_guitar_down(&mut rig, &playing);
    for without in 1..STALE_LOOKS {
        run_looks(&mut rig, 1);
        let close = name(&rig, "cam/1/close");
        assert_eq!(close.as_deref(), Some("Guitarist 1 Close"), "{without}");
    }
    run_looks(&mut rig, 1);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
    for _ in 0..(40.0 * FPS) as usize {
        rig.step();
        assert_eq!(name(&rig, "cam/1/close"), None);
    }
    let store = rig.core.store(0).unwrap();
    assert!(store.record(SubjectId(1)).unwrap().answers(&guitarist()));
    assert_eq!(store.len(), 1);
}

/// A pin keeps a subject, not the shots of a prompt that has stopped
/// finding it.
#[test]
fn a_pinned_subject_loses_the_shots_of_a_prompt_that_stopped_finding_it() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = quick_player(&playing);
    run_looks(&mut rig, 4);
    rig.apply(EngineCommand::Pin {
        source: cam(),
        subject: SubjectId(1),
        pinned: true,
    })
    .unwrap();
    put_the_guitar_down(&mut rig, &playing);
    run_looks(&mut rig, STALE_LOOKS - 1);
    assert_eq!(
        names(&rig),
        ["Wide", "Speaker 1 Medium", "Guitarist 1 Close"]
    );
    run_looks(&mut rig, 1);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
    assert!(rig.snapshot().subjects[0].pinned);
}

/// What was counted on a recorded stage clip (`ac_subjects::shot_queries`,
/// "What was measured"): the guitarist prompt boxed the drummer on 89 of
/// 276 looks, with these pauses between the hits, in looks that found the
/// drummer without. Their order is made up, as in that crate's test of
/// the sequence.
const DRUMMERS_PAUSES: [usize; 88] = [
    0, 1, 2, 3, 4, 5, 6, 0, 1, 2, 3, 4, 10, 5, 6, 0, 1, 2, 4, 0, 1, 2, 4, 0, 1, 19, 2, 4, 0, 1, 2,
    4, 0, 1, 2, 4, 0, 1, 8, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 15, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2,
    0, 1, 14, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// The drummer of that clip gets the guitarist's close-up with the second
/// look that finds them under "guitarist" and keeps it to the end: the
/// shot list changes twice in the 276 looks, when the drummer is found
/// and when the close-up comes. Six of the pauses are eight looks or
/// longer; while eight looks without also ended a prompt's shots, the
/// close-up went and came back six times.
#[test]
fn a_prompt_that_finds_a_subject_on_a_third_of_the_looks_makes_its_shots_once() {
    // One look that finds the drummer alone, the hits with their pauses,
    // and two looks more.
    let mut hits = vec![false, true];
    for pause in DRUMMERS_PAUSES {
        hits.extend(vec![false; pause]);
        hits.push(true);
    }
    hits.extend([false; 2]);
    let found = hits.iter().filter(|&&hit| hit).count();
    assert_eq!((hits.len(), found), (276, 89));
    let long = DRUMMERS_PAUSES.iter().filter(|&&pause| pause >= 8);
    assert_eq!(long.count(), 6);

    let mut c = studio(
        1,
        &[
            ("Drummer", &[ShotSize::Medium]),
            ("Guitarist", &[ShotSize::Close]),
        ],
    );
    c.discovery.rate_hz = QUICK_HZ;
    let script = hits.clone();
    let mut rig = stage(c, move |look| {
        let mut found = vec![("drummer", 0)];
        if script.get(look - 1).is_some_and(|&hit| hit) {
            found.push(("guitarist", 0));
        }
        found
    });
    // Every shot list there was, in order.
    let mut lists = vec![names(&rig)];
    while looks(&rig) < hits.len() as u64 {
        rig.step();
        if lists.last() != Some(&names(&rig)) {
            lists.push(names(&rig));
        }
    }
    assert_eq!(
        lists,
        [
            vec!["Wide"],
            vec!["Wide", "Drummer 1 Medium"],
            vec!["Wide", "Drummer 1 Medium", "Guitarist 1 Close"],
        ]
    );
    assert_eq!(rig.core.store(0).unwrap().len(), 1);
}

/// The ids of all shots as the window gets them: its tiles in order,
/// which the keys `1` to `9` stage.
fn tiles(rig: &Rig) -> Vec<String> {
    let snap = rig.snapshot();
    snap.shots.iter().map(|s| s.id.0.clone()).collect()
}

/// Two speakers, of whom the first plays the guitar for a while. The
/// guitarist's close-up is listed after that speaker's own shot and
/// before the other speaker's, whose tile moves one place on when the
/// close-up comes and back when it goes: a shot that comes and goes
/// changes the number keys of every tile after it.
#[test]
fn an_alias_s_shots_come_and_go_in_the_middle_of_the_shot_list() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut c = studio(2, &BAND);
    c.discovery.rate_hz = QUICK_HZ;
    let script = playing.clone();
    let mut rig = stage(c, move |look| {
        let mut found = vec![("speaker", 0), ("speaker", 1)];
        if look > 1 && script.load(Ordering::SeqCst) {
            found.push(("guitarist", 0));
        }
        found
    });
    run_looks(&mut rig, 2);
    let apart = ["cam/wide", "cam/1/medium", "cam/2/medium"];
    assert_eq!(tiles(&rig), apart);
    run_looks(&mut rig, 1);
    assert_eq!(
        tiles(&rig),
        ["cam/wide", "cam/1/medium", "cam/1/close", "cam/2/medium"]
    );
    assert_eq!(
        names(&rig),
        [
            "Wide",
            "Speaker 1 Medium",
            "Guitarist 1 Close",
            "Speaker 2 Medium"
        ]
    );
    put_the_guitar_down(&mut rig, &playing);
    run_looks(&mut rig, STALE_LOOKS - 1);
    assert_eq!(tiles(&rig).len(), 4);
    run_looks(&mut rig, 1);
    assert_eq!(tiles(&rig), apart);
}

/// The guitarist's close-up is on program when the guitar is put down. On
/// air the shot keeps its id and its name, also after the 120th look
/// without the guitar; off program and preview it goes.
#[test]
fn an_alias_s_shot_on_air_stays_as_it_is_until_it_leaves_the_air() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = quick_player(&playing);
    run_looks(&mut rig, 4);
    preview_and_cut(&mut rig, "cam/1/close");
    rig.run(2);
    put_the_guitar_down(&mut rig, &playing);
    let until = looks(&rig) + STALE_LOOKS + 4;
    while looks(&rig) < until {
        rig.step();
        let close = name(&rig, "cam/1/close");
        assert_eq!(close.as_deref(), Some("Guitarist 1 Close"));
    }
    // The store has stopped counting them a guitarist; the air has not.
    let store = rig.core.store(0).unwrap();
    let rec = store.record(SubjectId(1)).unwrap();
    assert!(rec.answers(&guitarist()) && rec.shot_queries().all(|q| *q != guitarist()));
    let snap = rig.snapshot();
    assert_eq!(snap.switcher.program, Some(shot("cam/1/close")));
    assert!(snap.shot(&shot("cam/1/close")).unwrap().tally.program);
    assert!(snap.render_issues.is_empty(), "{:?}", snap.render_issues);
    leave_the_air(&mut rig);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
}

/// One person whom "speaker" finds from the first look (medium shots),
/// "beta" from the second (close-ups) and "alpha" once `alpha_on` is set
/// (full shots, and close-ups of its own under the same preset id, with
/// more headroom and a higher zoom ceiling).
fn trio(alpha_on: &Arc<AtomicBool>) -> Rig {
    let mut c = studio(
        1,
        &[
            ("Speaker", &[ShotSize::Medium]),
            ("Alpha", &[]),
            ("Beta", &[ShotSize::Close]),
        ],
    );
    c.queries[1].presets = Some(vec![
        PresetSpec::Full(alphas_close()),
        PresetSpec::Size(ShotSize::Full),
    ]);
    let alpha_on = alpha_on.clone();
    stage(c, move |look| {
        let mut found = vec![("speaker", 0)];
        if look > 1 {
            found.push(("beta", 0));
        }
        if alpha_on.load(Ordering::SeqCst) {
            found.push(("alpha", 0));
        }
        found
    })
}

/// The close-up preset of [`trio`]'s "alpha" query.
fn alphas_close() -> Preset {
    Preset {
        headroom: 0.1,
        max_zoom: 6.0,
        ..preset_for(ShotSize::Close)
    }
}

/// The preset of the shot `id`.
fn preset(rig: &Rig, id: &str) -> Preset {
    let entry = rig.core.catalog().get(&shot(id)).expect("the shot exists");
    entry.preset.clone().expect("a subject shot")
}

/// The close-up, made by "beta", is on program when "alpha" starts to
/// find the person. "alpha" sorts first and asks for a close-up under the
/// same preset id, so off air the close-up would be its own. On air the
/// shot keeps its name, its framing and its place in the list, while
/// alpha's other shot appears after it; off program and preview it
/// becomes alpha's, and alpha's it stays when it is cut to program again.
#[test]
fn a_shot_on_air_is_not_renamed_by_an_alias_that_starts_to_make_shots() {
    let alpha_on = Arc::new(AtomicBool::new(false));
    let mut rig = trio(&alpha_on);
    run_looks(&mut rig, 4);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium", "Beta 1 Close"]);
    let betas = preset(&rig, "cam/1/close");
    assert_eq!(betas, preset_for(ShotSize::Close));
    preview_and_cut(&mut rig, "cam/1/close");
    rig.run(2);
    alpha_on.store(true, Ordering::SeqCst);
    let until = looks(&rig) + SHOT_LOOKS + 2;
    while looks(&rig) < until {
        rig.step();
        let close = name(&rig, "cam/1/close");
        assert_eq!(close.as_deref(), Some("Beta 1 Close"));
        assert_eq!(preset(&rig, "cam/1/close"), betas);
    }
    // Alpha makes shots by now: its full shot is there.
    assert_eq!(
        names(&rig),
        ["Wide", "Speaker 1 Medium", "Beta 1 Close", "Alpha 1 Full"]
    );
    let close = rig.core.catalog().get(&shot("cam/1/close")).unwrap();
    assert_eq!(close.query, Some(QueryId("beta".into())));
    assert_eq!(rig.snapshot().switcher.program, Some(shot("cam/1/close")));
    leave_the_air(&mut rig);
    let alphas = ["Wide", "Speaker 1 Medium", "Alpha 1 Close", "Alpha 1 Full"];
    assert_eq!(names(&rig), alphas);
    assert_eq!(preset(&rig, "cam/1/close"), alphas_close());
    // Back on program it is alpha's shot that is kept as it is: the entry
    // went over to alpha with the name.
    preview_and_cut(&mut rig, "cam/1/close");
    run_looks(&mut rig, 2);
    assert_eq!(names(&rig), alphas);
    assert_eq!(preset(&rig, "cam/1/close"), alphas_close());
}

/// The guitarist's close-up is on program when the operator removes the
/// guitarist prompt. The shot stays, as every shot on air does, and is the
/// primary query's from then on, framed as it was; off the air it goes.
#[test]
fn an_alias_s_shot_on_air_outlives_its_query_under_the_primary_s_name() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = player(&playing);
    run_looks(&mut rig, 4);
    preview_and_cut(&mut rig, "cam/1/close");
    rig.run(2);
    let before = preset(&rig, "cam/1/close");
    rig.apply(EngineCommand::RemoveQuery { query: guitarist() })
        .unwrap();
    run_looks(&mut rig, 3);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium", "Speaker 1 Close"]);
    assert_eq!(preset(&rig, "cam/1/close"), before);
    let snap = rig.snapshot();
    assert_eq!(snap.switcher.program, Some(shot("cam/1/close")));
    assert!(snap.render_issues.is_empty(), "{:?}", snap.render_issues);
    leave_the_air(&mut rig);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
}

/// The guitarist's close-up is on program when the guitarist prompt is
/// removed and added again with no tick in between. The prompt that is
/// there now has not found anybody, so the shot is not its shot: it is the
/// primary query's, as it is when a tick lies between the two commands,
/// and stays that while on air, also once the new prompt makes shots.
#[test]
fn a_shot_on_air_is_not_kept_for_a_query_added_again_at_once() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = player(&playing);
    run_looks(&mut rig, 4);
    preview_and_cut(&mut rig, "cam/1/close");
    rig.run(2);
    let close = |rig: &Rig| name(rig, "cam/1/close");
    assert_eq!(close(&rig).as_deref(), Some("Guitarist 1 Close"));
    rig.apply(EngineCommand::RemoveQuery { query: guitarist() })
        .unwrap();
    rig.apply(EngineCommand::AddQuery {
        name: "Guitarist".into(),
        prompt: "guitarist".into(),
        presets: Some(vec![preset_for(ShotSize::Close)]),
        literal: false,
    })
    .unwrap();
    rig.run(1);
    assert_eq!(close(&rig).as_deref(), Some("Speaker 1 Close"));
    run_looks(&mut rig, SHOT_LOOKS + 1);
    let store = rig.core.store(0).unwrap();
    let rec = store.record(SubjectId(1)).unwrap();
    assert!(rec.shot_queries().any(|q| *q == guitarist()));
    assert_eq!(close(&rig).as_deref(), Some("Speaker 1 Close"));
    assert_eq!(rig.snapshot().switcher.program, Some(shot("cam/1/close")));
    leave_the_air(&mut rig);
    assert_eq!(
        names(&rig),
        ["Wide", "Speaker 1 Medium", "Guitarist 1 Close"]
    );
}

/// The speaker's medium shot is on program when the operator removes the
/// speaker prompt and adds it again under the same name, with a medium
/// preset of its own. The subject on air is an orphan of the first prompt,
/// and its shot is that prompt's by its id: it takes the prompt's name and
/// the prompt's preset as they are now, as it did before aliases were
/// counted. Keeping a shot on air its query's does not freeze its preset.
#[test]
fn the_shot_of_an_orphan_on_air_follows_its_query_added_again() {
    let playing = Arc::new(AtomicBool::new(false));
    let mut rig = player(&playing);
    run_looks(&mut rig, 2);
    preview_and_cut(&mut rig, "cam/1/medium");
    rig.run(2);
    rig.apply(EngineCommand::RemoveQuery {
        query: QueryId("speaker".into()),
    })
    .unwrap();
    rig.run(2);
    assert_eq!(names(&rig), ["Wide", "speaker 1 Medium"]);
    let roomy = Preset {
        headroom: 0.2,
        max_zoom: 3.0,
        ..preset_for(ShotSize::Medium)
    };
    assert_ne!(preset(&rig, "cam/1/medium"), roomy);
    rig.apply(EngineCommand::AddQuery {
        name: "Speaker".into(),
        prompt: "speaker".into(),
        presets: Some(vec![roomy.clone()]),
        literal: false,
    })
    .unwrap();
    rig.run(2);
    let medium = name(&rig, "cam/1/medium");
    assert_eq!(medium.as_deref(), Some("Speaker 1 Medium"));
    assert_eq!(preset(&rig, "cam/1/medium"), roomy);
    let snap = rig.snapshot();
    assert_eq!(snap.switcher.program, Some(shot("cam/1/medium")));
    assert!(snap.render_issues.is_empty(), "{:?}", snap.render_issues);
}

/// A speaker on program who put the guitar down long ago, when the
/// operator removes the speaker prompt. The guitarist prompt has stopped
/// finding them, so it does not take the subject over: on air the subject
/// stays as an orphan with the shots it has, and off the air it goes with
/// the query that was its own.
#[test]
fn a_prompt_that_stopped_finding_the_subject_does_not_take_it_over() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = quick_player(&playing);
    run_looks(&mut rig, 4);
    preview_and_cut(&mut rig, "cam/1/medium");
    rig.run(2);
    put_the_guitar_down(&mut rig, &playing);
    run_looks(&mut rig, STALE_LOOKS);
    rig.apply(EngineCommand::RemoveQuery {
        query: QueryId("speaker".into()),
    })
    .unwrap();
    rig.run(2);
    let snap = rig.snapshot();
    assert_eq!(snap.subjects.len(), 1);
    assert_eq!(snap.subjects[0].query, QueryId("speaker".into()));
    assert_eq!(snap.switcher.program, Some(shot("cam/1/medium")));
    // The shots it had stay while it is on air; the guitarist's is still
    // the guitarist's, whose query is there.
    assert_eq!(
        names(&rig),
        ["Wide", "speaker 1 Medium", "Guitarist 1 Close"]
    );
    leave_the_air(&mut rig);
    assert_eq!(names(&rig), ["Wide"]);
    assert!(rig.snapshot().subjects.is_empty());
    // Nobody plays: the guitarist prompt finds no one to make a subject of.
    run_looks(&mut rig, 3);
    assert_eq!(names(&rig), ["Wide"]);
}

/// Removing a prompt takes its shots at once, and a prompt added again
/// under the same name starts over: its shots come with the second look
/// that finds the subject under it, not the first.
#[test]
fn a_query_removed_and_added_again_starts_over() {
    let playing = Arc::new(AtomicBool::new(true));
    let mut rig = player(&playing);
    run_looks(&mut rig, 4);
    let both = ["Wide", "Speaker 1 Medium", "Guitarist 1 Close"];
    assert_eq!(names(&rig), both);
    rig.apply(EngineCommand::RemoveQuery { query: guitarist() })
        .unwrap();
    rig.run(1);
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
    let answers = |rig: &Rig| {
        let store = rig.core.store(0).unwrap();
        store.record(SubjectId(1)).unwrap().answers(&guitarist())
    };
    assert!(!answers(&rig));
    rig.apply(EngineCommand::AddQuery {
        name: "Guitarist".into(),
        prompt: "guitarist".into(),
        presets: Some(vec![preset_for(ShotSize::Close)]),
        literal: false,
    })
    .unwrap();
    run_looks(&mut rig, 1);
    assert!(answers(&rig), "the look found them under the new prompt");
    assert_eq!(names(&rig), ["Wide", "Speaker 1 Medium"]);
    run_looks(&mut rig, 1);
    assert_eq!(names(&rig), both);
}

/// Hiding takes a subject's shots away, not what the looks say of its
/// prompts: a prompt that found the subject while it was hidden makes its
/// shots as soon as the subject is shown again.
#[test]
fn looks_count_while_a_subject_is_hidden() {
    let mut rig = stage(studio(1, &BAND), |look| {
        if look > 2 {
            vec![("speaker", 0), ("guitarist", 0)]
        } else {
            vec![("speaker", 0)]
        }
    });
    run_looks(&mut rig, 2);
    let hide = |hidden| EngineCommand::Hide {
        source: cam(),
        subject: SubjectId(1),
        hidden,
    };
    rig.apply(hide(true)).unwrap();
    run_looks(&mut rig, SHOT_LOOKS);
    assert_eq!(names(&rig), ["Wide"]);
    rig.apply(hide(false)).unwrap();
    rig.run(1);
    assert_eq!(
        names(&rig),
        ["Wide", "Speaker 1 Medium", "Guitarist 1 Close"]
    );
}
