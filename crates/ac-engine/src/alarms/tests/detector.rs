//! The detector's alarms on the fixture studio of the parent module, here
//! with a prompt and a ready detector on both sources: no results for the
//! source's wait limit raise "detector not delivering" with the reason in
//! the sentence (too slow, failing, not answering, restarting, still
//! preparing), results applied again clear it, and a detector that still
//! delivers but is close to its limit raises the "detector slow" warning.
//! Sources without a prompt or a detector, and a detector within its
//! preparation time, raise nothing. A detector that is too slow is told
//! what makes it faster: the Settings switch first when its passes also
//! look at tiles, the prompts alone when they do not.

use ac_sidecar::{HostState, HostStats, HostStatus};
use ac_vision::owl::tiles::Tiling;

use super::*;
use crate::alarms::detector::{brief, short_path};
use crate::config::{DetectorSettings, QuerySettings, SidecarSettings};
use crate::snapshot::{DiscoveryStats, PassOutcome, QueryView};

/// The not-delivering cause of the source `id`.
fn dead(id: &str) -> AlarmCause {
    AlarmCause::DetectorNotDelivering(SourceId(id.into()))
}

/// The slow cause of the source `id`.
fn slow(id: &str) -> AlarmCause {
    AlarmCause::DetectorSlow(SourceId(id.into()))
}

/// The view of one prompt, as a real core reads it.
fn prompt() -> QueryView {
    let mut config = StudioConfig::with_source("stage", synthetic());
    config.detector = DetectorSettings::Synthetic { score: 0.9 };
    config.queries.push(QuerySettings {
        id: None,
        name: "Speaker".into(),
        prompt: "person".into(),
        presets: None,
        literal: false,
        priority: None,
    });
    let info = SourceInfo {
        id: SourceId("stage".into()),
        width: 320,
        height: 180,
        fps: 30.0,
        audio: None,
    };
    let core = EngineCore::new(&config, vec![info], &[true]).unwrap();
    let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
    snap.queries.into_iter().next().expect("the prompt")
}

/// The statistics of a detector that is ready, looks once a second, may
/// answer up to 2 s late and had its newest result applied at media time
/// zero after a 0.4 s pass.
fn delivering() -> DiscoveryStats {
    DiscoveryStats {
        preparing: false,
        ready_after: Some(Duration::ZERO),
        requests: 1,
        applied: 1,
        last_latency: Some(s(0.4)),
        last_outcome: Some(PassOutcome::Applied),
        waiting_since: Some(Duration::ZERO),
        interval: s(1.0),
        max_result_age: s(2.0),
        ..DiscoveryStats::default()
    }
}

/// The fixture show with one prompt and a delivering detector on both
/// sources, each with its own detector.
fn looking() -> Show {
    let mut show = Show::new();
    show.snap.queries = vec![prompt()];
    for source in &mut show.snap.sources {
        source.discovery_enabled = true;
        source.discovery = delivering();
    }
    show
}

/// Source `i`'s discovery statistics, to edit.
fn d(show: &mut Show, i: usize) -> &mut DiscoveryStats {
    &mut show.snap.sources[i].discovery
}

/// The show with only "stage" looking for the prompt: "side" has no
/// detector.
fn only_stage(mut show: Show) -> Show {
    show.snap.sources[1].discovery_enabled = false;
    show
}

/// Observes every tenth of a second from `from` to `to` (both included,
/// each a whole number of tenths, so every time is exact), with a result
/// applied on every source just before each observation when `applied`,
/// as a detector that keeps up has.
fn run(show: &mut Show, from: f64, to: f64, applied: bool) -> Vec<AlarmChange> {
    let mut changes = Vec::new();
    let tenths = |secs: f64| (secs * 10.0).round() as u32;
    for k in tenths(from)..=tenths(to) {
        let t = f64::from(k) / 10.0;
        if applied {
            for source in &mut show.snap.sources {
                source.discovery.waiting_since = Some(s(t));
                source.discovery.last_outcome = Some(PassOutcome::Applied);
            }
        }
        changes.extend(show.at(t));
    }
    changes
}

/// A sidecar host's status in `state`, its newest pass taking `latency`
/// by the sidecar's own count and `round_trip` as the host waited.
fn sidecar(state: HostState, latency: f64, round_trip: f64) -> HostStatus {
    HostStatus {
        state,
        pid: Some(4242),
        hello: None,
        stats: HostStats::default(),
        consecutive_failures: 0,
        last_latency: Some(s(latency)),
        last_round_trip: Some(s(round_trip)),
    }
}

/// The sentence of the alarm raised for "stage" when its detector has
/// applied nothing for 5 s, in the state `edit` leaves the snapshot in.
fn sentence_after(edit: impl FnOnce(&mut EngineSnapshot)) -> String {
    let mut show = looking();
    run(&mut show, 0.0, 1.0, true);
    edit(&mut show.snap);
    run(&mut show, 1.1, 6.0, false);
    assert!(show.causes().contains(&dead("side")), "both sources wait");
    show.alarms
        .get(&dead("stage"))
        .unwrap_or_else(|| panic!("no alarm; active: {:?}", show.causes()))
        .message
        .clone()
}

#[test]
fn a_detector_that_keeps_delivering_raises_nothing() {
    let mut show = looking();
    assert_eq!(run(&mut show, 0.0, 60.0, true), []);
    // Nor does one that delivers a result every 4.9 s.
    let mut sparse = looking();
    for i in 0..10 {
        let t = f64::from(i) * 4.9;
        for source in &mut sparse.snap.sources {
            source.discovery.waiting_since = Some(s(t));
        }
        assert_eq!(sparse.over(t, t + 4.85, 0.05), [], "from {t}");
    }
}

#[test]
fn sources_without_prompts_or_detectors_are_not_watched() {
    // No prompts: nothing is looked for, however long nothing is applied.
    let mut idle = looking();
    idle.snap.queries.clear();
    assert_eq!(run(&mut idle, 0.0, 60.0, false), []);
    // Detection off: the source has no detector, whatever its counters say.
    let mut off = looking();
    for source in &mut off.snap.sources {
        source.discovery_enabled = false;
        source.discovery.last_outcome = Some(PassOutcome::Failed);
        source.discovery.last_latency = Some(s(9.0));
    }
    assert_eq!(run(&mut off, 0.0, 60.0, false), []);
    // Passes not wanted (the engine says so: no wait is under way).
    let mut unwanted = looking();
    for source in &mut unwanted.snap.sources {
        source.discovery.waiting_since = None;
    }
    assert_eq!(run(&mut unwanted, 0.0, 60.0, false), []);
    // The fixture studio of the other tests has neither.
    assert_eq!(Show::new().over(0.0, 60.0, 0.5), []);
}

#[test]
fn no_result_for_five_seconds_raises_and_five_seconds_of_results_clear() {
    let mut show = looking();
    run(&mut show, 0.0, 10.0, true);
    // Every pass now takes 2.4 s: its result is dropped as stale, and the
    // result applied at 10 s stays the last.
    for i in 0..2 {
        let d = d(&mut show, i);
        d.last_outcome = Some(PassOutcome::Stale);
        d.last_latency = Some(s(2.4));
        assert_eq!(d.waiting_since, Some(s(10.0)));
    }
    assert_eq!(
        run(&mut show, 10.1, 14.9, false),
        [],
        "not yet five seconds"
    );
    let raised = show.at(15.0);
    let [AlarmChange::Raised(stage), AlarmChange::Raised(side)] = &raised[..] else {
        panic!("{raised:?}");
    };
    assert_eq!((&stage.cause, stage.raised_at), (&dead("stage"), s(15.0)));
    assert_eq!(
        stage.message,
        "stage: the detector takes 2.4 s per look, too slow to use its results, so new \
         people and objects are not found (those already framed are still followed). \
         Remove prompts you do not need to make it faster."
    );
    assert_eq!(side.cause, dead("side"));
    assert!(side.message.starts_with("Side: the detector takes 2.4 s"));
    // The sentence follows the newest pass.
    d(&mut show, 0).last_latency = Some(s(3.1));
    assert_eq!(run(&mut show, 15.1, 20.0, false), []);
    let message = &show.alarms.get(&dead("stage")).unwrap().message;
    assert!(message.contains("takes 3.1 s per look"), "{message}");
    // Fast again, so results are applied: cleared after five unbroken
    // seconds of them.
    for i in 0..2 {
        d(&mut show, i).last_latency = Some(s(0.5));
    }
    assert_eq!(run(&mut show, 20.1, 25.0, true), []);
    let cleared = show.at(25.1);
    assert_eq!(cleared.len(), 2, "{cleared:?}");
    assert!(matches!(&cleared[0], AlarmChange::Cleared { alarm, at }
        if alarm.cause == dead("stage") && *at == s(25.1)));
    assert!(show.alarms.active().is_empty());
}

#[test]
fn results_now_and_then_do_not_make_the_alarm_flap() {
    let mut show = only_stage(looking());
    run(&mut show, 0.0, 1.0, true);
    d(&mut show, 0).last_outcome = Some(PassOutcome::Stale);
    d(&mut show, 0).last_latency = Some(s(2.2));
    let raised = run(&mut show, 1.1, 6.0, false);
    assert!(matches!(&raised[..], [AlarmChange::Raised(a)] if a.cause == dead("stage")));
    // One result in every six seconds is applied; the others are stale.
    for round in 0..5 {
        let t = 6.1 + f64::from(round) * 6.0;
        d(&mut show, 0).waiting_since = Some(s(t));
        d(&mut show, 0).last_outcome = Some(PassOutcome::Applied);
        assert_eq!(show.over(t, t + 0.9, 0.1), [], "round {round}");
        d(&mut show, 0).last_outcome = Some(PassOutcome::Stale);
        assert_eq!(show.over(t + 1.0, t + 5.9, 0.1), [], "round {round}");
    }
    assert_eq!(show.causes(), [dead("stage")]);
}

#[test]
fn each_reason_has_its_sentence() {
    /// A way to leave the detector of "stage" delivering nothing.
    type Edit = fn(&mut EngineSnapshot);
    /// The effect every sentence names.
    const EFFECT: &str =
        "so new people and objects are not found (those already framed are still followed).";
    let cases: [(&str, Edit, &str); 11] = [
        (
            "stale, the pass timed",
            |snap| {
                snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale);
                snap.sources[0].discovery.last_latency = Some(s(1.9));
            },
            "stage: the detector takes 1.9 s per look, too slow to use its results, so",
        ),
        (
            "stale, though the pass was fast",
            |snap| snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale),
            "stage: the detector's results come too late to use, so",
        ),
        (
            "failing",
            |snap| {
                let d = &mut snap.sources[0].discovery;
                d.last_outcome = Some(PassOutcome::Failed);
                d.last_error = Some(
                    "model runtime: cannot open \"/Users/noah/models/owlv2/model.onnx\".\n".into(),
                );
            },
            "If it began with a new prompt, remove that prompt. If this alarm stays, restart \
             the studio with the Sources button (stop the output first). Reason: model \
             runtime: cannot open \"…/model.onnx\".",
        ),
        (
            "failing without a reason",
            |snap| snap.sources[0].discovery.last_outcome = Some(PassOutcome::Failed),
            "stage: the detector is failing, so",
        ),
        (
            "no answer",
            |snap| snap.sources[0].discovery.last_outcome = Some(PassOutcome::TimedOut),
            "stage: the detector is not answering, so",
        ),
        (
            "no answer after a pass that was already too slow",
            |snap| {
                snap.sources[0].discovery.last_outcome = Some(PassOutcome::TimedOut);
                snap.sources[0].discovery.last_latency = Some(s(12.04));
            },
            "stage: the detector takes 12.0 s per look, too slow to use its results, so",
        ),
        (
            "nothing has ended since the last result",
            |_| {},
            "stage: the detector has given no result for over 5 s, so",
        ),
        (
            "the sidecar is down",
            |snap| {
                snap.sources[0].discovery.last_outcome = Some(PassOutcome::Failed);
                snap.sidecar = Some(sidecar(
                    HostState::Unavailable {
                        reason: "the sidecar exited during a request (pid 7 exit status: 1)".into(),
                        retry_at: None,
                    },
                    0.5,
                    0.6,
                ));
            },
            "stage: the detector stopped and is starting again, so new people and objects \
             are not found (those already framed are still followed). It should be back \
             within a minute. If this alarm stays, restart the studio with the Sources \
             button (stop the output first). Reason: the sidecar exited during a request \
             (pid 7 exit status: 1).",
        ),
        (
            "the sidecar is starting",
            |snap| snap.sidecar = Some(sidecar(HostState::Starting, 0.5, 0.6)),
            "stage: the detector stopped and is starting again, so",
        ),
        (
            "the sidecar missed its deadline and still works on the pass",
            |snap| {
                snap.sources[0].discovery.last_outcome = Some(PassOutcome::Failed);
                snap.sidecar = Some(sidecar(HostState::Ready, 0.5, 5.0));
            },
            "stage: the detector takes more than 5.0 s per look, too slow to use its results",
        ),
        (
            "the sidecar answered late",
            |snap| {
                snap.sources[0].discovery.last_outcome = Some(PassOutcome::Failed);
                snap.sidecar = Some(sidecar(HostState::Ready, 7.04, 5.0));
            },
            "stage: the detector takes 7.0 s per look, too slow to use its results",
        ),
    ];
    for (case, edit, expected) in cases {
        let message = sentence_after(edit);
        assert!(message.contains(expected), "{case}: {message}");
        assert!(message.starts_with("stage: the detector"), "{case}");
        assert!(message.contains(EFFECT), "{case}: {message}");
        // Plain words: what to do is in the window, never in a file.
        for word in [
            "config",
            "toml",
            "discovery.",
            "max_result_age",
            "sidecar's",
        ] {
            assert!(!message.contains(word), "{case}: {word} in {message}");
        }
        assert!(
            message.contains("Remove prompts") || message.contains("Sources button"),
            "{case}: nothing to do in {message}"
        );
    }
}

#[test]
fn a_sidecar_that_answers_in_time_again_is_not_called_slow() {
    // The host's newest request was answered at once (with an error): the
    // late answer before it says nothing about now.
    let message = sentence_after(|snap| {
        let d = &mut snap.sources[0].discovery;
        d.last_outcome = Some(PassOutcome::Failed);
        d.last_error = Some("the sidecar rejected the request: phrase too long".into());
        snap.sidecar = Some(sidecar(HostState::Ready, 7.0, 0.05));
    });
    assert!(
        message.contains("the detector is failing") && message.contains("phrase too long"),
        "{message}"
    );
}

#[test]
fn a_preparing_detector_is_left_alone_for_ten_minutes() {
    let mut show = looking();
    for i in 0..2 {
        *d(&mut show, i) = DiscoveryStats {
            preparing: true,
            ..DiscoveryStats::default()
        };
    }
    assert_eq!(
        show.over(0.0, 599.0, 1.0),
        [],
        "a first run compiles the model"
    );
    let raised = show.at(600.0);
    let [AlarmChange::Raised(alarm), AlarmChange::Raised(_)] = &raised[..] else {
        panic!("{raised:?}");
    };
    assert_eq!(alarm.cause, dead("stage"));
    assert_eq!(
        alarm.message,
        "stage: the detector is still getting ready after 10 minutes, so nobody is found \
         yet. The first start can take a few minutes. If this alarm stays, restart the \
         studio with the Sources button (stop the output first)."
    );
    // Ready at last: the first results clear it.
    for i in 0..2 {
        *d(&mut show, i) = delivering();
    }
    assert_eq!(run(&mut show, 600.1, 605.0, true), []);
    assert_eq!(show.at(605.1).len(), 2);
    assert!(show.alarms.active().is_empty());
}

#[test]
fn the_wait_is_longer_when_results_are_spaced_further_apart() {
    // A look every 6 s, each result usable for 2 s: 8 s without one.
    let mut sparse = only_stage(looking());
    d(&mut sparse, 0).interval = s(6.0);
    assert_eq!(run(&mut sparse, 0.0, 7.9, false), []);
    assert_eq!(sparse.at(8.0).len(), 1);
    let message = &sparse.alarms.get(&dead("stage")).unwrap().message;
    assert!(message.contains("no result for over 8 s"), "{message}");
    // Two sources taking turns on one detector, results usable for 3 s:
    // a turn each, 1 + 2 x 3 s.
    let mut shared = looking();
    shared.snap.shared_detector = true;
    for i in 0..2 {
        d(&mut shared, i).max_result_age = s(3.0);
    }
    assert_eq!(run(&mut shared, 0.0, 6.9, false), []);
    assert_eq!(shared.at(7.0).len(), 2);
    // A source that is off the air takes no turns: the other waits for
    // its own passes only, and the five seconds are the floor.
    let mut alone = looking();
    alone.snap.shared_detector = true;
    alone.snap.sources[1].available = false;
    d(&mut alone, 1).waiting_since = None;
    d(&mut alone, 0).max_result_age = s(3.0);
    assert_eq!(run(&mut alone, 0.0, 4.9, false), []);
    assert_eq!(alone.at(5.0).len(), 1);
    assert_eq!(alone.causes(), [dead("stage")]);
}

#[test]
fn a_cause_that_is_gone_clears_at_once() {
    /// A way for the detector of "stage" to stop being watched.
    type Edit = fn(&mut EngineSnapshot);
    let cases: [(&str, Edit); 3] = [
        ("the source stopped delivering", |snap| {
            snap.sources[0].discovery.waiting_since = None;
        }),
        ("the last prompt was removed", |snap| snap.queries.clear()),
        ("the engine stopped", |snap| snap.running = false),
    ];
    for (case, edit) in cases {
        let mut show = only_stage(looking());
        let raised = run(&mut show, 0.0, 5.0, false);
        assert!(matches!(&raised[..], [AlarmChange::Raised(_)]), "{case}");
        edit(&mut show.snap);
        let cleared = show.at(5.1);
        assert!(
            matches!(&cleared[..], [AlarmChange::Cleared { alarm, at }]
                if alarm.cause == dead("stage") && *at == s(5.1)),
            "{case}: {cleared:?}"
        );
        assert_eq!(run(&mut show, 5.2, 8.0, false), [], "{case}");
    }
}

#[test]
fn causes_are_per_source() {
    let mut show = looking();
    run(&mut show, 0.0, 1.0, true);
    // Stage keeps delivering; Side's detector fails every pass.
    d(&mut show, 1).last_outcome = Some(PassOutcome::Failed);
    d(&mut show, 1).last_error = Some("model runtime: out of memory".into());
    let mut raised = Vec::new();
    for k in 11..=70 {
        let t = f64::from(k) / 10.0;
        d(&mut show, 0).waiting_since = Some(s(t));
        raised.extend(show.at(t));
    }
    let [AlarmChange::Raised(alarm)] = &raised[..] else {
        panic!("{raised:?}");
    };
    assert_eq!(alarm.cause, dead("side"));
    assert!(
        alarm
            .message
            .starts_with("Side: the detector is failing, so new people"),
        "{}",
        alarm.message
    );
    assert!(
        alarm
            .message
            .ends_with("Reason: model runtime: out of memory."),
        "{}",
        alarm.message
    );
    // Acknowledged, it stays until Side delivers again.
    assert!(show.alarms.acknowledge(&dead("side")));
    assert_eq!(run(&mut show, 7.1, 12.0, true), []);
    assert_eq!(show.at(12.1).len(), 1);
    assert_eq!(show.alarms.unacknowledged(), 0);
}

#[test]
fn a_slow_detector_warns_after_five_seconds_and_clears_when_fast_again() {
    let mut show = only_stage(looking());
    run(&mut show, 0.0, 10.0, true);
    // One slow look in a busy moment is not news.
    d(&mut show, 0).last_latency = Some(s(1.8));
    assert_eq!(run(&mut show, 10.1, 13.0, true), []);
    d(&mut show, 0).last_latency = Some(s(0.5));
    assert_eq!(run(&mut show, 13.1, 20.0, true), []);
    // 1.5 s of the 2 s a result may be old, look after look.
    d(&mut show, 0).last_latency = Some(s(1.5));
    assert_eq!(run(&mut show, 20.1, 25.0, true), []);
    let raised = show_applied(&mut show, 25.1);
    let [AlarmChange::Raised(alarm)] = &raised[..] else {
        panic!("{raised:?}");
    };
    assert_eq!(alarm.cause, slow("stage"));
    assert_eq!(alarm.cause.severity(), AlarmSeverity::Warning);
    assert_eq!(
        alarm.message,
        "stage: the detector is slow: 1.5 s per look. New people and objects will be found \
         late. Remove prompts you do not need to make it faster."
    );
    // Between the two shares it neither clears nor raises again.
    d(&mut show, 0).last_latency = Some(s(1.3));
    assert_eq!(run(&mut show, 25.2, 40.0, true), []);
    assert_eq!(show.causes(), [slow("stage")]);
    // Fast again for five seconds: cleared.
    d(&mut show, 0).last_latency = Some(s(1.0));
    assert_eq!(run(&mut show, 40.1, 45.0, true), []);
    let cleared = show_applied(&mut show, 45.1);
    assert!(matches!(&cleared[..], [AlarmChange::Cleared { alarm, .. }]
        if alarm.cause == slow("stage")));
}

/// One observation at `secs` with a result just applied on every source.
fn show_applied(show: &mut Show, secs: f64) -> Vec<AlarmChange> {
    run(show, secs, secs, true)
}

/// What a detector that is too slow is told when its passes also look at
/// tiles: the switch by its exact label, then the prompts.
const UNTICK: &str = "To make it faster, first untick \"Look closer for small or far-away \
                      subjects (slower)\" in Settings, then remove prompts you do not need.";

/// What it is told otherwise.
const PROMPTS: &str = "Remove prompts you do not need to make it faster.";

/// An OWLv2 detector's settings with its `tiles` key as given.
fn owl(tiles: Option<Tiling>) -> DetectorSettings {
    DetectorSettings::Owl {
        model: "detector.onnx".into(),
        text_encoder: None,
        tokenizer: "tokenizer.json".into(),
        input_size: None,
        score_threshold: None,
        use_coreml: None,
        people_first: None,
        person_threshold: None,
        tiles,
    }
}

/// What the snapshot of a studio with `detector` says of its tiles, as a
/// real core publishes it.
fn tiles_of(detector: DetectorSettings) -> bool {
    let mut config = StudioConfig::with_source("stage", synthetic());
    config.detector = detector;
    let info = SourceInfo {
        id: SourceId("stage".into()),
        width: 320,
        height: 180,
        fps: 30.0,
        audio: None,
    };
    let core = EngineCore::new(&config, vec![info], &[true]).unwrap();
    core.snapshot(OutputView::default(), TimingView::default(), true)
        .detector_tiles
}

#[test]
fn a_detector_that_looks_closer_is_told_to_untick_the_switch_first() {
    assert!(UNTICK.contains(LOOK_CLOSER), "the label, word for word");
    // The warning: results are still applied, but each look is slow.
    let mut show = only_stage(looking());
    show.snap.detector_tiles = true;
    d(&mut show, 0).last_latency = Some(s(1.5));
    run(&mut show, 0.0, 5.0, true);
    let warning = &show.alarms.get(&slow("stage")).expect("raised").message;
    assert_eq!(
        *warning,
        format!(
            "stage: the detector is slow: 1.5 s per look. New people and objects will be \
             found late. {UNTICK}"
        )
    );
    // The alarm: every result comes back too old to use.
    let too_slow = sentence_after(|snap| {
        snap.detector_tiles = true;
        snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale);
        snap.sources[0].discovery.last_latency = Some(s(2.4));
    });
    assert_eq!(
        too_slow,
        format!(
            "stage: the detector takes 2.4 s per look, too slow to use its results, so new \
             people and objects are not found (those already framed are still followed). \
             {UNTICK}"
        )
    );
    // Stale though a look is fast enough: faster looks help here too.
    let too_late = sentence_after(|snap| {
        snap.detector_tiles = true;
        snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale);
    });
    assert!(
        too_late.starts_with("stage: the detector's results come too late to use, so"),
        "{too_late}"
    );
    assert!(too_late.ends_with(UNTICK), "{too_late}");
    // Plain words: the operator reads of a switch, never of tiles.
    for message in [warning, &too_slow, &too_late] {
        for word in ["tiles", "config", "toml", "detector."] {
            assert!(!message.contains(word), "{word} in {message}");
        }
        assert!(!message.contains(PROMPTS), "said once: {message}");
    }
}

#[test]
fn the_switch_is_not_named_when_it_would_not_help() {
    /// A way to leave the detector of "stage" delivering nothing that no
    /// faster look mends.
    type Edit = fn(&mut EngineSnapshot);
    let cases: [(&str, Edit); 4] = [
        ("failing", |snap| {
            snap.sources[0].discovery.last_outcome = Some(PassOutcome::Failed);
        }),
        ("no answer", |snap| {
            snap.sources[0].discovery.last_outcome = Some(PassOutcome::TimedOut);
        }),
        ("nothing has ended since the last result", |_| {}),
        ("the process is starting again", |snap| {
            snap.sidecar = Some(sidecar(HostState::Starting, 0.5, 0.6));
        }),
    ];
    for (case, edit) in cases {
        let message = sentence_after(|snap| {
            snap.detector_tiles = true;
            edit(snap);
        });
        assert!(!message.contains(LOOK_CLOSER), "{case}: {message}");
        assert!(message.contains("Sources button"), "{case}: {message}");
    }
    // Nor while the detector is still getting ready.
    let mut preparing = only_stage(looking());
    preparing.snap.detector_tiles = true;
    *d(&mut preparing, 0) = DiscoveryStats {
        preparing: true,
        ..DiscoveryStats::default()
    };
    preparing.at(600.0);
    let message = &preparing
        .alarms
        .get(&dead("stage"))
        .expect("raised")
        .message;
    assert!(!message.contains(LOOK_CLOSER), "{message}");
}

#[test]
fn the_switch_is_named_only_for_a_studio_whose_detector_has_its_tiles_on() {
    let cases = [
        // A studio file without the key has the tiles on.
        (owl(None), true),
        (owl(Some(Tiling::Auto)), true),
        (owl(Some(Tiling::Off)), false),
        // The other detectors have no such switch.
        (DetectorSettings::Synthetic { score: 0.9 }, false),
        (
            DetectorSettings::Sidecar(SidecarSettings::new(["sam"])),
            false,
        ),
    ];
    for (detector, named) in cases {
        let tiles = tiles_of(detector.clone());
        assert_eq!(tiles, named, "{detector:?}");
        let message = sentence_after(|snap| {
            snap.detector_tiles = tiles;
            snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale);
            snap.sources[0].discovery.last_latency = Some(s(2.4));
        });
        let advice = if named { UNTICK } else { PROMPTS };
        assert!(message.ends_with(advice), "{detector:?}: {message}");
        assert_eq!(
            message.contains(LOOK_CLOSER),
            named,
            "{detector:?}: {message}"
        );
    }
    // A studio without a detector has nothing to make faster.
    assert!(!tiles_of(DetectorSettings::None));
}

/// What a detector that is too slow is told while the output is live:
/// Settings does not open then, so the prompts come first and the switch
/// is for later.
const LATER: &str = "To make it faster now, remove prompts you do not need. Once the output is \
                     stopped, you can also untick \"Look closer for small or far-away subjects \
                     (slower)\" in Settings.";

#[test]
fn while_the_output_is_live_the_prompts_come_first_and_the_switch_later() {
    assert!(LATER.contains(LOOK_CLOSER), "the label, word for word");
    /// An output state the detector is slow in, and the restart that is
    /// under way, if any.
    type Case = (OutputState, bool, &'static str);
    let cases: [Case; 6] = [
        // Settings opens: the switch first.
        (OutputState::Idle, false, UNTICK),
        (OutputState::Stopping, false, UNTICK),
        (OutputState::Failed("ffmpeg exited".into()), false, UNTICK),
        // Settings is off: the switch is for later.
        (OutputState::Starting, false, LATER),
        (OutputState::Running, false, LATER),
        // Down, but about to be started again: still the operator's.
        (OutputState::Failed("ffmpeg exited".into()), true, LATER),
    ];
    for (state, restart, advice) in cases {
        let case = format!("{state:?}, restart {restart}");
        let too_slow = sentence_after(|snap| {
            snap.detector_tiles = true;
            snap.output.state = state.clone();
            snap.output.restart = restart.then(|| crate::snapshot::OutputRestart {
                attempt: 1,
                error: "ffmpeg exited".into(),
                retry_in: Some(Duration::from_secs(2)),
            });
            snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale);
            snap.sources[0].discovery.last_latency = Some(s(2.4));
        });
        assert!(too_slow.ends_with(advice), "{case}: {too_slow}");
        // The warning takes the same turn.
        let mut show = only_stage(looking());
        show.snap.detector_tiles = true;
        show.snap.output.state = state.clone();
        show.snap.output.restart = restart.then(|| crate::snapshot::OutputRestart {
            attempt: 1,
            error: "ffmpeg exited".into(),
            retry_in: Some(Duration::from_secs(2)),
        });
        d(&mut show, 0).last_latency = Some(s(1.5));
        run(&mut show, 0.0, 5.0, true);
        let warning = &show.alarms.get(&slow("stage")).expect("raised").message;
        assert!(warning.ends_with(advice), "{case}: {warning}");
    }
    // Without the switch there is nothing to put off: the prompts alone,
    // live or not.
    let plain = sentence_after(|snap| {
        snap.output.state = OutputState::Running;
        snap.sources[0].discovery.last_outcome = Some(PassOutcome::Stale);
        snap.sources[0].discovery.last_latency = Some(s(2.4));
    });
    assert!(plain.ends_with(PROMPTS), "{plain}");
    assert!(!plain.contains(LOOK_CLOSER), "{plain}");
}

#[test]
fn a_pass_that_was_not_timed_says_nothing_about_speed() {
    let mut show = only_stage(looking());
    d(&mut show, 0).last_latency = Some(s(1.9));
    run(&mut show, 0.0, 6.0, true);
    assert_eq!(show.causes(), [slow("stage")]);
    // Failures now and then, each within the wait limit: the latency is
    // an older pass's, so the warning neither clears nor counts as fast.
    d(&mut show, 0).last_latency = Some(s(0.2));
    for k in 61..=160 {
        let t = f64::from(k) / 10.0;
        d(&mut show, 0).waiting_since = Some(s(t));
        d(&mut show, 0).last_outcome = Some(PassOutcome::Failed);
        assert_eq!(show.at(t), [], "at {t}");
    }
    assert_eq!(show.causes(), [slow("stage")]);
    // No limit to compare with (a snapshot from before the first tick):
    // no reading.
    let mut early = looking();
    for i in 0..2 {
        d(&mut early, i).max_result_age = Duration::ZERO;
        d(&mut early, i).last_latency = Some(s(30.0));
    }
    assert_eq!(run(&mut early, 0.0, 10.0, true), []);
}

#[test]
fn the_alarm_replaces_its_warning() {
    let mut show = only_stage(looking());
    d(&mut show, 0).last_latency = Some(s(1.8));
    run(&mut show, 0.0, 6.0, true);
    assert_eq!(show.causes(), [slow("stage")]);
    // Slower still: every result is now stale.
    d(&mut show, 0).last_outcome = Some(PassOutcome::Stale);
    d(&mut show, 0).last_latency = Some(s(2.3));
    assert_eq!(run(&mut show, 6.1, 10.9, false), []);
    let changes = show.at(11.0);
    assert!(
        matches!(&changes[..], [AlarmChange::Raised(up), AlarmChange::Cleared { alarm: down, .. }]
            if up.cause == dead("stage") && down.cause == slow("stage")),
        "{changes:?}"
    );
    assert_eq!(show.causes(), [dead("stage")]);
    // Applied again, but still slow: the alarm clears and the warning is
    // back, each after its five seconds.
    d(&mut show, 0).last_latency = Some(s(1.8));
    let changes = run(&mut show, 11.1, 17.0, true);
    assert_eq!(changes.len(), 2, "{changes:?}");
    assert_eq!(show.causes(), [slow("stage")]);
}

#[test]
fn the_detector_causes_name_their_kind_and_severity() {
    assert_eq!(dead("stage").to_string(), "detector not delivering");
    assert_eq!(slow("stage").to_string(), "detector slow");
    assert_eq!(dead("stage").severity(), AlarmSeverity::Alarm);
    assert_eq!(slow("stage").severity(), AlarmSeverity::Warning);
    assert_eq!(AlarmCause::ProgramBlack.severity(), AlarmSeverity::Alarm);
    assert_eq!(AlarmCause::OutputFailed.severity(), AlarmSeverity::Alarm);
}

#[test]
fn reasons_are_quoted_briefly() {
    // One line, no final full stop.
    assert_eq!(brief("  out of\n memory. \r\n"), "out of memory");
    assert_eq!(brief(""), "");
    // Absolute paths keep their last part only.
    assert_eq!(
        brief("cannot start \"/Users/noah/models/.venv/bin/python\": No such file (os error 2)"),
        "cannot start \"…/python\": No such file (os error 2)"
    );
    assert_eq!(short_path("(/opt/models/sam31-mlx/)"), "(…/sam31-mlx/)");
    assert_eq!(short_path("model=/a/b/c.onnx,"), "model=…/c.onnx,");
    // Relative paths, single folders, fractions and URLs are left alone.
    for word in [
        "../models/sam3/x.py",
        "models/a/b",
        "~/models/a",
        "/tmp",
        "12/05/2026",
        "and/or",
        "rtmp://example.com/app/key",
        "/",
        "plain",
    ] {
        assert_eq!(short_path(word), word);
    }
    // Long reasons are cut, on a character boundary, and marked.
    let long = "é".repeat(500);
    let cut = brief(&long);
    assert_eq!(cut.chars().count(), 120);
    assert!(cut.ends_with('…') && cut.starts_with("ééé"));
    let exact = "x".repeat(120);
    assert_eq!(brief(&exact), exact);
}
