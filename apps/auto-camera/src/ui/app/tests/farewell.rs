//! What a shutdown gives back of the output, and where it says it:
//! nothing of one that never started or whose end the frames showed, how
//! a recording ended otherwise (on stderr, also when the engine then
//! hung behind its output), and that nothing is known of an output whose
//! engine was given up in front of it (in the log too).

use std::cell::Cell;
use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::ui::farewell::witness::READ_AFTER;
use crate::ui::farewell::{OPEN, UNKNOWN};

/// [`small_studio`], recording with the software encoder.
pub(super) fn recording_studio() -> StudioConfig {
    let mut config = small_studio();
    config.output.encoder = ac_engine::EncoderSetting::Libx264;
    config
}

/// Whether the tests that record can run: they take ffmpeg.
pub(super) fn can_record() -> bool {
    let can = have("ffmpeg") && have("ffprobe");
    if !can {
        eprintln!("skipped: ffmpeg is not installed");
    }
    can
}

/// Starts a recording to `path` and waits until it runs.
pub(super) fn record(handle: &EngineHandle, path: &Path) {
    let start = EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(path.to_owned()),
    };
    handle.send(start).unwrap();
    handle
        .wait_until(Duration::from_secs(20), |s| {
            s.output.state == OutputState::Running
        })
        .expect("the recording runs");
}

/// Draws one frame of `app`.
pub(super) fn draw(app: &mut OperatorApp, ctx: &egui::Context) {
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| app.frame(ui));
}

/// Draws one frame of `app` in a window that shows all of the side
/// panel, or in one so `low` that the panel shows nothing of its last
/// part, the Output panel; in the window that has the keyboard, or
/// (not `in_front`) in one that is drawn behind the one that has.
fn draw_in(app: &mut OperatorApp, ctx: &egui::Context, low: bool, in_front: bool) {
    let mut input = egui::RawInput {
        focused: in_front,
        ..Default::default()
    };
    if low {
        let size = egui::vec2(1100.0, 200.0);
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
    }
    let _ = ctx.run_ui(input, |ui| app.frame(ui));
}

/// Makes `app` put its notes into the list returned, instead of on
/// stderr and in the log.
fn collected(app: &mut OperatorApp) -> Rc<RefCell<Vec<String>>> {
    let notes = Rc::new(RefCell::new(Vec::<String>::new()));
    let sink = notes.clone();
    app.log = Box::new(move |note| sink.borrow_mut().push(note.to_owned()));
    notes
}

/// Makes `app` put what it says on stderr alone into the list returned.
pub(super) fn heard(app: &mut OperatorApp) -> Rc<RefCell<Vec<String>>> {
    let lines = Rc::new(RefCell::new(Vec::<String>::new()));
    let sink = lines.clone();
    app.stderr = Box::new(move |line| sink.borrow_mut().push(line.to_owned()));
    lines
}

#[test]
fn a_shutdown_has_nothing_to_say_of_an_output_that_never_started() {
    let config = small_studio();
    let mut app = start_app(&config);
    let (notes, heard) = (collected(&mut app), heard(&mut app));
    draw(&mut app, &egui::Context::default());
    assert_eq!(app.shutdown(), None);
    assert!(app.engine.is_none(), "the engine was stopped");
    // Nor has a second one: no engine is left to ask.
    assert_eq!(app.shutdown(), None);
    assert!(notes.borrow().is_empty() && heard.borrow().is_empty());
}

#[test]
fn a_shutdown_that_ends_the_recording_says_how_it_ended() {
    if !can_record() {
        return;
    }
    let config = recording_studio();
    let mut app = start_app(&config);
    let path = temp_path("farewell-on-air.mp4");
    // Dropped after the app, which finishes the recording first.
    let _scratch = Scratch(path.clone());
    record(&app.handle(), &path);
    let (notes, heard) = (collected(&mut app), heard(&mut app));
    let said = app.shutdown().expect("the shutdown ended a session");
    // On stderr; the log has its own lines of an output that ended.
    assert_eq!(*heard.borrow(), said.lines());
    assert!(notes.borrow().is_empty(), "{:?}", notes.borrow());
    assert_eq!(said.status, "Output finished");
    assert_eq!(said.note, None);
    assert!(!said.failed && !said.listed && !said.open);
    assert!(!said.keeps_the_window(), "a clean end");
    let name = path.file_name().unwrap().to_string_lossy();
    let files: Vec<&str> = said.files.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(files, [format!("{name}: complete")]);
    assert_eq!(app.shutdown(), None, "said once");
}

#[test]
fn an_end_that_the_frames_showed_is_not_said_again() {
    if !can_record() {
        return;
    }
    let short = READ_AFTER - Duration::from_secs(1);
    // A frame every quarter second is a window that is drawn. One every
    // second is not: it was hidden, or its machine was far too busy.
    let (drawn, away) = (Duration::from_millis(250), Duration::from_secs(1));
    // A window too low to show the Output panel has shown nothing of
    // the end, however long it was drawn. Nor has one that was drawn
    // all that time behind the window the operator worked in.
    let cases = [
        (READ_AFTER, drawn, false, true, false),
        (short, drawn, false, true, true),
        (Duration::from_secs(600), away, false, true, true),
        (2 * READ_AFTER, drawn, true, true, true),
        (2 * READ_AFTER, drawn, false, false, true),
    ];
    for (shown_for, apart, low, in_front, owed) in cases {
        let config = recording_studio();
        let mut app = start_app(&config);
        // The window's own clock, which only the test moves.
        let time = Rc::new(Cell::new(Instant::now()));
        let reading = time.clone();
        app.now = Box::new(move || reading.get());
        let handle = app.handle();
        let path = temp_path("farewell-shown.mp4");
        let _scratch = Scratch(path.clone());
        record(&handle, &path);
        let ctx = egui::Context::default();
        draw_in(&mut app, &ctx, low, in_front);
        // The operator stops the output, and the window shows how that
        // came out for a while before it is closed.
        handle.send(EngineCommand::StopOutput).unwrap();
        handle
            .wait_until(Duration::from_secs(20), |s| {
                s.output.state == OutputState::Finished
            })
            .expect("the output stops");
        draw_in(&mut app, &ctx, low, in_front);
        let shown_until = time.get() + shown_for;
        while time.get() < shown_until {
            time.set(time.get() + apart);
            draw_in(&mut app, &ctx, low, in_front);
        }
        let heard = heard(&mut app);
        let said = app.shutdown();
        let why = format!(
            "shown for {shown_for:?}, a frame every {apart:?}, low: {low}, in front: {in_front}"
        );
        assert_eq!(said.is_some(), owed, "{why}: {said:?}");
        // What is not said to the caller is not said on stderr either.
        assert_eq!(heard.borrow().is_empty(), !owed, "{why}");
        if let Some(said) = said {
            assert_eq!(said.status, "Output finished");
            assert!(!said.keeps_the_window());
        }
    }
}

#[test]
fn an_engine_given_up_in_front_of_its_output_is_said_to_have_left_it_open() {
    if !can_record() {
        return;
    }
    let config = recording_studio();
    let clock = Arc::new(Holdable::default());
    let options = EngineOptions {
        clock: clock.clone(),
        ..EngineOptions::default()
    };
    let mut app = OperatorApp::new(start(&config, options), &config);
    let handle = app.handle();
    let path = temp_path("farewell-hung.mp4");
    let _scratch = Scratch(path.clone());
    record(&handle, &path);
    let (notes, heard) = (collected(&mut app), heard(&mut app));
    // The engine hangs, and the window that is closed gives it up.
    clock.hold(true);
    let limit = Duration::from_millis(300);
    app.wait_for_stop(limit);
    let started = Instant::now();
    let said = app.shutdown().expect("a session is under way");
    let waited = started.elapsed();
    assert!(waited >= limit, "the engine got its time: {waited:?}");
    assert!(waited < Duration::from_secs(10), "{waited:?}");
    let status = &said.status;
    assert!(status.starts_with(UNKNOWN), "{status}");
    assert!(status.contains("did not stop within 300ms"), "{status}");
    let note = said.note.as_deref().unwrap_or_default();
    assert!(note.starts_with(OPEN), "{note}");
    // Only quitting ends that output, so nothing holds the window; and
    // the log has these lines, since its watcher saw no end.
    assert!(said.open && !said.keeps_the_window());
    assert_eq!(*notes.borrow(), said.lines());
    assert!(heard.borrow().is_empty(), "the log's sink prints them");
    assert!(handle.snapshot().running, "only its own thread stops it");
    // Let go, the engine reads the shutdown it was sent and ends its
    // output in order: the test leaves no ffmpeg behind.
    clock.hold(false);
    let ended = handle.wait_until(Duration::from_secs(20), |s| !s.running);
    let ended = ended.expect("the engine stops once it runs again");
    assert_eq!(ended.output.state, OutputState::Finished);
}

#[test]
fn an_engine_given_up_behind_its_output_says_how_the_output_ended() {
    if !can_record() {
        return;
    }
    let config = recording_studio();
    let clock = Arc::new(Holdable::default());
    let options = EngineOptions {
        clock: clock.clone(),
        ..EngineOptions::default()
    };
    let mut app = OperatorApp::new(start(&config, options), &config);
    let handle = app.handle();
    let path = temp_path("farewell-hung-behind.mp4");
    let _scratch = Scratch(path.clone());
    record(&handle, &path);
    let (notes, heard) = (collected(&mut app), heard(&mut app));
    // The source hangs. The engine goes on, and told to stop it ends
    // its output first and says how; then it waits for that source
    // without end, and the window that is closed gives it up. The wait
    // is long enough for ffmpeg to end on a busy machine.
    clock.hold_others(true);
    app.wait_for_stop(Duration::from_secs(10));
    let said = app.shutdown().expect("the shutdown ended a session");
    let last = handle.snapshot();
    assert!(last.running, "the engine hangs, behind its output");
    assert_eq!(last.output.state, OutputState::Finished);
    // The farewell is the one of an engine that stopped in order, read
    // from the snapshot that the engine published after its output.
    assert_eq!(said.status, "Output finished");
    assert_eq!(said.note, None);
    assert!(!said.open && !said.failed && !said.keeps_the_window());
    let name = path.file_name().unwrap().to_string_lossy();
    let files: Vec<&str> = said.files.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(files, [format!("{name}: complete")]);
    assert_eq!(*heard.borrow(), said.lines());
    assert!(notes.borrow().is_empty(), "{:?}", notes.borrow());
    // Let go, the source ends and the engine with it: the test leaves
    // no thread behind.
    clock.hold_others(false);
    let ended = handle.wait_until(Duration::from_secs(20), |s| !s.running);
    assert!(ended.is_some(), "the engine stops once its source ends");
}

#[test]
fn an_engine_given_up_with_no_output_leaves_nothing_to_say() {
    let config = small_studio();
    let clock = Arc::new(Holdable::default());
    let options = EngineOptions {
        clock: clock.clone(),
        ..EngineOptions::default()
    };
    let mut app = OperatorApp::new(start(&config, options), &config);
    let handle = app.handle();
    let notes = collected(&mut app);
    clock.hold(true);
    app.wait_for_stop(Duration::from_millis(200));
    let started = Instant::now();
    assert_eq!(app.shutdown(), None);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(notes.borrow().is_empty(), "{:?}", notes.borrow());
    clock.hold(false);
    let ended = handle.wait_until(Duration::from_secs(20), |s| !s.running);
    assert!(ended.is_some(), "the engine stops once it runs again");
}
