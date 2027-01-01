//! How long a source has waited for a detection result
//! ([`DiscoveryStats::waiting_since`](crate::snapshot::DiscoveryStats::waiting_since)),
//! which the detector alarm reads: the wait starts when passes become
//! wanted (and the detector's first look has ended, however long it took),
//! starts over with every applied result, runs on through failed,
//! stale and unanswered passes, and ends while the source has no detector
//! that is ready, no prompt or no picture. The limits the alarm compares
//! with are in the statistics too.

use ac_vision::VisionError;

use super::*;
use crate::alarms::{AlarmCause, AlarmChange, Alarms};
use crate::config::{SidecarSettings, SourceEntry};
use crate::snapshot::DiscoveryStats;

/// The rig's discovery statistics.
fn stats(rig: &Rig) -> DiscoveryStats {
    rig.snapshot().sources[0].discovery.clone()
}

/// Master-clock time of the rig's newest tick.
fn now(rig: &Rig) -> Duration {
    Duration::from_secs_f64((rig.core.ticks() - 1) as f64 / FPS)
}

/// A detector whose every pass fails.
fn failing() -> ScriptedDetector {
    ScriptedDetector::from_fn("failing", |_, _| {
        Err(VisionError::Model("out of memory".into()))
    })
}

#[test]
fn the_wait_starts_when_passes_are_wanted_and_starts_over_with_each_result() {
    let c = config(1);
    let (interval, max_age) = (c.discovery.interval(), c.discovery.max_result_age());
    let mut rig = Rig::new(c);
    assert_eq!(stats(&rig).waiting_since, None, "nothing ticked yet");
    // A detector still preparing cannot be waited for; its limits are known.
    rig.loading = true;
    rig.run_secs(2.0);
    let preparing = stats(&rig);
    assert_eq!((preparing.preparing, preparing.waiting_since), (true, None));
    assert_eq!(
        (preparing.interval, preparing.max_result_age),
        (interval, max_age)
    );
    // Ready: its first look goes out, and is not waited for.
    rig.loading = false;
    rig.step();
    let first = stats(&rig);
    assert_eq!((first.requests, first.waiting_since), (1, None));
    // The wait starts on the tick that look ended.
    rig.step();
    let ready = now(&rig);
    assert_eq!(stats(&rig).applied, 1);
    assert_eq!(stats(&rig).waiting_since, Some(ready));
    // Every applied result starts it over, on the tick that applied it.
    let mut applied = stats(&rig).applied;
    let mut restarts = 0;
    for _ in 0..(5.0 * FPS) as usize {
        rig.step();
        let d = stats(&rig);
        if d.applied > applied {
            applied = d.applied;
            restarts += 1;
            assert_eq!(d.waiting_since, Some(now(&rig)));
        }
        assert!(d.waiting_since >= Some(ready));
    }
    assert!(
        restarts >= 4,
        "a result a second, {restarts} in five seconds"
    );
    // Between two results the wait is never longer than the interval.
    let waited = now(&rig) - stats(&rig).waiting_since.unwrap();
    assert!(waited <= interval, "{waited:?}");
}

#[test]
fn failed_stale_and_unanswered_passes_leave_the_wait_running() {
    // Every pass fails: the wait starts when the first has, and runs on.
    let mut rig = Rig::new(config(1)).with_detector(failing());
    rig.run(2);
    let start = now(&rig);
    assert_eq!(stats(&rig).errors, 1);
    rig.run_secs(6.0);
    let d = stats(&rig);
    assert!(d.errors >= 5 && d.applied == 0, "{d:?}");
    assert_eq!(d.waiting_since, Some(start));
    // Every result comes back too old: a result may be 10 ms old here,
    // and each is held back a tick, so it is applied when the source's
    // newest frame is a frame (33 ms) newer than the one it looked at.
    let mut c = config(1);
    c.discovery.max_result_age_s = 0.01;
    let mut rig = Rig::new(c);
    let mut start = None;
    let mut held = Vec::new();
    for _ in 0..(6.0 * FPS) as usize {
        let answered = std::mem::replace(&mut rig.pending, held);
        held = answered;
        rig.step();
        if start.is_none() && stats(&rig).stale == 1 {
            start = Some(now(&rig));
        }
    }
    let d = stats(&rig);
    assert!(d.stale >= 5 && d.applied == 0, "{d:?}");
    assert!(start.is_some());
    assert_eq!(d.waiting_since, start);
    assert_eq!(d.max_result_age, Duration::from_millis(10));
    // No request is ever answered: the engine gives each up, and the wait
    // starts when it gave the first up.
    let c = config(1);
    let timeout = c.discovery.timeout();
    let mut rig = Rig::new(c);
    let mut start = None;
    for _ in 0..(25.0 * FPS) as usize {
        rig.pending.clear();
        rig.step();
        let d = stats(&rig);
        if start.is_none() && d.timeouts == 1 {
            start = Some(now(&rig));
        }
        assert_eq!(d.waiting_since, start, "{d:?}");
    }
    let d = stats(&rig);
    assert!(d.timeouts >= 2 && d.applied == 0, "{d:?}");
    let start = start.unwrap();
    assert!(
        start >= timeout && start < timeout + Duration::from_millis(100),
        "{start:?}"
    );
}

#[test]
fn a_slow_first_look_raises_nothing() {
    // The detector's first answer takes six seconds (a model builds what
    // it caches on first use) and is dropped as stale; the ones after it
    // come at once.
    let mut rig = Rig::new(config(1));
    let mut alarms = Alarms::new();
    rig.step();
    let first = std::mem::take(&mut rig.pending);
    assert_eq!(first.len(), 1, "the first look is out");
    for _ in 0..(6.0 * FPS) as usize {
        rig.step();
        assert_eq!(alarms.observe(&rig.snapshot()), []);
        let d = stats(&rig);
        assert_eq!((d.requests, d.waiting_since), (1, None), "{d:?}");
    }
    rig.pending = first;
    rig.step();
    let d = stats(&rig);
    assert_eq!((d.stale, d.applied), (1, 0), "{d:?}");
    assert_eq!(d.waiting_since, Some(now(&rig)), "the wait starts now");
    assert_eq!(alarms.observe(&rig.snapshot()), []);
    for _ in 0..(10.0 * FPS) as usize {
        rig.step();
        assert_eq!(alarms.observe(&rig.snapshot()), []);
    }
    assert!(stats(&rig).applied >= 8);
}

#[test]
fn a_detector_dead_from_the_start_is_reported_once_its_first_look_is_given_up() {
    let c = config(1);
    let timeout = c.discovery.timeout();
    let mut rig = Rig::new(c);
    let mut alarms = Alarms::new();
    let mut changes = Vec::new();
    for _ in 0..(20.0 * FPS) as usize {
        rig.pending.clear();
        rig.step();
        changes.extend(alarms.observe(&rig.snapshot()));
    }
    let [AlarmChange::Raised(alarm)] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!(alarm.cause, AlarmCause::DetectorNotDelivering(cam()));
    let after = alarm.raised_at - timeout;
    assert!(
        after >= Duration::from_secs(5) && after < Duration::from_millis(5200),
        "five seconds after the engine gave the first look up: {after:?}"
    );
    assert!(
        alarm.message.contains("cam: the detector is not answering"),
        "{}",
        alarm.message
    );
}

#[test]
fn a_source_with_no_picture_or_no_prompt_is_not_waiting() {
    let mut rig = Rig::new(config(1));
    rig.run_secs(2.0);
    assert!(stats(&rig).waiting_since.is_some());
    // The source stalls: once it counts as off the air, nothing is wanted.
    rig.advancing = false;
    rig.run_secs(1.5);
    assert!(!rig.snapshot().sources[0].available);
    assert_eq!(stats(&rig).waiting_since, None);
    // Back (the second tick brings its first new frame): the wait starts
    // on the tick it came back on, not before.
    rig.advancing = true;
    rig.run(2);
    assert!(rig.snapshot().sources[0].available);
    assert_eq!(stats(&rig).waiting_since, Some(now(&rig)));
    // The last prompt is removed: nothing to look for.
    rig.run_secs(2.0);
    rig.apply(EngineCommand::RemoveQuery {
        query: QueryId("person".into()),
    })
    .unwrap();
    rig.step();
    assert_eq!(stats(&rig).waiting_since, None);
    rig.run_secs(3.0);
    assert_eq!(stats(&rig).waiting_since, None);
    // A prompt again: the wait starts then.
    rig.apply(EngineCommand::AddQuery {
        name: "Person".into(),
        prompt: "person".into(),
        presets: None,
        literal: false,
    })
    .unwrap();
    rig.step();
    assert_eq!(stats(&rig).waiting_since, Some(now(&rig)));
}

#[test]
fn a_source_without_a_detector_never_waits() {
    let c = config(1);
    let pattern = SyntheticPattern::new(W, H, FPS, 1).unwrap();
    let info = SourceInfo {
        id: cam(),
        width: W,
        height: H,
        fps: FPS,
        audio: None,
    };
    let mut core = EngineCore::new(&c, vec![info], &[false]).unwrap();
    for tick in 0..60 {
        let feed = SourceFeed {
            state: SourceState::Running,
            frame: Some(pattern.frame(&cam(), tick)),
            detector_loading: false,
            error: None,
            info: None,
        };
        let now = Duration::from_secs_f64(tick as f64 / FPS);
        let out = core.tick(now, &[feed], Vec::new());
        assert!(out.requests.is_empty());
    }
    let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
    let source = &snap.sources[0];
    assert!(!source.discovery_enabled && source.available);
    assert_eq!(source.discovery, DiscoveryStats::default());
}

/// The causes `changes` raised, in order.
fn raised(changes: &[AlarmChange]) -> Vec<AlarmCause> {
    changes
        .iter()
        .filter_map(|c| match c {
            AlarmChange::Raised(alarm) => Some(alarm.cause.clone()),
            AlarmChange::Cleared { .. } => None,
        })
        .collect()
}

#[test]
fn the_detector_alarm_follows_a_real_core() {
    let dead = AlarmCause::DetectorNotDelivering(cam());
    let mut rig = Rig::new(config(1));
    let mut alarms = Alarms::new();
    // Preparing, then delivering: nothing to report.
    rig.loading = true;
    for _ in 0..(8.0 * FPS) as usize {
        rig.step();
        assert_eq!(alarms.observe(&rig.snapshot()), []);
    }
    rig.loading = false;
    for _ in 0..(20.0 * FPS) as usize {
        rig.step();
        assert_eq!(alarms.observe(&rig.snapshot()), []);
    }
    // The detector starts failing: raised five seconds after the last
    // result, with the error in the sentence.
    let last = stats(&rig).waiting_since.unwrap();
    rig.detector = Box::new(failing());
    let mut changes = Vec::new();
    for _ in 0..(7.0 * FPS) as usize {
        rig.step();
        changes.extend(alarms.observe(&rig.snapshot()));
    }
    let [AlarmChange::Raised(alarm)] = &changes[..] else {
        panic!("{changes:?}");
    };
    assert_eq!(alarm.cause, dead);
    let waited = alarm.raised_at - last;
    assert!(
        waited >= Duration::from_secs(5) && waited < Duration::from_millis(5100),
        "{waited:?}"
    );
    assert!(
        alarm.message.contains("cam: the detector is failing")
            && alarm.message.contains("out of memory"),
        "{}",
        alarm.message
    );
    // Working again: cleared after five seconds of results.
    let pattern = rig.pattern.clone();
    rig.detector = Box::new(synthetic_detector(pattern, 0.9));
    let mut changes = Vec::new();
    for _ in 0..(8.0 * FPS) as usize {
        rig.step();
        changes.extend(alarms.observe(&rig.snapshot()));
    }
    assert!(
        matches!(&changes[..], [AlarmChange::Cleared { alarm, .. }] if alarm.cause == dead),
        "{changes:?}"
    );
}

/// Runs three sources that take turns on one detector (a sidecar's
/// settings; no process is started) for `secs` seconds, every pass taking
/// `pass`, and returns the detector causes raised and the statistics of
/// each source at the end.
fn shared_studio(pass: Duration, secs: f64) -> (Vec<AlarmCause>, Vec<DiscoveryStats>) {
    let mut c = config(1);
    let first = c.sources[0].clone();
    c.sources = (0..3)
        .map(|i| SourceEntry {
            id: format!("cam-{i}"),
            ..first.clone()
        })
        .collect();
    c.detector = DetectorSettings::Sidecar(SidecarSettings::new(["sidecar"]));
    let pattern = SyntheticPattern::new(W, H, FPS, 1).unwrap();
    let ids: Vec<SourceId> = c.sources.iter().map(|s| s.source_id()).collect();
    let info = |id: &SourceId| SourceInfo {
        id: id.clone(),
        width: W,
        height: H,
        fps: FPS,
        audio: None,
    };
    let mut core = EngineCore::new(&c, ids.iter().map(info).collect(), &[true; 3]).unwrap();
    let mut detector = synthetic_detector(pattern.clone(), 0.9);
    let mut alarms = Alarms::new();
    let mut causes = Vec::new();
    let mut running: Vec<(Duration, usize, DiscoveryRequest)> = Vec::new();
    for tick in 0..(secs * FPS) as u64 {
        let now = Duration::from_secs_f64(tick as f64 / FPS);
        let feeds: Vec<SourceFeed> = ids
            .iter()
            .map(|id| SourceFeed {
                state: SourceState::Running,
                frame: Some(pattern.frame(id, tick)),
                detector_loading: false,
                error: None,
                info: None,
            })
            .collect();
        let (done, rest): (Vec<_>, Vec<_>) = running.into_iter().partition(|(at, ..)| *at <= now);
        running = rest;
        let results = done
            .into_iter()
            .map(|(_, source, req)| DiscoveryResult {
                source,
                outcome: detector
                    .detect(&req.frame, &req.queries)
                    .map_err(|e| e.to_string()),
                queries: req.queries.iter().map(|q| q.id.clone()).collect(),
                frame: req.frame,
                faint: Vec::new(),
                latency: pass,
            })
            .collect();
        let out = core.tick(now, &feeds, results);
        for (source, req) in out.requests {
            running.push((now + pass, source, req));
        }
        let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
        causes.extend(raised(&alarms.observe(&snap)));
    }
    let snap = core.snapshot(OutputView::default(), TimingView::default(), true);
    let stats = snap.sources.iter().map(|s| s.discovery.clone()).collect();
    (causes, stats)
}

#[test]
fn sources_taking_turns_on_a_detector_that_keeps_up_raise_nothing() {
    // SAM 3.1's measured 1.05 s a pass: each of the three sources gets a
    // result every 3.15 s, which is how a shared detector works.
    let (causes, stats) = shared_studio(Duration::from_millis(1050), 40.0);
    assert_eq!(causes, []);
    assert!(stats.iter().all(|d| d.applied >= 10 && d.stale == 0));
    // At 2.8 s a pass, just inside the 3 s a result may be old, results
    // are still applied (one every 8.4 s per source): only the warning.
    let (causes, stats) = shared_studio(Duration::from_millis(2800), 60.0);
    assert!(stats.iter().all(|d| d.applied >= 5), "{stats:?}");
    assert_eq!(causes.len(), 3, "{causes:?}");
    assert!(
        causes
            .iter()
            .all(|c| matches!(c, AlarmCause::DetectorSlow(_))),
        "{causes:?}"
    );
}

#[test]
fn sources_taking_turns_on_a_detector_that_is_too_slow_all_raise() {
    // 3.5 s a pass: every result is older than the 3 s limit.
    let (causes, stats) = shared_studio(Duration::from_millis(3500), 40.0);
    assert!(stats.iter().all(|d| d.applied == 0 && d.stale >= 2));
    let dead: Vec<AlarmCause> = (0..3)
        .map(|i| AlarmCause::DetectorNotDelivering(SourceId(format!("cam-{i}"))))
        .collect();
    for cause in &dead {
        assert!(causes.contains(cause), "{cause}: {causes:?}");
    }
}
