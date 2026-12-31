//! When a shutdown leaves a farewell, what it says for each way an output
//! can end, when it keeps the window, its lines for stderr, and how its
//! card is drawn. What the frames showed is the witness's test
//! (`witness::tests`), and that a window stays up on the card is the
//! shell's (`shell::tests::farewell`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ac_engine::snapshot::OutputRestart;
use ac_engine::{OutputView, PartEnd};
use ac_output::RecordingEnd;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::witness::READ_AFTER;
use super::*;
use crate::ui::fixtures::snapshot;

/// The `n`th file of a show, ended as `end`: `show.mp4`, `show-2.mp4`.
fn part(n: usize, end: PartEnd) -> RecordingPart {
    let name = match n {
        1 => "show.mp4".to_owned(),
        n => format!("show-{n}.mp4"),
    };
    RecordingPart {
        path: PathBuf::from("/Volumes/Shows").join(name),
        end,
        lost: None,
    }
}

/// The end of a file that a Stop or a shutdown finished.
fn whole() -> PartEnd {
    PartEnd::Stopped(Some(RecordingEnd::Complete))
}

/// The end of a file whose encoder was killed.
fn cut() -> PartEnd {
    PartEnd::Interrupted(Some(RecordingEnd::Cut))
}

/// An output in `state` whose show is in `parts`.
fn output(state: OutputState, parts: &[RecordingPart]) -> OutputView {
    OutputView {
        state,
        recordings: parts.into(),
        ..OutputView::default()
    }
}

/// The snapshot of a running engine whose output is `out`.
fn engine(out: &OutputView) -> EngineSnapshot {
    let mut snap = snapshot();
    assert!(snap.running, "the fixture's engine runs");
    snap.output = out.clone();
    snap
}

/// The final snapshot of an engine that stopped in order and left its
/// output as `out`.
fn stopped(out: &OutputView) -> EngineSnapshot {
    let mut snap = engine(out);
    snap.running = false;
    snap
}

/// The snapshot of a running engine whose output is in `state`, with a
/// restart under way when `restart`.
fn in_state(state: OutputState, restart: bool) -> EngineSnapshot {
    let mut snap = engine(&output(state, &[]));
    snap.output.restart = restart.then(|| OutputRestart {
        attempt: 1,
        error: "ffmpeg was killed or crashed".into(),
        retry_in: Some(Duration::from_secs(1)),
    });
    snap
}

/// The snapshot of a running engine whose output runs.
fn on_air() -> EngineSnapshot {
    in_state(OutputState::Running, false)
}

/// A witness whose frames drew `snap` for `secs` seconds, ten a second,
/// with the Output card's words `in_sight` or not.
fn drawn(snap: &EngineSnapshot, secs: u64, in_sight: bool) -> Witness {
    let began = Instant::now();
    let mut witness = Witness::default();
    for tenth in 0..=secs * 10 {
        let at = began + Duration::from_millis(100 * tenth);
        witness.frame(snap, at, in_sight);
    }
    witness
}

/// A witness whose frames showed `snap` for `secs` seconds.
fn shown(snap: &EngineSnapshot, secs: u64) -> Witness {
    drawn(snap, secs, true)
}

/// The farewell of a show that was on air when its engine stopped in
/// order and left the output as `out`.
fn after(out: &OutputView) -> Farewell {
    let none = Witness::default();
    of(&on_air(), &stopped(out), None, &none).expect("a session was ended")
}

/// Why an engine did not stop, as the engine says it.
const HUNG: &str = "the engine did not stop within 30s and was left behind";

#[test]
fn nothing_is_said_of_an_output_that_had_no_session() {
    let idle = engine(&OutputView::default());
    assert_eq!(idle.output.state, OutputState::Idle);
    let none = Witness::default();
    // Whether or not a frame was ever drawn, and however the engine went.
    assert_eq!(of(&idle, &stopped(&idle.output), None, &none), None);
    assert_eq!(of(&idle, &idle, Some(HUNG), &none), None);
    assert_eq!(of(&idle, &stopped(&idle.output), Some(HUNG), &none), None);
}

#[test]
fn an_end_that_the_frames_showed_gets_no_farewell() {
    let out = output(OutputState::Failed("no space".into()), &[part(1, cut())]);
    let before = engine(&out);
    let read = shown(&before, READ_AFTER.as_secs());
    assert_eq!(of(&before, &stopped(&out), None, &read), None);
    // Nor when the engine then did not stop: the output had ended.
    assert_eq!(of(&before, &before, Some(HUNG), &read), None);
    // An engine that had died showed its last words as long.
    let dead = stopped(&out);
    let read = shown(&dead, 60);
    assert_eq!(
        of(&dead, &dead, Some("the engine thread panicked"), &read),
        None
    );
}

#[test]
fn an_end_that_the_frames_did_not_show_gets_one() {
    // The operator pressed Stop and closed the window at once: the
    // finish came before the shutdown did, and no frame showed it for
    // long.
    let out = output(OutputState::Failed("no space".into()), &[part(1, cut())]);
    let before = engine(&out);
    let expected = Some("Output failed: no space".to_owned());
    for witness in [
        Witness::default(),
        shown(&before, 0),
        shown(&before, READ_AFTER.as_secs() - 1),
        // What they read was the session, not its end.
        shown(&on_air(), 600),
        // The Output card was scrolled out of sight all the while.
        drawn(&before, 600, false),
    ] {
        let said = of(&before, &stopped(&out), None, &witness);
        assert_eq!(said.map(|said| said.status), expected, "{witness:?}");
    }
    // What the frames showed was another end: the file was still being
    // read then, and the shutdown closed it.
    let checking = output(out.state.clone(), &[part(1, PartEnd::Checking)]);
    let before = engine(&checking);
    let read = shown(&before, 60);
    let said = of(&before, &stopped(&out), None, &read).expect("the end changed");
    assert_eq!(said.files, [Line::file(&part(1, cut()))]);
    // A clean end that was not read is said too, and lets the window go.
    let clean = output(OutputState::Finished, &[part(1, whole())]);
    let said = of(&engine(&clean), &stopped(&clean), None, &Witness::default()).unwrap();
    assert_eq!(said.status, "Output finished");
    assert!(!said.keeps_the_window());
}

#[test]
fn a_shutdown_that_ended_a_session_leaves_one_whatever_was_read_before() {
    let after = output(OutputState::Finished, &[part(1, whole())]);
    // The frames showed this very end for a minute: the end of the show
    // before, which the new session's end reads like.
    let read = shown(&engine(&after), 60);
    assert!(read.has_read(&after));
    let failed = OutputState::Failed("ffmpeg was killed or crashed".into());
    let in_session = [
        in_state(OutputState::Starting, false),
        in_state(OutputState::Running, false),
        // The operator's Stop was still being carried out.
        in_state(OutputState::Stopping, false),
        // The output had stopped by itself and was to be started again.
        in_state(failed, true),
        in_state(OutputState::Starting, true),
    ];
    for before in &in_session {
        let state = &before.output.state;
        let said = of(before, &stopped(&after), None, &read);
        assert!(said.is_some(), "{state:?}");
    }
    // An engine that had stopped before had nothing under way, whatever
    // its last snapshot's state reads.
    let mut dead = in_state(OutputState::Running, false);
    dead.running = false;
    assert_eq!(of(&dead, &stopped(&after), None, &read), None);
}

#[test]
fn a_clean_end_names_its_file_and_lets_the_window_go() {
    let said = after(&output(OutputState::Finished, &[part(1, whole())]));
    assert_eq!(
        said,
        Farewell {
            status: "Output finished".into(),
            failed: false,
            note: None,
            listed: false,
            // The Output card would not list it; the farewell does.
            files: vec![Line::file(&part(1, whole()))],
            open: false,
        }
    );
    assert_eq!(said.files[0].text, "show.mp4: complete");
    assert!(!said.keeps_the_window());
    // A show that only streamed has no file to name.
    let streamed = after(&output(OutputState::Finished, &[]));
    assert_eq!(streamed.files, []);
    assert!(!streamed.keeps_the_window());
}

#[test]
fn an_output_that_did_not_finish_gives_its_reason_and_keeps_the_window() {
    let why = "the output had not finished 8 s after it was told to; the end of the recording \
               may be missing";
    let parts = [part(1, PartEnd::Stopped(None))];
    let said = after(&output(OutputState::Failed(why.into()), &parts));
    assert_eq!(said.status, format!("Output failed: {why}"));
    assert!(said.failed && said.keeps_the_window());
    assert_eq!(said.note, None);
    assert_eq!(said.files, [Line::file(&parts[0])]);
    // The reason alone is enough: a failed stream has no file.
    let streamed = after(&output(OutputState::Failed("refused".into()), &[]));
    assert!(streamed.failed && streamed.keeps_the_window());
    // A final snapshot whose output never ended is not a clean end.
    for state in [OutputState::Stopping, OutputState::Running] {
        let odd = after(&output(state.clone(), &[part(1, whole())]));
        assert!(odd.failed && odd.keeps_the_window(), "{state:?}");
    }
}

#[test]
fn a_note_of_the_finish_is_said_and_keeps_the_window() {
    let note = "The recording is complete. ffmpeg did not finish within 8 s and was killed.";
    let mut out = output(OutputState::Finished, &[part(1, whole())]);
    out.finish_note = Some(note.into());
    let said = after(&out);
    assert_eq!(said.status, "Output finished");
    assert_eq!(said.note.as_deref(), Some(note));
    assert!(!said.failed && !said.listed);
    assert!(said.keeps_the_window());
    // Nothing was recorded: the note says so, and no file is named.
    let never = PartEnd::Stopped(Some(RecordingEnd::NeverBegun("the disk is full".into())));
    let mut out = output(OutputState::Finished, &[part(1, never)]);
    out.finish_note = Some("Nothing was recorded: the disk is full.".into());
    let said = after(&out);
    assert_eq!(said.files, []);
    assert!(said.keeps_the_window());
}

#[test]
fn a_show_in_several_files_is_listed_as_the_output_card_lists_it() {
    // The output stopped by itself once and was started again; the quit
    // then ended the second file in order.
    let parts = [part(1, cut()), part(2, whole())];
    let said = after(&output(OutputState::Finished, &parts));
    assert_eq!(said.files, recordings::lines(&parts));
    let texts: Vec<&str> = said.files.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Recorded in 2 files, with a gap between them:",
            "show.mp4: stops where the output stopped unexpectedly: its last moments may be \
             missing",
            "show-2.mp4: complete",
        ]
    );
    assert!(said.listed && said.keeps_the_window());
    // Also when every file is whole: there are two to collect, and the
    // time between them is in neither.
    let ended_whole = PartEnd::Interrupted(Some(RecordingEnd::Complete));
    let parts = [part(1, ended_whole.clone()), part(2, whole())];
    let said = after(&output(OutputState::Finished, &parts));
    assert!(said.files.iter().all(|line| !line.doubtful));
    assert!(said.listed && said.keeps_the_window());
    // One file whose output had stopped by itself is listed by the card
    // too, and keeps the window although it reads as whole.
    let said = after(&output(OutputState::Finished, &[part(1, ended_whole)]));
    assert_eq!(said.files.len(), 1);
    assert!(said.listed && !said.failed && said.keeps_the_window());
}

#[test]
fn a_file_that_needs_a_look_keeps_the_window() {
    // Not read: the finish brought no reading of the file.
    let parts = [part(1, PartEnd::Stopped(None))];
    let said = after(&output(OutputState::Finished, &parts));
    assert_eq!(
        said.files[0].text,
        "show.mp4: could not be checked: play its end to see whether it is all there"
    );
    assert!(!said.failed && !said.listed && said.note.is_none());
    assert!(said.files[0].doubtful && said.keeps_the_window());
}

#[test]
fn an_engine_given_up_in_front_of_its_output_leaves_the_end_unknown() {
    let none = Witness::default();
    // The first file had ended before; the second was being written
    // when the engine was last heard of, and it still is.
    let parts = [part(1, cut()), part(2, PartEnd::Open)];
    let last = engine(&output(OutputState::Running, &parts));
    let said = of(&on_air(), &last, Some(HUNG), &none).expect("a session is under way");
    assert_eq!(said.status, format!("{UNKNOWN}: {HUNG}."));
    assert_eq!(said.note, Some(format!("{OPEN} {PLAY}")));
    assert_eq!(said.files, recordings::lines(&parts));
    assert_eq!(said.files[2].text, "show-2.mp4: being written");
    // Only quitting ends that output: nothing holds the window.
    assert!(said.failed && said.open && !said.keeps_the_window());
    // An output that is under way gets these words whatever else holds:
    // no frame's reading stands in for them, and no session need have
    // been under way before.
    let mut dead = last.clone();
    dead.running = false;
    let read = shown(&dead, 60);
    assert!(read.has_read(&last.output));
    let said = of(&dead, &last, Some(HUNG), &read).expect("a session is under way");
    assert!(said.open && said.status.starts_with(UNKNOWN));
    // So it is while the output is being finished, and while it waits
    // to be started again; and whatever the frames showed before.
    let read = shown(&last, 60);
    let failed = OutputState::Failed("ffmpeg was killed or crashed".into());
    for mut last in [
        in_state(OutputState::Stopping, false),
        in_state(OutputState::Starting, false),
        in_state(failed, true),
    ] {
        last.output.recordings = [part(1, PartEnd::Open)].into();
        let state = last.output.state.clone();
        let said = of(&last, &last, Some(HUNG), &read).expect("a session is under way");
        assert!(said.open && !said.keeps_the_window(), "{state:?}");
        assert!(said.status.starts_with(UNKNOWN), "{state:?}");
        assert_eq!(said.files, [Line::file(&part(1, PartEnd::Open))]);
    }
    // Without a file there is nothing to play, and no advice to.
    let stream = engine(&output(OutputState::Running, &[]));
    let said = of(&on_air(), &stream, Some(HUNG), &none).unwrap();
    assert_eq!((said.note.as_deref(), said.files.len()), (Some(OPEN), 0));
    assert!(said.open && !said.keeps_the_window());
}

#[test]
fn an_engine_given_up_behind_its_output_says_how_the_output_ended() {
    let none = Witness::default();
    // The engine finished its output, said so, and then hung on a later
    // step: it still reads as running, and the output's end is known.
    let parts = [part(1, cut()), part(2, whole())];
    let ended = output(OutputState::Finished, &parts);
    let said = of(&on_air(), &engine(&ended), Some(HUNG), &none).expect("a session was ended");
    assert_eq!(said, after(&ended));
    assert!(!said.open && said.keeps_the_window());
    // A clean end is a clean end, however the engine went on.
    let clean = output(OutputState::Finished, &[part(1, whole())]);
    let said = of(&on_air(), &engine(&clean), Some(HUNG), &none).unwrap();
    assert_eq!(said.status, "Output finished");
    assert!(!said.open && !said.keeps_the_window());
    // A thread that died said its last words: the output failed with
    // it, and no file was read.
    let gone = [part(1, PartEnd::Interrupted(None))];
    let dead = stopped(&output(
        OutputState::Failed("the engine stopped".into()),
        &gone,
    ));
    let said = of(&on_air(), &dead, Some("the engine thread panicked"), &none).unwrap();
    assert_eq!(said.status, "Output failed: the engine stopped");
    assert!(said.files[0].doubtful && !said.open && said.keeps_the_window());
}

#[test]
fn the_lines_for_stderr_give_the_state_the_note_and_each_file_with_its_folder() {
    let parts = [part(1, cut()), part(2, whole())];
    let mut out = output(OutputState::Finished, &parts);
    out.finish_note = Some("The last file of the recording is complete.".into());
    assert_eq!(
        after(&out).lines(),
        [
            "Output finished",
            "The last file of the recording is complete.",
            "Recorded in 2 files, with a gap between them:",
            "show.mp4: stops where the output stopped unexpectedly: its last moments may be \
             missing (in /Volumes/Shows)",
            "show-2.mp4: complete (in /Volumes/Shows)",
        ]
    );
    // A clean end is one line and its file.
    let clean = after(&output(OutputState::Finished, &[part(1, whole())]));
    assert_eq!(
        clean.lines(),
        ["Output finished", "show.mp4: complete (in /Volumes/Shows)"]
    );
    // A file without a folder is given as it is.
    let bare = RecordingPart {
        path: PathBuf::from("show.mp4"),
        ..part(1, whole())
    };
    let clean = after(&output(OutputState::Finished, &[bare]));
    assert_eq!(clean.lines()[1], "show.mp4: complete (show.mp4)");
    // An output that had not ended: what is not known, what becomes of
    // it, and the file as it was last seen.
    let last = engine(&output(OutputState::Running, &[part(1, PartEnd::Open)]));
    let said = of(&on_air(), &last, Some(HUNG), &Witness::default()).unwrap();
    assert_eq!(
        said.lines(),
        [
            format!("{UNKNOWN}: {HUNG}."),
            format!("{OPEN} {PLAY}"),
            "show.mp4: being written (in /Volumes/Shows)".to_owned(),
        ]
    );
}

/// The colour that the card gives each text it paints for `farewell`:
/// the colour the text was given, or `None` for the theme's own.
fn painted(farewell: &Farewell) -> Vec<(String, Option<egui::Color32>)> {
    let ctx = egui::Context::default();
    let out = ctx.run_ui(egui::RawInput::default(), |ui| {
        farewell.show(ui, true);
    });
    let text = |clipped: &egui::epaint::ClippedShape| match &clipped.shape {
        egui::Shape::Text(t) => {
            let given = t.galley.job.sections.first().map(|s| s.format.color);
            let given = given.filter(|colour| *colour != egui::Color32::PLACEHOLDER);
            Some((t.galley.text().to_owned(), given))
        }
        _ => None,
    };
    out.shapes.iter().filter_map(text).collect()
}

/// The colour `drawn` gives `text`.
fn colour(drawn: &[(String, Option<egui::Color32>)], text: &str) -> Option<egui::Color32> {
    let found = drawn.iter().find(|(painted, _)| painted == text);
    found
        .unwrap_or_else(|| panic!("{text:?} was not drawn: {drawn:?}"))
        .1
}

#[test]
fn the_card_says_the_farewell_and_is_amber_where_a_look_is_needed() {
    let parts = [part(1, cut()), part(2, whole())];
    let mut out = output(
        OutputState::Failed("ffmpeg was killed or crashed".into()),
        &parts,
    );
    out.finish_note = Some("A note.".into());
    let said = after(&out);
    let drawn = painted(&said);
    assert_eq!(colour(&drawn, HEADING), Some(theme::TEXT_STRONG));
    let status = "Output failed: ffmpeg was killed or crashed";
    assert_eq!(colour(&drawn, status), Some(theme::AMBER));
    assert_eq!(colour(&drawn, "A note."), None);
    let texts: Vec<&str> = said.files.iter().map(|line| line.text.as_str()).collect();
    let colours: Vec<_> = texts.iter().map(|text| colour(&drawn, text)).collect();
    // The heading of the list, the file that is cut short, the whole one.
    assert_eq!(colours, [None, Some(theme::AMBER), None]);
    // An output that finished is not amber.
    let said = after(&output(OutputState::Finished, &parts));
    assert_ne!(
        colour(&painted(&said), "Output finished"),
        Some(theme::AMBER)
    );
}

#[test]
fn the_card_says_where_the_files_lie() {
    // In one folder: said once, under the files.
    let parts = [part(1, cut()), part(2, whole())];
    let said = after(&output(OutputState::Finished, &parts));
    let drawn = painted(&said);
    assert_eq!(colour(&drawn, "In /Volumes/Shows"), Some(theme::TEXT_WEAK));
    assert_eq!(colour(&drawn, "show-2.mp4: complete"), None);
    // In two: on each file's line, as stderr has it.
    let elsewhere = RecordingPart {
        path: PathBuf::from("/Volumes/Spare/show.mp4"),
        ..part(1, cut())
    };
    let said = after(&output(
        OutputState::Finished,
        &[elsewhere, part(2, whole())],
    ));
    let drawn = painted(&said);
    let texts: Vec<&str> = drawn.iter().map(|(text, _)| text.as_str()).collect();
    assert!(
        !texts.iter().any(|text| text.starts_with("In ")),
        "{texts:?}"
    );
    assert_eq!(
        colour(&drawn, "show-2.mp4: complete (in /Volumes/Shows)"),
        None
    );
    let cut_short = "show.mp4: stops where the output stopped unexpectedly: its last moments \
                     may be missing (in /Volumes/Spare)";
    assert_eq!(colour(&drawn, cut_short), Some(theme::AMBER));
    // A show that left no file names no place.
    let said = after(&output(OutputState::Failed("refused".into()), &[]));
    let drawn = painted(&said);
    assert!(!drawn.iter().any(|(text, _)| text.starts_with("In ")));
}

/// A harness that draws `farewell`'s card with its button live when the
/// state's flag is set, and counts the presses of the button.
fn card(farewell: Farewell) -> Harness<'static, (Farewell, bool, u32)> {
    Harness::builder()
        .with_size(egui::vec2(900.0, 600.0))
        .build_ui_state(
            |ui, state: &mut (Farewell, bool, u32)| {
                theme::ensure(ui.ctx());
                if state.0.show(ui, state.1) {
                    state.2 += 1;
                }
            },
            (farewell, false, 0),
        )
}

#[test]
fn the_cards_button_lets_the_window_go_once_it_is_live() {
    let said = after(&output(OutputState::Failed("refused".into()), &[]));
    let mut h = card(said);
    h.run_steps(2);
    h.get_by_label(HEADING);
    h.get_by_label("Output failed: refused");
    // Not yet live: a press does nothing.
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert_eq!(h.state().2, 0);
    h.state_mut().1 = true;
    h.run_steps(2);
    assert_eq!(h.state().2, 0, "drawing it presses nothing");
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert_eq!(h.state().2, 1);
}
