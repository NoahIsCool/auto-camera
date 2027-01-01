//! Headless runs on small synthetic studios (real time, about a second each).

mod detections;
mod keep_awake;
mod restarts;
mod summary;
mod trace;

use super::report::round;
use super::*;
use crate::testing::{have, temp_path};
use ac_core::{Rect, ShotSize, TrackState};
use ac_engine::{
    DetectorSettings, EngineCore, OutputView, PresetSpec, QuerySettings, ShotView, SidecarSettings,
    TimingView,
};
use ac_media::SourceInfo;
use ac_sources::SourceConfig;
use std::path::PathBuf;

/// A small synthetic studio with ground-truth discovery and no director.
fn studio() -> StudioConfig {
    let mut c = StudioConfig::with_source(
        "stage",
        SourceConfig::Synthetic {
            width: 320,
            height: 180,
            fps: 30.0,
            subjects: 2,
        },
    );
    c.detector = DetectorSettings::Synthetic { score: 0.9 };
    c.discovery.rate_hz = 10.0;
    c.queries.push(QuerySettings {
        id: None,
        name: "Person".into(),
        prompt: "person".into(),
        presets: Some(vec![PresetSpec::Size(ShotSize::Medium)]),
        literal: false,
        priority: None,
    });
    c.output.width = 320;
    c.output.height = 180;
    // Not a test of the encoder: libx264 behaves the same everywhere.
    c.output.encoder = ac_engine::EncoderSetting::Libx264;
    c.director.mode = DirectorMode::Off;
    c
}

/// Run options.
fn options(seconds: f64, record: Option<PathBuf>) -> HeadlessOptions {
    HeadlessOptions {
        seconds,
        record,
        trace: None,
        record_detections: None,
    }
}

/// The snapshot of [`studio`] before its first tick, built by a real core:
/// its detector is still preparing.
fn preparing_snapshot() -> Arc<EngineSnapshot> {
    first_snapshot(&studio())
}

/// The snapshot of `config` (one 320x180 source, "stage") before its
/// first tick, built by a real core that starts no detector.
fn first_snapshot(config: &StudioConfig) -> Arc<EngineSnapshot> {
    let info = SourceInfo {
        id: ac_core::SourceId("stage".into()),
        width: 320,
        height: 180,
        fps: 30.0,
        audio: None,
    };
    let core = EngineCore::new(config, vec![info], &[true]).unwrap();
    Arc::new(core.snapshot(OutputView::default(), TimingView::default(), true))
}

#[test]
fn a_run_without_a_director_puts_the_wide_on_program() {
    let s = run(
        studio(),
        Path::new("studio.toml"),
        &options(0.6, None),
        &QuitSignal::new(),
    );
    assert!(s.ok, "{:?}", s.error);
    assert!(s.ticks > 10);
    assert_eq!(s.program.last.as_deref(), Some("stage/wide"));
    assert_eq!(s.program.log[0].1, "stage/wide");
    assert!(s.shots.iter().any(|v| v.id == "stage/wide"));
    assert_eq!(s.max_subjects, 2);
    assert_eq!(s.sources[0].size, [320, 180]);
    assert!(s.sources[0].discovery_applied > 0);
    assert!(!s.sources[0].discovery_preparing);
    let ready = s.sources[0]
        .detector_ready_s
        .expect("the detector was ready");
    assert!((0.0..s.media_seconds).contains(&ready), "{ready}");
    assert_eq!(s.subjects.len(), 2);
    for (subject, id) in s.subjects.iter().zip([1, 2]) {
        assert_eq!((subject.id, subject.source.as_str()), (id, "stage"));
        assert_eq!(
            (subject.query.as_str(), subject.state),
            ("person", TrackState::Tracking)
        );
        assert!(subject.aliases.is_empty());
        assert!(
            subject.bbox[2] > 0.0 && subject.bbox[3] > 0.0,
            "{subject:?}"
        );
    }
    assert!(s.output.is_none());
    assert_eq!(s.threads_joined, 1, "the discovery worker");
    assert_eq!(s.director.mode, DirectorMode::Off);
    assert!((s.timing.budget_ms - 33.33).abs() < 0.01);
    // Prompt feedback: the ground truth finds both subjects at 0.9.
    let m = &s.queries[0].matches;
    assert_eq!(m.len(), 1, "{m:?}");
    assert_eq!(
        (m[0].source.as_str(), m[0].count, m[0].best),
        ("stage", 2, Some(0.9))
    );
    let json = serde_json::to_value(&s.queries[0]).unwrap();
    assert_eq!(json["matches"][0]["count"], 2);
    assert_eq!(json["matches"][0]["best"], 0.9);
}

#[test]
fn a_run_whose_source_ignores_the_whole_picture_makes_no_subject() {
    let mut c = studio();
    c.sources[0].ignore = vec![ac_core::Rect::FULL];
    let s = run(
        c,
        Path::new("studio.toml"),
        &options(0.6, None),
        &QuitSignal::new(),
    );
    assert!(s.ok, "{:?}", s.error);
    assert!(s.sources[0].discovery_applied > 0);
    assert_eq!(s.sources[0].ignore, [[0.0, 0.0, 1.0, 1.0]]);
    assert_eq!((s.max_subjects, s.subjects.len()), (0, 0));
    assert_eq!(s.sources[0].subjects_created, 0);
    let ids: Vec<&str> = s.shots.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, ["stage/wide"]);
    // The detector found both subjects, and the report says where they
    // went.
    let m = &s.queries[0].matches;
    assert_eq!(m.len(), 1, "{m:?}");
    assert_eq!((m[0].count, m[0].kept, m[0].ignored), (0, 0, 2));
    assert_eq!(m[0].best, None);
}

#[test]
fn a_run_with_the_auto_director_switches_by_itself() {
    let mut c = studio();
    c.director.mode = DirectorMode::Auto;
    // The establishing take mixes up from black over 0.8 s.
    let s = run(
        c,
        Path::new("studio.toml"),
        &options(1.5, None),
        &QuitSignal::new(),
    );
    assert!(s.ok, "{:?}", s.error);
    assert!(s.program.changes >= 1);
    assert!(!s.program.log.is_empty());
    assert!(s.director.takes >= 1);
}

#[test]
fn unusable_setups_fail_with_a_summary() {
    // A missing file only keeps its source offline (see `no_picture`); a
    // pattern that cannot be made stops the start.
    let unusable = StudioConfig::with_source(
        "f",
        SourceConfig::Synthetic {
            width: 320,
            height: 180,
            fps: 0.0,
            subjects: 1,
        },
    );
    let s = run(
        unusable,
        Path::new("x.toml"),
        &options(1.0, None),
        &QuitSignal::new(),
    );
    assert!(!s.ok);
    let error = s.error.unwrap();
    assert!(error.contains("did not start"), "{error}");
    assert!(error.contains("frame rate"), "{error}");
    assert!(s.sources.is_empty());
}

#[test]
fn a_recording_that_exists_is_kept_and_the_run_records_beside_it() {
    if !have("ffmpeg") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let existing = temp_path("existing.mp4");
    std::fs::write(&existing, b"keep me").unwrap();
    let s = run(
        studio(),
        Path::new("x.toml"),
        &options(1.0, Some(existing.clone())),
        &QuitSignal::new(),
    );
    // A recording that exists is never overwritten and no longer stops the
    // show: the run records beside it, under the next free name.
    assert!(s.ok, "{:?}", s.error);
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
    let beside = existing.with_file_name(format!(
        "{}-2.mp4",
        existing.file_stem().unwrap().to_str().unwrap()
    ));
    let written = s.output.as_ref().and_then(|o| o.record_path.as_deref());
    assert_eq!(written, Some(beside.as_path()));
    assert!(std::fs::metadata(&beside).unwrap().len() > 0);
    std::fs::remove_file(existing).unwrap();
    std::fs::remove_file(beside).unwrap();
}

/// Real time, except that the engine thread's clock reading number `fuse`
/// panics: a stand-in for any bug inside a tick.
#[derive(Debug)]
struct Grenade {
    /// The instant that reads as zero.
    origin: Instant,
    /// Readings taken on the engine thread so far.
    calls: std::sync::atomic::AtomicU64,
    /// Reading that panics.
    fuse: u64,
}

impl ac_sources::Clock for Grenade {
    fn now(&self) -> Duration {
        if std::thread::current().name() == Some("ac-engine")
            && self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == self.fuse
        {
            panic!("injected failure inside a tick");
        }
        self.origin.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

#[test]
fn a_run_whose_engine_dies_fails_at_once_with_the_reason() {
    let clock = Arc::new(Grenade {
        origin: Instant::now(),
        calls: Default::default(),
        fuse: 200,
    });
    let started = Instant::now();
    let s = run_with(
        studio(),
        Path::new("x.toml"),
        &options(30.0, None),
        EngineOptions {
            clock,
            ..EngineOptions::default()
        },
        &QuitSignal::new(),
        awake::log,
    );
    assert!(!s.ok);
    let error = s.error.as_deref().unwrap_or_default();
    assert!(error.contains("injected failure"), "{error}");
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "the run waited out its time: {:?}",
        started.elapsed()
    );
}

#[test]
fn a_recording_run_finalizes_the_file() {
    if !have("ffmpeg") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let path = temp_path("headless.mp4");
    let s = run(
        studio(),
        Path::new("x.toml"),
        &options(1.0, Some(path.clone())),
        &QuitSignal::new(),
    );
    assert!(s.ok, "{:?}", s.error);
    let out = s.output.as_ref().expect("output summary");
    assert_eq!(out.state, "finished");
    assert_eq!(out.exit_code, Some(0));
    assert!(out.frames_written >= 20, "{out:?}");
    assert_eq!(out.record_path.as_deref(), Some(path.as_path()));
    assert!(std::fs::metadata(&path).is_ok_and(|m| m.len() > 0));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn the_summary_is_json() {
    let mut config = studio();
    // No presets: the shot words decide, and the role word is rewritten.
    config
        .queries
        .push(QuerySettings::new("Speaker", "speaker upper body"));
    let s = run(
        config,
        Path::new("studio.toml"),
        &options(0.5, None),
        &QuitSignal::new(),
    );
    let v: serde_json::Value = serde_json::to_value(&s).unwrap();
    for key in [
        "ok", "ticks", "sources", "queries", "shots", "subjects", "program", "director", "timing",
        "output",
    ] {
        assert!(v.get(key).is_some(), "{key}");
    }
    assert_eq!(v["director"]["mode"], "off");
    assert_eq!(v["shots"][0]["status"], "wide");
    assert_eq!(v["shots"][0]["limited_by_zoom"], false);
    assert!(v["shots"][0]["same_picture_as"].is_null());
    let plain = &v["queries"][0];
    assert_eq!(plain["prompt"], "person");
    assert_eq!(plain["detector_phrase"], "person");
    assert_eq!(plain["presets"], serde_json::json!(["medium"]));
    assert_eq!(plain["notes"], serde_json::json!([]));
    let speaker = &v["queries"][1];
    assert_eq!(speaker["prompt"], "speaker upper body");
    assert_eq!(speaker["detector_phrase"], "a person speaking");
    assert_eq!(
        speaker["shot_words"],
        serde_json::json!(["medium", "medium_close"])
    );
    assert_eq!(
        speaker["presets"],
        serde_json::json!(["medium", "medium_close"])
    );
    assert_eq!(speaker["basis"], "person");
    assert_eq!(speaker["literal"], false);
    assert_eq!(
        speaker["parse"],
        "Detector sees: a person speaking · Framing: Medium, Medium close (person)"
    );
    // The role is an action, which the notes say.
    let notes = speaker["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    let note = notes[0].as_str().unwrap();
    assert!(
        note.starts_with("\"speaker\" asks the detector for \"a person speaking\", an action")
            && note.ends_with("take the speaker's shot by hand"),
        "{note}"
    );
    assert!(v["output"].is_null());
    let source = &v["sources"][0];
    assert_eq!(source["state"], "running");
    assert!(source["error"].is_null());
    assert_eq!(source["discovery_preparing"], false);
    assert!(source["detector_ready_s"].is_number());
    let wide = &v["shots"][0];
    for key in [
        "crop_width_min",
        "crop_width_max",
        "crop_height_min",
        "crop_height_max",
    ] {
        assert_eq!(wide[key], 1.0, "{key}");
    }
    let subject = &v["subjects"][0];
    assert_eq!(subject["id"], 1);
    assert_eq!(subject["source"], "stage");
    assert_eq!(subject["query"], "person");
    // The synthetic detector boxes every subject for every prompt, so the
    // person also answers the speaker query.
    assert_eq!(subject["aliases"], serde_json::json!(["speaker"]));
    assert_eq!(subject["state"], "tracking");
    assert_eq!(subject["bbox"].as_array().map(Vec::len), Some(4));
}

/// A real run reports a crop range for every subject shot. Whether a range
/// is wider than one size depends on how the tracker's scale search drifts
/// on the runner, so the widening itself is checked on scripted snapshots
/// ([`the_sampler_keeps_each_shots_narrowest_and_widest_crop`]).
#[test]
fn moving_subjects_report_the_range_of_their_crop_sizes() {
    let s = run(
        studio(),
        Path::new("studio.toml"),
        &options(2.0, None),
        &QuitSignal::new(),
    );
    assert!(s.ok, "{:?}", s.error);
    let subject_shots: Vec<&ShotSummary> =
        s.shots.iter().filter(|v| v.id != "stage/wide").collect();
    assert_eq!(subject_shots.len(), 2, "{:?}", s.shots);
    for v in &subject_shots {
        assert!(
            0.0 < v.crop_width_min && v.crop_width_min <= v.crop_width_max,
            "{v:?}"
        );
        assert!(
            0.0 < v.crop_height_min && v.crop_height_min <= v.crop_height_max,
            "{v:?}"
        );
        assert!(v.crop_width_max <= 1.0 && v.crop_height_max <= 1.0, "{v:?}");
    }
}

/// Every sampled snapshot widens a shot's range to take in its crop, and
/// the summary reports that range.
#[test]
fn the_sampler_keeps_each_shots_narrowest_and_widest_crop() {
    let mut snap = (*preparing_snapshot()).clone();
    let mut sampler = Sampler::default();
    for (w, h) in [(0.5, 0.4), (0.3, 0.6), (0.4, 0.5)] {
        snap.shots[0].crop = Rect::new(0.1, 0.1, w, h);
        sampler.record(&Arc::new(snap.clone()));
    }
    let id = snap.shots[0].id.0.clone();
    let range = sampler.crops[&id];
    assert_eq!((range.width, range.height), ([0.3, 0.5], [0.4, 0.6]));
    // A snapshot after shutdown is not sampled.
    snap.running = false;
    snap.shots[0].crop = Rect::new(0.0, 0.0, 1.0, 1.0);
    sampler.record(&Arc::new(snap));
    assert_eq!(sampler.crops[&id], range);
}

#[test]
fn the_detector_phase_waits_for_every_detector_and_gives_up_in_time() {
    let preparing = preparing_snapshot();
    let quit = QuitSignal::new();
    let mut ready = (*preparing).clone();
    ready.sources[0].discovery.preparing = false;
    let ready = Arc::new(ready);

    // Ready on the fourth look.
    let mut looks = 0;
    let mut sampler = Sampler::default();
    let next = || {
        looks += 1;
        if looks < 4 {
            preparing.clone()
        } else {
            ready.clone()
        }
    };
    assert_eq!(
        await_detectors(next, &mut sampler, Duration::from_secs(10), &quit),
        Ok(())
    );
    assert_eq!(looks, 4);
    assert!(sampler.last.is_some(), "the wait samples");

    // Never ready.
    let started = Instant::now();
    let error = await_detectors(
        || preparing.clone(),
        &mut Sampler::default(),
        Duration::from_millis(100),
        &quit,
    )
    .unwrap_err();
    assert_eq!(error, "the detector was still loading after 0.1 s");
    assert!(started.elapsed() < Duration::from_secs(5));

    // The engine died while the detector loaded.
    let mut dead = (*preparing).clone();
    dead.running = false;
    dead.fatal = Some("the engine thread panicked: boom".into());
    let error = await_detectors(
        || Arc::new(dead.clone()),
        &mut Sampler::default(),
        Duration::from_secs(10),
        &quit,
    )
    .unwrap_err();
    assert!(
        error.contains("stopped early") && error.contains("boom"),
        "{error}"
    );

    // Without discovery nothing prepares, so there is nothing to wait for.
    let mut none = (*preparing).clone();
    none.sources[0].discovery_enabled = false;
    none.sources[0].discovery.preparing = false;
    let none = Arc::new(none);
    assert_eq!(
        await_detectors(
            || none.clone(),
            &mut Sampler::default(),
            Duration::ZERO,
            &quit
        ),
        Ok(())
    );

    // A termination signal ends the wait.
    let signalled = QuitSignal::new();
    signalled.signal();
    let error = await_detectors(
        || preparing.clone(),
        &mut Sampler::default(),
        Duration::from_secs(10),
        &signalled,
    )
    .unwrap_err();
    assert_eq!(error, INTERRUPTED);
}

#[test]
fn the_detector_wait_covers_a_sidecars_startup_deadline() {
    let sidecar = |startup_timeout_s| {
        DetectorSettings::Sidecar(SidecarSettings {
            startup_timeout_s,
            ..SidecarSettings::new(["python3"])
        })
    };
    assert_eq!(detector_limit(&sidecar(60.0)), DETECTOR_TIMEOUT);
    assert!(detector_limit(&sidecar(600.0)) >= Duration::from_secs(600) + SIGNAL_TIMEOUT);
    assert_eq!(detector_limit(&studio().detector), DETECTOR_TIMEOUT);
    assert_eq!(detector_limit(&DetectorSettings::None), DETECTOR_TIMEOUT);
}

#[test]
fn rounding_keeps_the_requested_digits() {
    assert_eq!(round(1.23456, 2), 1.23);
    assert_eq!(round(-0.005, 2), -0.01);
    assert_eq!(round(7.0, 0), 7.0);
}

#[test]
fn the_sample_configs_load() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config");
    let demo = StudioConfig::load(&root.join("demo.toml")).unwrap();
    assert_eq!(demo.sources.len(), 1);
    assert_eq!(demo.detector, DetectorSettings::Synthetic { score: 0.9 });
    // Auto-take is opt-in: the demo only suggests.
    assert_eq!(demo.director.mode, DirectorMode::Suggest);
    assert_eq!(demo.discovery.rate_hz, 10.0);
    let file = StudioConfig::load(&root.join("file-source.example.toml")).unwrap();
    assert_eq!(file.queries.len(), 3);
    let queries = file.build_queries().unwrap();
    // The prompts without shot or role words go to the detector as typed.
    assert_eq!(
        queries[0].detector_phrase(),
        "a person speaking at a lectern"
    );
    assert_eq!(queries[1].detector_phrase(), "a person playing guitar");
    // "drummer wide": the role word is rewritten, the shot word picks Full.
    assert_eq!(queries[2].detector_phrase(), "a person playing drums");
    let sizes: Vec<ShotSize> = queries[2].presets.iter().map(|p| p.size).collect();
    assert_eq!(sizes, [ShotSize::Full]);
    let SourceConfig::File { path, .. } = &file.sources[0].input else {
        panic!("a file source");
    };
    assert!(path.is_absolute() && path.ends_with("media/rehearsal.mp4"));
    let sam = StudioConfig::load(&root.join("sam3-sidecar.example.toml")).unwrap();
    let DetectorSettings::Sidecar(sidecar) = &sam.detector else {
        panic!("a sidecar detector: {:?}", sam.detector);
    };
    // The venv, the server and the weights resolve against the config;
    // flags and numbers stay as written.
    let command: Vec<&str> = sidecar.command.iter().map(String::as_str).collect();
    let resolved =
        |i: usize, tail: &str| Path::new(command[i]).is_absolute() && command[i].ends_with(tail);
    assert!(resolved(0, "models/sam3/.venv/bin/python"), "{command:?}");
    assert!(resolved(1, "sidecars/sam3-mlx/server.py"), "{command:?}");
    assert!(resolved(5, "models/sam31-mlx"), "{command:?}");
    assert_eq!(
        [command[2], command[3], command[6], command[7]],
        ["--backend", "mlx", "--side", "672"]
    );
    let server = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sidecars/sam3-mlx/server.py");
    assert_eq!(
        Path::new(command[1]).canonicalize().unwrap(),
        server.canonicalize().unwrap(),
        "the example points at the real server"
    );
    assert_eq!(sidecar.score_threshold, 0.3);
    assert_eq!(
        sam.store_config().unwrap().min_score,
        0.3,
        "the floor follows"
    );
    assert_eq!(sam.discovery.max_result_age_s, 3.0);
    let queries = sam.build_queries().unwrap();
    let phrases: Vec<&str> = queries.iter().map(|q| q.detector_phrase()).collect();
    assert_eq!(
        phrases,
        [
            "a person speaking",
            "a person playing guitar",
            "a person playing drums"
        ]
    );
    // SAM sees actions: the speaker draws no notice, as the example says.
    assert!(
        queries[0].parse.warnings.is_empty(),
        "{:?}",
        queries[0].parse
    );
}

#[test]
fn a_termination_signal_ends_the_run_early_and_still_shuts_down() {
    let quit = QuitSignal::new();
    let signaller = quit.clone();
    let started = Instant::now();
    let waker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        signaller.signal()
    });
    let s = run(studio(), Path::new("x.toml"), &options(30.0, None), &quit);
    assert_eq!(waker.join().unwrap(), crate::signals::Signal::First);
    assert!(!s.ok);
    assert_eq!(s.error.as_deref(), Some(INTERRUPTED));
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "the run waited out its time: {:?}",
        started.elapsed()
    );
    assert!(s.threads_joined > 0, "the engine was shut down: {s:?}");
}

#[test]
fn no_picture_says_what_keeps_each_source_offline() {
    let mut snap = (*first_snapshot(&studio())).clone();
    assert_eq!(no_picture(&snap), "no source delivered a picture in time");
    snap.sources[0].error = Some("cannot open source: cannot open later.mkv".into());
    assert_eq!(
        no_picture(&snap),
        "no source delivered a picture in time; \
         source stage: cannot open source: cannot open later.mkv"
    );
}

#[test]
fn never_delivered_names_each_source_that_stayed_off_the_air() {
    let mut snap = (*first_snapshot(&studio())).clone();
    assert_eq!(
        never_delivered(&snap).as_deref(),
        Some("source stage never delivered a picture")
    );
    let mut later = snap.sources[0].clone();
    later.id = ac_core::SourceId("later".into());
    later.error = Some("cannot open source: cannot open later.mkv".into());
    snap.sources.push(later);
    snap.sources[0].frames = 1;
    assert_eq!(
        never_delivered(&snap).as_deref(),
        Some("source later never delivered a picture: cannot open source: cannot open later.mkv")
    );
    snap.sources[0].frames = 0;
    assert_eq!(
        never_delivered(&snap).as_deref(),
        Some(
            "source stage never delivered a picture; \
             source later never delivered a picture: cannot open source: cannot open later.mkv"
        )
    );
    for s in &mut snap.sources {
        s.frames = 1;
    }
    assert_eq!(never_delivered(&snap), None, "every source delivered");
}

/// A run with one of two sources missing runs the other, but nobody would
/// notice the missing one, so the run fails, saying which source never
/// delivered and why, and its summary shows that source offline.
#[test]
fn a_run_with_a_source_that_never_delivers_fails_and_says_why() {
    let mut config = studio();
    // The synthetic detector needs every source synthetic.
    config.detector = DetectorSettings::None;
    config.sources.push(ac_engine::SourceEntry {
        ignore: Vec::new(),
        id: "later".into(),
        name: None,
        input: SourceConfig::File {
            path: temp_path("missing.mkv"),
            loop_playback: false,
            max_width: None,
            audio: false,
            start_s: None,
            duration_s: None,
        },
    });
    let s = run(
        config,
        Path::new("x.toml"),
        &options(0.5, None),
        &QuitSignal::new(),
    );
    assert!(!s.ok);
    let error = s.error.unwrap();
    assert!(
        error.starts_with("source later never delivered a picture: ")
            && error.contains("missing.mkv"),
        "{error}"
    );
    let later = &s.sources[1];
    assert!(
        matches!(later.state.as_str(), "offline" | "reconnecting"),
        "{}",
        later.state
    );
    let why = later.error.as_deref().unwrap_or_default();
    assert!(why.contains("missing.mkv"), "{why}");
    assert_eq!(later.frames, 0);
    let stage = &s.sources[0];
    assert_eq!(
        (stage.state.as_str(), stage.error.as_deref()),
        ("running", None)
    );
    assert!(stage.frames > 0);
    assert_eq!(
        s.program.last.as_deref(),
        Some("stage/wide"),
        "the stage ran"
    );
}
