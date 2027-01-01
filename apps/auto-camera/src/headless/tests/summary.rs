//! The summary of snapshots made by hand or by a core that never ticked:
//! what it says about a detector still preparing, about why subjects
//! were retired, about shots that look the same, about action roles on
//! each kind of detector, and about the stream and the program loudness
//! of an output.

use super::*;

/// The JSON summary of a run whose last and final snapshot is `snap`,
/// ended by `error`.
fn summary_of(snap: &EngineSnapshot, error: Option<&str>) -> serde_json::Value {
    let s = summarize(
        Path::new("x.toml"),
        &options(1.0, None),
        Instant::now(),
        error.map(str::to_owned),
        Totals {
            ticks: 0,
            threads_joined: 0,
            trace: None,
            detections: None,
        },
        Some(snap),
        Some(snap),
        &Sampler::default(),
    );
    serde_json::to_value(&s).unwrap()
}

#[test]
fn a_source_says_why_its_subjects_were_retired() {
    let mut snap = (*preparing_snapshot()).clone();
    let vision = &mut snap.sources[0].vision;
    (vision.created, vision.retired) = (12, 10);
    vision.retired_by.evicted = 3;
    vision.retired_by.displaced = 2;
    vision.retired_by.unconfirmed = 1;
    vision.retired_by.ignored = 4;
    let v = summary_of(&snap, None);
    let source = &v["sources"][0];
    assert_eq!(source["subjects_created"], 12);
    assert_eq!(source["subjects_retired"], 10);
    let reasons = serde_json::json!({
        "expired": 0,
        "evicted": 3,
        "displaced": 2,
        "unconfirmed": 1,
        "hidden_overflow": 0,
        "query_removed": 0,
        "ignored": 4,
    });
    assert_eq!(source["subjects_retired_by"], reasons);
}

#[test]
fn a_source_lists_the_areas_it_ignores_and_a_query_what_lay_in_them() {
    let mut snap = (*preparing_snapshot()).clone();
    let v = summary_of(&snap, None);
    assert_eq!(v["sources"][0]["ignore"], serde_json::json!([]));
    snap.sources[0].ignore = vec![
        ac_core::Rect::new(0.0, 0.7, 1.0, 0.3),
        ac_core::Rect::new(1.0 / 3.0, 0.0, 0.123_456, 0.25),
    ];
    snap.queries[0].matches = vec![ac_engine::MatchView {
        source: snap.sources[0].id.clone(),
        seq: 41,
        pts: Duration::from_millis(1_367),
        count: 3,
        best: Some(0.874),
        kept: 2,
        floor: 0.35,
        ignored: 5,
    }];
    let v = summary_of(&snap, None);
    // Four decimals, as every box in the summary.
    assert_eq!(
        v["sources"][0]["ignore"],
        serde_json::json!([[0.0, 0.7, 1.0, 0.3], [0.3333, 0.0, 0.1235, 0.25]])
    );
    let found = serde_json::json!({
        "source": "stage",
        "count": 3,
        "kept": 2,
        "ignored": 5,
        "floor": 0.35,
        "best": 0.87,
        "seq": 41,
        "pts_seconds": 1.367,
    });
    assert_eq!(v["queries"][0]["matches"], serde_json::json!([found]));
}

#[test]
fn a_run_that_ends_while_the_detector_loads_says_so() {
    let mut snap = (*preparing_snapshot()).clone();
    let summary = |snap: &EngineSnapshot| summary_of(snap, Some("stopped"));
    let v = summary(&snap);
    assert_eq!(v["sources"][0]["discovery_preparing"], true);
    assert!(v["sources"][0]["detector_ready_s"].is_null());
    assert_eq!(v["sources"][0]["discovery_requests"], 0);
    // Unsampled shots report their crop as the whole range.
    assert_eq!(v["shots"][0]["crop_width_min"], 1.0);

    let d = &mut snap.sources[0].discovery;
    d.preparing = false;
    d.ready_after = Some(Duration::from_millis(152_500));
    let v = summary(&snap);
    assert_eq!(v["sources"][0]["discovery_preparing"], false);
    assert_eq!(v["sources"][0]["detector_ready_s"], 152.5);
}

#[test]
fn the_output_reports_the_program_loudness() {
    let summary = |snap: &EngineSnapshot| {
        let s = summarize(
            Path::new("x.toml"),
            &options(1.0, Some(PathBuf::from("show.mp4"))),
            Instant::now(),
            None,
            Totals {
                ticks: 0,
                threads_joined: 0,
                trace: None,
                detections: None,
            },
            Some(snap),
            Some(snap),
            &Sampler::default(),
        );
        serde_json::to_value(&s).unwrap()
    };
    let mut snap = (*preparing_snapshot()).clone();
    // An output without program audio has no meter.
    let v = summary(&snap);
    assert!(v["output"].is_object() && v["output"]["loudness"].is_null());
    snap.output.loudness = Some(ac_audio::LoudnessReading {
        momentary: Some(-22.96),
        short_term: Some(-23.04),
        integrated: Some(-23.012),
        sample_peak: Some(-9.0309),
        true_peak: Some(-6.08),
        measured: Duration::from_millis(61_234),
    });
    let v = summary(&snap);
    let l = &v["output"]["loudness"];
    assert_eq!(l["integrated_lufs"], -23.0);
    assert_eq!(l["momentary_lufs"], -23.0);
    assert_eq!(l["short_term_lufs"], -23.0);
    assert_eq!(l["sample_peak_dbfs"], -9.0);
    assert_eq!(l["true_peak_dbtp"], -6.1);
    assert_eq!(l["seconds"], 61.23);
    // Digital silence: no reading anywhere, as null rather than -inf.
    snap.output.loudness = Some(ac_audio::LoudnessReading {
        measured: Duration::from_secs(2),
        ..Default::default()
    });
    let v = summary(&snap);
    let l = &v["output"]["loudness"];
    for key in [
        "integrated_lufs",
        "momentary_lufs",
        "short_term_lufs",
        "sample_peak_dbfs",
        "true_peak_dbtp",
    ] {
        assert!(l[key].is_null(), "{key}: {l}");
    }
    assert_eq!(l["seconds"], 2.0);
}

#[test]
fn the_notes_name_an_action_role_only_when_the_detector_cannot_see_actions() {
    let sidecar = DetectorSettings::Sidecar(SidecarSettings::new(["sidecar"]));
    let synthetic = DetectorSettings::Synthetic { score: 0.9 };
    for (detector, notes) in [(sidecar, 0), (synthetic, 1)] {
        let mut config = studio();
        config.detector = detector;
        config
            .queries
            .push(QuerySettings::new("Speaker", "speaker upper body"));
        let v = summary_of(&first_snapshot(&config), None);
        let speaker = &v["queries"][1];
        assert_eq!(speaker["detector_phrase"], "a person speaking");
        assert_eq!(
            speaker["notes"].as_array().unwrap().len(),
            notes,
            "{speaker}"
        );
    }
}

#[test]
fn shots_name_the_shot_they_look_the_same_as() {
    let mut snap = (*preparing_snapshot()).clone();
    let wide = snap.shots[0].clone();
    let medium = ShotView {
        id: ShotId("stage/1/medium".into()),
        limited_by_zoom: true,
        ..wide.clone()
    };
    let medium_close = ShotView {
        id: ShotId("stage/1/medium_close".into()),
        limited_by_zoom: true,
        same_picture_as: Some(medium.id.clone()),
        ..wide
    };
    snap.shots.extend([medium, medium_close]);
    let v = summary_of(&snap, None);
    let shots = v["shots"].as_array().unwrap();
    assert_eq!(shots.len(), 3);
    assert!(shots[0]["same_picture_as"].is_null());
    assert!(shots[1]["same_picture_as"].is_null());
    assert_eq!(shots[1]["limited_by_zoom"], true);
    assert_eq!(shots[2]["same_picture_as"], "stage/1/medium");
    assert_eq!(shots[2]["limited_by_zoom"], true);
}

/// The output of a session that records and streams, in `state`, with
/// the stream's health `stream` (`None`: the session only records).
fn streaming(state: OutputState, stream: Option<ac_output::StreamHealth>) -> OutputView {
    let stats = ac_output::EncoderStats {
        encoder: ac_output::EncoderChoice::Libx264,
        frames_in: 30,
        frames_dropped: 0,
        frames_repeated: 0,
        frames_written: 30,
        audio_samples_in: 0,
        audio_samples_dropped: 0,
        audio_silence_samples: 0,
        audio_samples_written: 0,
        audio_connected: false,
        ffmpeg_alive: state == OutputState::Running,
        exit_code: None,
        last_error: None,
        error_burst: Vec::new(),
        recording_end: None,
        errors_final: false,
        progress: Default::default(),
        stream,
    };
    OutputView {
        state,
        record_path: Some(PathBuf::from("/rec/program.mp4")),
        stats: Some(stats),
        ..OutputView::default()
    }
}

#[test]
fn a_finish_that_had_to_stop_ffmpeg_is_in_the_summary_of_a_run_that_is_ok() {
    let note = "The recording is complete. ffmpeg did not finish within 8 s and was killed.";
    let summary = |finish_note: Option<&str>| {
        let mut snap = (*preparing_snapshot()).clone();
        snap.output = OutputView {
            finish_note: finish_note.map(str::to_owned),
            ..streaming(OutputState::Finished, None)
        };
        let sampler = Sampler::default();
        let s = summarize(
            Path::new("x.toml"),
            &options(1.0, Some("/rec/program.mp4".into())),
            Instant::now(),
            None,
            Totals {
                ticks: 0,
                threads_joined: 0,
                trace: None,
                detections: None,
            },
            sampler.last.as_deref(),
            Some(&snap),
            &sampler,
        );
        serde_json::to_value(&s).unwrap()
    };
    let v = summary(None);
    assert_eq!(v["ok"], true);
    assert!(v["output"]["finish_note"].is_null());
    let v = summary(Some(note));
    assert_eq!(v["ok"], true);
    assert_eq!(v["output"]["state"], "finished");
    assert_eq!(v["output"]["finish_note"], note);
}

#[test]
fn every_file_of_the_recording_is_in_the_summary_with_how_it_ended() {
    use ac_engine::{PartEnd, RecordingPart};
    use ac_output::RecordingEnd as End;
    let file = |n: usize, end: &PartEnd| RecordingPart {
        path: format!("/rec/program-{n}.mp4").into(),
        end: end.clone(),
        lost: None,
    };
    let summary_of = |parts: Vec<RecordingPart>| {
        let mut snap = (*preparing_snapshot()).clone();
        snap.output = OutputView {
            recordings: parts.into(),
            ..streaming(OutputState::Finished, None)
        };
        let sampler = Sampler::default();
        let s = summarize(
            Path::new("x.toml"),
            &options(1.0, Some("/rec/program.mp4".into())),
            Instant::now(),
            None,
            Totals {
                ticks: 0,
                threads_joined: 0,
                trace: None,
                detections: None,
            },
            sampler.last.as_deref(),
            Some(&snap),
            &sampler,
        );
        serde_json::to_value(&s).unwrap()["output"]["recordings"].clone()
    };
    let summary = |ends: &[PartEnd]| {
        let parts = ends.iter().enumerate().map(|(n, end)| file(n, end));
        summary_of(parts.collect())
    };
    // A run that recorded nothing lists nothing.
    assert_eq!(summary(&[]), serde_json::json!([]));
    // A run whose output was started again: the file the encoder left
    // when it died, and the one the run's own stop finished.
    let v = summary(&[
        PartEnd::Interrupted(Some(End::Cut)),
        PartEnd::Stopped(Some(End::Complete)),
    ]);
    assert_eq!(
        v,
        serde_json::json!([
            {
                "path": "/rec/program-0.mp4",
                "end": "cut",
                "interrupted": true,
                "words": "stops where the output stopped unexpectedly: its last moments may be missing",
            },
            {
                "path": "/rec/program-1.mp4",
                "end": "complete",
                "interrupted": false,
                "words": "complete",
            },
        ])
    );
    // Every end has its word, whoever ended the session.
    let full = || End::GivenUp("the disk is full".into());
    let gone = || End::Unknown("the file is no longer there".into());
    let v = summary(&[
        PartEnd::Open,
        PartEnd::Checking,
        PartEnd::Interrupted(Some(End::Complete)),
        PartEnd::Stopped(Some(End::Cut)),
        PartEnd::Stopped(Some(full())),
        PartEnd::Interrupted(Some(full())),
        PartEnd::Stopped(Some(gone())),
        PartEnd::Interrupted(None),
        PartEnd::Stopped(None),
        PartEnd::Stopped(Some(End::Empty)),
        PartEnd::Interrupted(Some(End::NeverBegun("the disk is full".into()))),
    ]);
    let read = |key: &str| -> Vec<serde_json::Value> {
        let files = v.as_array().unwrap();
        files.iter().map(|file| file[key].clone()).collect()
    };
    assert_eq!(
        read("end"),
        [
            "unchecked",
            "unchecked",
            "complete",
            "cut",
            "given_up",
            "given_up",
            "unchecked",
            "unchecked",
            "unchecked",
            "empty",
            "empty",
        ]
    );
    // The last two left no file, and so stop nowhere.
    assert_eq!(
        read("interrupted"),
        [
            false, true, true, false, false, true, false, true, false, false, false
        ]
    );
    // Nor do they name one: every other part names its own.
    let paths = read("path");
    for (n, path) in paths.iter().enumerate().take(9) {
        assert_eq!(*path, format!("/rec/program-{n}.mp4"));
    }
    assert_eq!(
        paths[9..],
        [serde_json::Value::Null, serde_json::Value::Null]
    );
    assert_eq!(read("words")[9], "nothing was recorded");
    assert_eq!(read("words")[10], "nothing was recorded (the disk is full)");
    assert_eq!(
        read("words")[4],
        "could not be finished (the disk is full): its end may be missing"
    );
    assert_eq!(
        read("words")[5],
        "stopped during the show (the disk is full)"
    );
    // A recording that stopped in mid-show is given up from then on,
    // whatever became of its session, and does not stop where the
    // output did.
    let lost = |end: PartEnd| RecordingPart {
        lost: Some("the disk is full".into()),
        ..file(0, &end)
    };
    let v = summary_of(vec![
        lost(PartEnd::Stopped(Some(full()))),
        lost(PartEnd::Interrupted(Some(full()))),
        lost(PartEnd::Interrupted(None)),
        lost(PartEnd::Open),
    ]);
    for file in v.as_array().unwrap() {
        assert_eq!(
            *file,
            serde_json::json!({
                "path": "/rec/program-0.mp4",
                "end": "given_up",
                "interrupted": false,
                "words": "stopped during the show (the disk is full)",
            })
        );
    }
    // One whose file then proved to hold nothing is empty, not given
    // up: there is no file to look at.
    let never = || End::NeverBegun("no space left".into());
    let v = summary_of(vec![
        lost(PartEnd::Interrupted(Some(never()))),
        lost(PartEnd::Stopped(Some(never()))),
        lost(PartEnd::Stopped(Some(End::Empty))),
    ]);
    let words = [
        "nothing was recorded (no space left)",
        "nothing was recorded (no space left)",
        "nothing was recorded (the disk is full)",
    ];
    for (file, words) in v.as_array().unwrap().iter().zip(words) {
        assert_eq!(
            *file,
            serde_json::json!({
                "path": null,
                "end": "empty",
                "interrupted": false,
                "words": words,
            })
        );
    }
}

#[test]
fn the_stream_reads_as_the_running_output_saw_it_with_the_sessions_counts() {
    use ac_output::{StreamHealth, StreamState};
    let health = |state, outages, reconnects, bitrate_kbps| StreamHealth {
        state,
        stalled: false,
        outages,
        reconnects,
        bitrate_kbps,
    };
    let with = |output: OutputView| {
        let mut snap = (*preparing_snapshot()).clone();
        snap.output = output;
        Arc::new(snap)
    };
    let summary = |sampler: &Sampler, fin: &EngineSnapshot| {
        let s = summarize(
            Path::new("x.toml"),
            &options(1.0, Some("/rec/program.mp4".into())),
            Instant::now(),
            None,
            Totals {
                ticks: 0,
                threads_joined: 0,
                trace: None,
                detections: None,
            },
            sampler.last.as_deref(),
            Some(fin),
            sampler,
        );
        serde_json::to_value(&s).unwrap()["output"]["stream"].clone()
    };

    let mut sampler = Sampler::default();
    let retrying = health(StreamState::Reconnecting { attempt: 2 }, 1, 0, Some(0.0));
    sampler.record(&with(streaming(OutputState::Running, Some(retrying))));
    let fin = with(streaming(OutputState::Finished, Some(retrying)));
    let v = summary(&sampler, &fin);
    assert_eq!(v["state"], "reconnecting");
    assert_eq!(v["attempt"], 2);
    assert_eq!(v["bitrate_kbps"], 0.0);

    let up = health(StreamState::Connected, 1, 1, Some(812.04));
    sampler.record(&with(streaming(OutputState::Running, Some(up))));
    // Stopping, and then finished, the stream is down: not what it was.
    let down = health(StreamState::Down, 2, 1, Some(0.0));
    sampler.record(&with(streaming(OutputState::Stopping, Some(down))));
    let fin = with(streaming(OutputState::Finished, Some(down)));
    let v = summary(&sampler, &fin);
    assert_eq!(
        v,
        serde_json::json!({
            "state": "connected",
            "attempt": null,
            "stalled": false,
            // The outage after the last running sample counts.
            "outages": 2,
            "reconnects": 1,
            "bitrate_kbps": 812.0,
        })
    );

    // Without a running sample, the end is all there is.
    let v = summary(&Sampler::default(), &fin);
    assert_eq!((&v["state"], &v["outages"]), (&"down".into(), &2.into()));
    // A session that only records has no stream.
    let mut sampler = Sampler::default();
    sampler.record(&with(streaming(OutputState::Running, None)));
    let fin = with(streaming(OutputState::Finished, None));
    assert!(summary(&sampler, &fin).is_null());
}
