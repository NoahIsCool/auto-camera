//! The output's controls and statistics, drawn headless: what each part
//! holds, and that the statistics are announced exactly when there are
//! some.

use std::time::Duration;

use ac_audio::LoudnessReading;
use ac_core::SourceId;
use ac_engine::audio::AudioPacerStats;
use ac_engine::{AudioInputView, OutputRestart};
use ac_media::SourceState;
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::ui::fixtures::{
    FLOW_CLEAR, SIDE_NARROW, draw_at, encoder_stats, side, snapshot, widths,
};

/// The height of what `draw` puts into a window of its own, in points:
/// zero when it draws nothing.
fn height(draw: impl Fn(&mut Ui)) -> f32 {
    let mut drawn = 0.0;
    let ctx = egui::Context::default();
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        let top = ui.cursor().top();
        draw(ui);
        drawn = ui.cursor().top() - top;
    });
    drawn
}

/// A sound input that is the program's sound, running, with `error` as
/// the trouble it reports.
fn board(error: Option<&str>) -> AudioInputView {
    AudioInputView {
        id: SourceId("board".into()),
        name: "Soundboard".into(),
        state: SourceState::Running,
        error: error.map(str::to_owned),
        format: Some((48_000, 2)),
        pick: None,
        program: true,
        blocks: 100,
        dropped: 0,
        unusable: 0,
        unheard: false,
        correction_ppm: 0.0,
        drift_resets: 0,
        drift_steps: 0,
    }
}

/// Every state an output can be in, the one that waits for its own
/// restart included (its second field).
fn states() -> Vec<(OutputState, Option<OutputRestart>)> {
    let restart = OutputRestart {
        attempt: 1,
        error: "the encoder ended".into(),
        retry_in: Some(Duration::from_secs(2)),
    };
    vec![
        (OutputState::Idle, None),
        (OutputState::Starting, None),
        (OutputState::Running, None),
        (OutputState::Stopping, None),
        (OutputState::Finished, None),
        (OutputState::Failed("no space".into()), None),
        (OutputState::Failed("no space".into()), Some(restart)),
    ]
}

/// `base` with one more thing that the statistics show, for each such
/// thing, under a name for a failure's message.
fn one_more(base: &EngineSnapshot) -> Vec<(&'static str, EngineSnapshot)> {
    let with = |change: &dyn Fn(&mut EngineSnapshot)| {
        let mut snap = base.clone();
        change(&mut snap);
        snap
    };
    vec![
        (
            "encoder statistics",
            with(&|s| s.output.stats = Some(encoder_stats())),
        ),
        (
            "sound pacing",
            with(&|s| s.output.audio = Some(AudioPacerStats::default())),
        ),
        (
            "a sound input as program sound",
            with(&|s| s.audio_inputs = vec![board(None)]),
        ),
        (
            "a sound input that reports trouble",
            with(&|s| s.audio_inputs = vec![board(Some("a discontinuity"))]),
        ),
        (
            "muted program sound",
            with(&|s| (s.output.has_sound, s.output.muted) = (true, true)),
        ),
        (
            "a sound offset",
            with(&|s| (s.output.has_sound, s.output.audio_delay_ms) = (true, 120)),
        ),
        (
            "a loudness reading",
            with(&|s| s.output.loudness = Some(LoudnessReading::default())),
        ),
    ]
}

#[test]
fn the_statistics_are_announced_exactly_when_there_are_some() {
    let mut quiet = snapshot();
    quiet.audio_inputs.clear();
    quiet.output = OutputView::default();
    assert!(!has_statistics(&quiet), "{:?}", quiet.output);
    assert_eq!(height(|ui| statistics(ui, &quiet)), 0.0);
    let mut cases = 0;
    for (state, restart) in states() {
        let mut base = quiet.clone();
        (base.output.state, base.output.restart) = (state.clone(), restart.clone());
        let mut all = vec![("nothing more", base.clone())];
        all.extend(one_more(&base));
        for (what, snap) in all {
            let drawn = height(|ui| statistics(ui, &snap)) > 0.0;
            assert_eq!(
                has_statistics(&snap),
                drawn,
                "{state:?}, restart {restart:?}, with {what}"
            );
            // An output that nobody has started and that has nothing to
            // say of its sound is the only one with no statistics.
            let idle = matches!(
                state,
                OutputState::Idle | OutputState::Finished | OutputState::Failed(_)
            ) && restart.is_none();
            assert_eq!(
                drawn,
                !idle || what != "nothing more",
                "{state:?} with {what}"
            );
            cases += 1;
        }
    }
    assert_eq!(cases, 7 * 8);
    // Sound that is neither muted nor offset, and an input that is not
    // the program's, are nothing to say.
    let mut plain = quiet.clone();
    plain.output.has_sound = true;
    plain.audio_inputs = vec![AudioInputView {
        program: false,
        ..board(Some("a discontinuity"))
    }];
    assert!(!has_statistics(&plain));
    assert_eq!(height(|ui| statistics(ui, &plain)), 0.0);
    // A mute or an offset without program sound is not the studio's.
    let mut stray = quiet.clone();
    (stray.output.muted, stray.output.audio_delay_ms) = (true, 120);
    assert!(!has_statistics(&stray));
    assert_eq!(height(|ui| statistics(ui, &stray)), 0.0);
}

/// The two parts drawn one under the other, and what the controls asked
/// for.
struct Parts {
    /// The snapshot drawn.
    snap: EngineSnapshot,
    /// The controls' form.
    form: OutputForm,
    /// Asks before a live output is stopped.
    guard: CloseGuard,
    /// The commands asked for, oldest first.
    asked: Vec<EngineCommand>,
    /// Whether the controls' words were in sight on the newest frame.
    in_sight: bool,
}

/// A harness that draws the controls, a line, then the statistics.
fn parts(snap: EngineSnapshot, record: &str) -> Harness<'static, Parts> {
    let state = Parts {
        snap,
        form: OutputForm::new(None, Some(std::path::Path::new(record))),
        guard: CloseGuard::default(),
        asked: Vec::new(),
        in_sight: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(360.0, 700.0))
        .build_ui_state(
            |ui, p: &mut Parts| {
                let (asked, in_sight) = controls(ui, &p.snap, &mut p.form, &mut p.guard);
                p.asked.extend(asked);
                p.in_sight = in_sight;
                ui.label("between the parts");
                statistics(ui, &p.snap);
            },
            state,
        );
    h.run();
    h
}

/// A snapshot whose output records, with the encoder's numbers.
fn recording() -> EngineSnapshot {
    let mut snap = snapshot();
    snap.output.state = OutputState::Running;
    snap.output.record_path = Some("/shows/show.mp4".into());
    snap.output.frames_pushed = 300;
    snap.output.stats = Some(encoder_stats());
    snap
}

#[test]
fn the_controls_hold_what_starts_and_ends_a_show_and_the_statistics_the_rest() {
    let h = parts(recording(), "/shows/show.mp4");
    let line = h.get_by_label("between the parts").rect().top();
    // Above the line: the destinations, Stop and the state.
    for label in ["Stream", "Record", "Stop", "running"] {
        let at = h.get_by_label(label).rect();
        assert!(at.bottom() <= line, "{label} at {at:?}, the line at {line}");
    }
    assert!(h.query_by_label("Start").is_none());
    // Under it: where the output goes and its numbers.
    for label in ["/shows/show.mp4", "300 frames pushed", "encoder libx264"] {
        let at = h.get_by_label(label).rect();
        assert!(at.top() >= line, "{label} at {at:?}, the line at {line}");
    }
    assert!(h.state().in_sight && h.state().asked.is_empty());
}

#[test]
fn the_statistics_say_how_the_stream_stands_and_what_the_sound_input_reports() {
    let mut snap = recording();
    snap.output.rtmp_url = Some("rtmp://ingest.example/live".into());
    let stats = snap.output.stats.as_mut().expect("the encoder's numbers");
    stats.stream = Some(ac_output::StreamHealth {
        state: ac_output::StreamState::Connected,
        stalled: false,
        outages: 0,
        reconnects: 0,
        bitrate_kbps: Some(3980.0),
    });
    snap.audio_inputs = vec![board(Some("a discontinuity of its clock"))];
    let (stream, _) = stream_status(&snap.output).expect("a stream that is live");
    let h = parts(snap.clone(), "/shows/show.mp4");
    let line = h.get_by_label("between the parts").rect().top();
    for said in [
        stream.as_str(),
        "Soundboard drift correction 0.0 ppm",
        "a discontinuity of its clock",
    ] {
        let at = h.get_by_label(said).rect();
        assert!(at.top() >= line, "{said} at {at:?}, the line at {line}");
    }
    // An output that is over says no more of its stream, and still
    // where it went and what the encoder counted.
    snap.output.state = OutputState::Finished;
    let h = parts(snap, "/shows/show.mp4");
    let line = h.get_by_label("between the parts").rect().top();
    assert!(h.query_by_label(&stream).is_none());
    for said in [
        "rtmp://ingest.example/live + /shows/show.mp4",
        "encoder libx264",
    ] {
        let at = h.get_by_label(said).rect();
        assert!(at.top() >= line, "{said} at {at:?}, the line at {line}");
    }
}

#[test]
fn the_destinations_and_stop_are_open_only_while_they_have_something_to_do() {
    for (state, restart) in states() {
        let mut snap = snapshot();
        (snap.output.state, snap.output.restart) = (state.clone(), restart.clone());
        let h = parts(snap, "/shows/show.mp4");
        let case = format!("{state:?}, restart {restart:?}");
        // The output is the operator's to start while no session of it
        // is going: then the fields take their typing and Start is
        // there. Else the fields are shut and Stop is there.
        let theirs = restart.is_none()
            && matches!(
                state,
                OutputState::Idle | OutputState::Finished | OutputState::Failed(_)
            );
        for role in [Role::PasswordInput, Role::TextInput] {
            let field = h.get_by_role(role);
            assert_eq!(field.accesskit_node().is_disabled(), !theirs, "{case}");
        }
        assert_eq!(h.query_by_label("Start").is_some(), theirs, "{case}");
        let Some(stop) = h.query_by_label("Stop") else {
            assert!(theirs, "{case}");
            continue;
        };
        assert!(!theirs, "{case}");
        // Stop can be pressed while there is something to stop: an
        // output that runs, or one that waits to be started again. One
        // that starts or stops is on its way already.
        let to_stop = state == OutputState::Running || restart.is_some();
        assert_eq!(!stop.accesskit_node().is_disabled(), to_stop, "{case}");
    }
}

#[test]
fn what_an_output_left_is_with_the_controls() {
    use ac_engine::{PartEnd, RecordingPart};
    use ac_output::RecordingEnd;
    let mut snap = recording();
    snap.output.state = OutputState::Failed("no space left on the device".into());
    snap.output.finish_note = Some("The recording had stopped during the show.".into());
    snap.output.recordings = vec![RecordingPart {
        path: "/shows/show-2.mp4".into(),
        end: PartEnd::Interrupted(Some(RecordingEnd::Cut)),
        lost: None,
    }]
    .into();
    let h = parts(snap, "/shows/show.mp4");
    let line = h.get_by_label("between the parts").rect().top();
    for words in ["no space left", "had stopped during the show", "show-2.mp4"] {
        let at = h.get_by_label_contains(words).rect();
        assert!(at.bottom() <= line, "{words} at {at:?}, the line at {line}");
    }
    // The output is the operator's to start again.
    assert!(h.query_by_label("Start").is_some() && h.query_by_label("Stop").is_none());
}

#[test]
fn start_asks_for_the_destinations_typed_and_stop_asks_the_guard() {
    let mut idle = snapshot();
    idle.output = OutputView::default();
    let mut h = parts(idle, "/shows/show.mp4");
    h.get_by_label("Start").click();
    h.run();
    let asked = std::mem::take(&mut h.state_mut().asked);
    // What the fields show, and so no stream for the empty one: never
    // the studio's own address, which `None` would ask for.
    assert!(
        matches!(
            asked.as_slice(),
            [EngineCommand::StartOutput { rtmp_url: Some(url), record_path: Some(path) }]
                if url.is_empty() && path == std::path::Path::new("/shows/show.mp4")
        ),
        "{asked:?}"
    );
    // Stop on a live output is a question first, and no command.
    h.state_mut().snap = recording();
    h.run();
    h.get_by_label("Stop").click();
    h.run();
    assert!(h.state().asked.is_empty(), "{:?}", h.state().asked);
    assert!(h.state().guard.question().is_some());
}

#[test]
fn start_is_off_with_its_reason_while_no_destination_is_typed() {
    let mut idle = snapshot();
    idle.output = OutputView::default();
    let mut h = parts(idle, "");
    let start = h.get_by_label("Start");
    assert!(start.accesskit_node().is_disabled());
    start.click();
    h.run();
    assert!(h.state().asked.is_empty(), "{:?}", h.state().asked);
    // The reason is there for a pointer that rests on the button.
    assert!(h.query_by_label_contains("give an RTMP URL").is_none());
    h.get_by_label("Start").hover();
    h.run();
    assert!(h.query_by_label_contains("give an RTMP URL").is_some());
}

/// What ffmpeg can say of an output that failed: longer than a line of
/// the side panel.
const LONG_REASON: &str = "ffmpeg ended: Connection to tcp://ingest.example:1935 failed: \
                           Connection refused, four times in a row, and the output gave up";

#[test]
fn at_no_width_do_the_controls_take_more_than_their_card() {
    // An output that failed for a long reason and left a note and files
    // with long paths.
    let mut snap = snapshot();
    snap.output.state = OutputState::Failed(LONG_REASON.into());
    snap.output.finish_note =
        Some("The recording is whole, although ffmpeg ended badly after it was closed.".into());
    snap.output.recordings = (1..=2)
        .map(|n| ac_engine::RecordingPart {
            path: std::path::Path::new("/Volumes/Shows of the year/The second guitarist")
                .join(format!("a-recording-with-a-long-name-part-{n}.mp4")),
            end: ac_engine::PartEnd::Interrupted(Some(ac_output::RecordingEnd::Cut)),
            lost: None,
        })
        .collect();
    let state = (snap, OutputForm::new(None, None), CloseGuard::default());
    let mut h = side(state, "Output", SIDE_NARROW, |ui, (snap, form, guard)| {
        let _ = controls(ui, snap, form, guard);
    });
    assert!(h.query_by_label("Start").is_some());
    let state = output_status(&h.state().state.0.output);
    for width in widths(420.0) {
        draw_at(&mut h, width);
        // The state reads on beside the button, clear of the card's edge.
        let inner = h.state().inner;
        let at = h.get_by_label(&state).rect();
        assert!(at.right() <= inner.max - FLOW_CLEAR, "{at:?} at {width}");
        // The fields fill the card: each ends at its right edge.
        for role in [Role::PasswordInput, Role::TextInput] {
            let field = h.get_by_role(role).rect();
            assert!(
                (field.right() - inner.max).abs() < 0.01,
                "{field:?} at {width}"
            );
        }
    }
}

#[test]
fn at_no_width_do_the_statistics_take_more_than_their_card() {
    // All that the statistics can say at once.
    let mut snap = recording();
    snap.output.rtmp_url = Some("rtmp://ingest.example/live/a-very-long-stream-name".into());
    snap.output.audio = Some(AudioPacerStats::default());
    snap.audio_inputs = vec![board(Some("a discontinuity of the soundboard's clock"))];
    (snap.output.has_sound, snap.output.muted) = (true, true);
    snap.output.audio_delay_ms = 120;
    snap.output.loudness = Some(LoudnessReading::default());
    assert!(has_statistics(&snap));
    let mut h = side(snap, STATISTICS, SIDE_NARROW, |ui, snap| {
        statistics(ui, snap)
    });
    assert!(h.query_by_label_contains("frames pushed").is_some());
    for width in widths(420.0) {
        draw_at(&mut h, width);
    }
}
