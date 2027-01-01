//! Tests of the discovery tier's parts: the staleness rule, the synthetic
//! detector, the detector factory, and a worker's life (loading, passes,
//! panics, stopping; a pass that hangs is played by a scripted detector
//! that waits at a gate the test opens afterwards, so no thread is left
//! running).

use super::*;
use ac_core::{Rect, SourceId};
use std::sync::mpsc::{RecvTimeoutError, channel};

/// `v` milliseconds.
fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// Polls `w` until its loader has returned (at most ten seconds).
fn wait_loaded(w: &mut DiscoveryWorker) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while w.is_loading() {
        assert!(Instant::now() < deadline, "the loader never returned");
        std::thread::sleep(ms(1));
    }
}

#[test]
fn staleness_rules() {
    let age = ms(2000);
    let newest = |v| Some((0, ms(v)));
    assert_eq!(staleness(0, 10, ms(300), None, newest(400), age), None);
    assert_eq!(staleness(0, 10, ms(300), Some(9), None, age), None);
    assert_eq!(
        staleness(0, 10, ms(300), Some(10), newest(300), age),
        Some(Staleness::Superseded)
    );
    assert_eq!(
        staleness(0, 10, ms(300), None, newest(2301), age),
        Some(Staleness::TooOld)
    );
    // A result newer than the newest frame seen is fine.
    assert_eq!(staleness(0, 10, ms(900), None, newest(300), age), None);
    // The source reconnected since: dropped however recent; a result of
    // the newest epoch is judged as before.
    let reconnected = Some((1, ms(310)));
    let old = staleness(0, 10, ms(300), None, reconnected, age);
    assert_eq!(old, Some(Staleness::OldEpoch));
    assert_eq!(staleness(1, 11, ms(310), Some(10), reconnected, age), None);
}

#[test]
fn synthetic_detector_reports_ground_truth_for_every_query() {
    let p = SyntheticPattern::new(64, 36, 30.0, 3).unwrap();
    let mut d = synthetic_detector(p.clone(), 0.8);
    let f = p.frame(&SourceId("s".into()), 45);
    let q = [PromptQuery::new("a", "person"), PromptQuery::new("b", "x")];
    let out = d.detect(&f, &q).unwrap();
    assert_eq!(out.len(), 6);
    let truth = p.ground_truth(f.pts);
    assert_eq!(out[0].bbox, truth[0].bbox);
    assert_eq!(out[3].query, QueryId("b".into()));
    assert!(out.iter().all(|d| d.score == 0.8));
    assert!(out.iter().all(|d| d.extent == Extent::Object));
    assert!(d.detect(&f, &[]).unwrap().is_empty());
}

#[test]
fn detector_factory_follows_the_settings() {
    let synthetic = SourceConfig::Synthetic {
        width: 64,
        height: 36,
        fps: 30.0,
        subjects: 1,
    };
    let file = SourceConfig::File {
        path: "a.mp4".into(),
        loop_playback: false,
        max_width: None,
        audio: false,
        start_s: None,
        duration_s: None,
    };
    assert!(
        build_detector(&DetectorSettings::None, &synthetic)
            .unwrap()
            .is_none()
    );
    let s = DetectorSettings::Synthetic { score: 0.9 };
    assert!(build_detector(&s, &synthetic).unwrap().is_some());
    assert!(build_detector(&s, &file).is_err());
    let owl = DetectorSettings::Owl {
        model: "/nonexistent/owl.onnx".into(),
        text_encoder: None,
        tokenizer: "/nonexistent/tokenizer.json".into(),
        input_size: None,
        score_threshold: None,
        use_coreml: None,
        people_first: None,
        person_threshold: None,
        tiles: None,
    };
    assert!(build_detector(&owl, &file).is_err());
}

#[test]
fn worker_answers_with_the_frame_it_saw_and_survives_panics() {
    let (tx, rx) = channel();
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let c = calls.clone();
    let detector = ScriptedDetector::from_fn("flaky", move |_, queries| {
        if c.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            panic!("first call fails");
        }
        Ok(vec![Detection {
            query: queries[0].id.clone(),
            bbox: Rect::new(0.1, 0.1, 0.2, 0.2),
            score: 0.5,
            extent: Extent::Object,
        }])
    });
    let mut w = DiscoveryWorker::spawn(3, "t", ready(Box::new(detector)), tx).unwrap();
    let p = SyntheticPattern::new(16, 9, 30.0, 0).unwrap();
    let queries = vec![PromptQuery::new("q", "thing")];
    for seq in [7, 8] {
        w.submit(DiscoveryRequest {
            frame: p.frame(&SourceId("s".into()), seq),
            queries: queries.clone(),
        });
        let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((r.source, r.frame.seq), (3, seq));
        assert_eq!(r.queries, [QueryId("q".into())], "what it looked for");
        if seq == 7 {
            assert!(r.outcome.unwrap_err().contains("panicked"));
        } else {
            assert_eq!(r.outcome.unwrap().len(), 1);
        }
    }
    w.stop();
    w.stop();
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());
}

/// A worker hands on what its detector saw: the faint boxes of a pass
/// beside its detections, and none with an answer that failed.
#[test]
fn a_worker_hands_on_the_faint_boxes_of_a_pass() {
    let (tx, rx) = channel();
    let p = SyntheticPattern::new(16, 9, 30.0, 0).unwrap();
    let source = SourceId("s".into());
    let frame = p.frame(&source, 7);
    let boxed = |x: f64, score: f32| Detection {
        query: QueryId("q".into()),
        bbox: Rect::new(x, 0.1, 0.2, 0.2),
        score,
        extent: Extent::Object,
    };
    let (found, faint) = (vec![boxed(0.1, 0.5)], vec![boxed(0.6, 0.2)]);
    // A detector that has faint boxes to give: the replay of a log.
    let looked_for = vec![QueryId("q".into())];
    let pass = ac_vision::PassRecord::new(source.clone(), 7, frame.pts, looked_for, found.clone())
        .with_faint(faint.clone());
    let detector = ac_vision::ReplayDetector::new(source.clone(), vec![pass], Duration::ZERO);
    let mut w = DiscoveryWorker::spawn(0, "t", ready(Box::new(detector)), tx).unwrap();
    let queries = vec![PromptQuery::new("q", "thing")];
    w.submit(DiscoveryRequest {
        frame,
        queries: queries.clone(),
    });
    let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(r.outcome.unwrap(), found);
    assert_eq!(r.faint, faint);
    // No pass of the log is about this frame.
    w.submit(DiscoveryRequest {
        frame: p.frame(&source, 8),
        queries,
    });
    let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(r.outcome.is_err() && r.faint.is_empty(), "{r:?}");
    w.stop();
}

#[test]
fn a_worker_whose_loader_fails_answers_every_request_with_the_reason() {
    let (tx, rx) = channel();
    let loader: DetectorLoader = Box::new(|| Err("no such model".into()));
    let mut w = DiscoveryWorker::spawn(0, "t", loader, tx).unwrap();
    let p = SyntheticPattern::new(16, 9, 30.0, 0).unwrap();
    for seq in [1, 2] {
        w.submit(DiscoveryRequest {
            frame: p.frame(&SourceId("s".into()), seq),
            queries: vec![PromptQuery::new("q", "thing")],
        });
        let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(r.frame.seq, seq);
        let message = r.outcome.unwrap_err();
        assert!(message.contains("failed to load") && message.contains("no such model"));
    }
    w.stop();
}

#[test]
fn stopping_a_loading_worker_does_not_wait_for_the_load() {
    let (tx, _rx) = channel();
    let (release, gate) = channel::<()>();
    let loader: DetectorLoader = Box::new(move || {
        let _ = gate.recv_timeout(Duration::from_secs(30));
        Err("released".into())
    });
    let mut w = DiscoveryWorker::spawn(0, "t", loader, tx).unwrap();
    let started = Instant::now();
    assert!(!w.stop(), "a loading worker is detached, not joined");
    assert!(started.elapsed() < Duration::from_secs(5));
    release.send(()).unwrap();
}

#[test]
fn stopping_a_loaded_worker_joins_it() {
    let (tx, _rx) = channel();
    let loader: DetectorLoader = Box::new(|| Err("none".into()));
    let mut w = DiscoveryWorker::spawn(0, "t", loader, tx).unwrap();
    wait_loaded(&mut w);
    assert!(w.stop());
    assert!(!w.stop(), "already stopped");
}

/// One request for a pass on frame `seq` of a small synthetic picture.
fn request(seq: u64) -> DiscoveryRequest {
    let p = SyntheticPattern::new(16, 9, 30.0, 0).unwrap();
    DiscoveryRequest {
        frame: p.frame(&SourceId("s".into()), seq),
        queries: vec![PromptQuery::new("q", "thing")],
    }
}

#[test]
fn a_worker_whose_pass_hangs_is_left_behind_at_the_limit() {
    let (tx, rx) = channel();
    let (entered_tx, entered) = channel::<()>();
    let (release, gate) = channel::<()>();
    let detector = ScriptedDetector::from_fn("stuck", move |_, _| {
        let _ = entered_tx.send(());
        let _ = gate.recv_timeout(Duration::from_secs(60));
        Ok(Vec::new())
    });
    let mut w = DiscoveryWorker::spawn(0, "t", ready(Box::new(detector)), tx).unwrap();
    wait_loaded(&mut w);
    w.submit(request(1));
    entered.recv_timeout(Duration::from_secs(10)).unwrap();

    let started = Instant::now();
    assert!(!w.stop_within(ms(50)), "a hung worker is not joined");
    let waited = started.elapsed();
    assert!(waited >= ms(50), "the pass got its time: {waited:?}");
    assert!(waited < Duration::from_secs(5), "and no more: {waited:?}");
    let again = Instant::now();
    assert!(!w.stop(), "already stopped");
    assert!(
        again.elapsed() < Duration::from_secs(1),
        "nothing to wait for"
    );
    assert!(rx.try_recv().is_err(), "the pass has not answered");

    // Detached, not killed: once its pass returns, the thread answers,
    // finds its slot closed and ends by itself (its sender goes with it).
    release.send(()).unwrap();
    let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((r.frame.seq, r.outcome.unwrap().len()), (1, 0));
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10)).unwrap_err(),
        RecvTimeoutError::Disconnected
    );
}

#[test]
fn stopping_waits_for_a_pass_in_progress_that_ends_within_the_limit() {
    let (tx, rx) = channel();
    let (entered_tx, entered) = channel::<()>();
    let detector = ScriptedDetector::from_fn("slow", move |_, _| {
        let _ = entered_tx.send(());
        std::thread::sleep(ms(150));
        Ok(Vec::new())
    });
    let mut w = DiscoveryWorker::spawn(0, "t", ready(Box::new(detector)), tx).unwrap();
    wait_loaded(&mut w);
    w.submit(request(1));
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    // A request the worker has not started is dropped, not run.
    w.submit(request(2));
    assert!(w.stop(), "the worker is joined after its pass");
    assert_eq!(rx.try_recv().unwrap().frame.seq, 1, "which it finished");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10)).unwrap_err(),
        RecvTimeoutError::Disconnected,
        "and it ran no other"
    );
}

#[test]
fn dropping_a_worker_whose_pass_hangs_does_not_wait_for_it_forever() {
    let (tx, rx) = channel();
    let (entered_tx, entered) = channel::<()>();
    let (release, gate) = channel::<()>();
    let detector = ScriptedDetector::from_fn("stuck", move |_, _| {
        let _ = entered_tx.send(());
        let _ = gate.recv_timeout(Duration::from_secs(60));
        Ok(Vec::new())
    });
    let mut w = DiscoveryWorker::spawn(0, "t", ready(Box::new(detector)), tx).unwrap();
    wait_loaded(&mut w);
    w.submit(request(1));
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    let started = Instant::now();
    drop(w);
    let waited = started.elapsed();
    assert!(
        waited >= STOP_TIMEOUT && waited < STOP_TIMEOUT + Duration::from_secs(5),
        "the drop waited the stop limit, not the pass: {waited:?}"
    );
    release.send(()).unwrap();
    assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok());
}

#[test]
fn a_worker_is_loading_until_its_loader_returns() {
    let (tx, rx) = channel();
    let (release, gate) = channel::<()>();
    let detector = synthetic_detector(SyntheticPattern::new(16, 9, 30.0, 1).unwrap(), 0.5);
    let loader: DetectorLoader = Box::new(move || {
        gate.recv_timeout(Duration::from_secs(30))
            .map_err(|e| e.to_string())?;
        Ok(Box::new(detector) as Box<dyn Detector>)
    });
    let mut w = DiscoveryWorker::spawn(0, "t", loader, tx).unwrap();
    let p = SyntheticPattern::new(16, 9, 30.0, 1).unwrap();
    w.submit(DiscoveryRequest {
        frame: p.frame(&SourceId("s".into()), 1),
        queries: vec![PromptQuery::new("q", "thing")],
    });
    for _ in 0..20 {
        assert!(w.is_loading(), "the gate is still shut");
        std::thread::sleep(ms(5));
    }
    assert!(
        rx.try_recv().is_err(),
        "no pass runs before the detector is ready"
    );
    release.send(()).unwrap();
    wait_loaded(&mut w);
    assert!(!w.is_loading(), "ready stays ready");
    let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((r.frame.seq, r.outcome.unwrap().len()), (1, 1));
    assert!(w.stop(), "a loaded worker is joined");

    // A ready-made detector is ready as soon as its thread runs.
    let (tx, _rx) = channel();
    let detector = synthetic_detector(SyntheticPattern::new(16, 9, 30.0, 0).unwrap(), 0.5);
    let mut w = DiscoveryWorker::spawn(0, "t", ready(Box::new(detector)), tx).unwrap();
    wait_loaded(&mut w);
    assert!(w.stop());
}

#[test]
fn a_panicking_loader_does_not_take_the_worker_down() {
    let (tx, rx) = channel();
    let loader: DetectorLoader = Box::new(|| panic!("boom"));
    let w = DiscoveryWorker::spawn(0, "t", loader, tx).unwrap();
    let p = SyntheticPattern::new(16, 9, 30.0, 0).unwrap();
    w.submit(DiscoveryRequest {
        frame: p.frame(&SourceId("s".into()), 1),
        queries: vec![PromptQuery::new("q", "thing")],
    });
    let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(r.outcome.unwrap_err().contains("panicked"));
}
