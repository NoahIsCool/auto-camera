//! A restart of the studio, as the shell does it between two apps: the
//! app of the studio that starts shows how the output ended in the one
//! that was stopped, knows what the operator had read of that end, says
//! it at the window's end if they had not, and lets go of it at the
//! next Start.

use std::cell::Cell;
use std::sync::Arc;

use super::farewell::{can_record, draw, heard, record, recording_studio};
use super::*;
use crate::ui::farewell::witness::READ_AFTER;

/// A frame every quarter second: a window that is drawn.
const DRAWN: Duration = Duration::from_millis(250);

/// Gives `app` the clock `time`, which only the test moves.
fn on_clock(app: &mut OperatorApp, time: &Rc<Cell<Instant>>) {
    let reading = time.clone();
    app.now = Box::new(move || reading.get());
}

/// Records with `app` to `path`, stops, waits for the finish and draws
/// the first frame that shows it, in the window in front.
fn record_and_stop(app: &mut OperatorApp, ctx: &egui::Context, path: &std::path::Path) {
    let handle = app.handle();
    record(&handle, path);
    draw(app, ctx);
    handle.send(EngineCommand::StopOutput).unwrap();
    handle
        .wait_until(Duration::from_secs(20), |s| {
            s.output.state == OutputState::Finished
        })
        .expect("the output stops");
    in_front(app, ctx);
}

/// Draws one frame of `app` in the window that has the keyboard.
fn in_front(app: &mut OperatorApp, ctx: &egui::Context) {
    let input = egui::RawInput {
        focused: true,
        ..Default::default()
    };
    let _ = ctx.run_ui(input, |ui| app.frame(ui));
}

/// Shows `app` for `frames` more frames, [`DRAWN`] apart on `time`.
fn show(app: &mut OperatorApp, ctx: &egui::Context, time: &Cell<Instant>, frames: u32) {
    for _ in 0..frames {
        time.set(time.get() + DRAWN);
        in_front(app, ctx);
    }
}

/// The output as `app` shows it now.
fn shown(app: &mut OperatorApp) -> ac_engine::OutputView {
    let snap = app.handle.snapshot();
    app.recalled.over(snap).output.clone()
}

#[test]
fn the_next_studio_shows_how_the_output_ended_and_says_it_if_unread() {
    if !can_record() {
        return;
    }
    let config = recording_studio();
    let path = temp_path("recall-unread.mp4");
    let _scratch = Scratch(path.clone());
    let ctx = egui::Context::default();
    let mut old = start_app(&config);
    record_and_stop(&mut old, &ctx, &path);
    let ended = old.handle.snapshot().output.clone();
    assert_eq!(ended.state, OutputState::Finished);
    assert_eq!(ended.recordings.len(), 1, "{ended:?}");
    // Stopped for the restart a moment after the end: nobody read it.
    let heard_old = heard(&mut old);
    let said = old.shutdown().expect("the end was not read");
    assert_eq!(said.status, "Output finished");
    assert_eq!(*heard_old.borrow(), said.lines());
    let recall = old.recall();
    drop(old);

    let mut new = start_app(&config);
    let own = new.handle.snapshot().output.clone();
    assert_eq!(own.state, OutputState::Idle, "no session of its own");
    assert!(own.recordings.is_empty() && own.stats.is_none());
    new.recalling(recall);
    in_front(&mut new, &ctx);
    let out = shown(&mut new);
    assert_eq!(out.state, OutputState::Finished);
    assert_eq!(out.record_path.as_deref(), Some(path.as_path()));
    assert_eq!(out.recordings, ended.recordings);
    assert_eq!(out.stats, ended.stats);
    assert_eq!(out.frames_pushed, ended.frames_pushed);
    assert!(out.frames_pushed > 0);
    // The window is closed before that end was read here either: the
    // farewell is the one the restart had, word for word.
    let heard_new = heard(&mut new);
    assert_eq!(new.shutdown(), Some(said.clone()));
    assert_eq!(*heard_new.borrow(), said.lines());
    // And a third studio would recall it still.
    let (again, _) = new.recall();
    assert!(again.is_some());
}

#[test]
fn what_was_read_before_the_restart_and_after_it_counts_as_one_reading() {
    if !can_record() {
        return;
    }
    // Frames of the end shown before the restart and after it, the time
    // the restart takes, and whether a farewell is owed at the end. Ten
    // frames are 2.5 s and twenty are the 5 s a reading takes; the time
    // of the restart itself, in which no frame was drawn, is no part of
    // it, also when it is shorter than two frames of a drawn window can
    // be apart.
    let quick = Duration::from_millis(300);
    let cases = [
        (20, 0, quick, false),
        (10, 10, quick, false),
        (10, 9, quick, true),
        (10, 9, Duration::from_secs(30), true),
        (0, 20, quick, false),
        (0, 19, quick, true),
    ];
    assert_eq!(DRAWN * 20, READ_AFTER);
    for (before, after, restart, owed) in cases {
        let config = recording_studio();
        let path = temp_path("recall-read.mp4");
        let _scratch = Scratch(path.clone());
        let ctx = egui::Context::default();
        let time = Rc::new(Cell::new(Instant::now()));
        let mut old = start_app(&config);
        on_clock(&mut old, &time);
        record_and_stop(&mut old, &ctx, &path);
        show(&mut old, &ctx, &time, before);
        let why = format!("{before} frames before, {after} after a restart of {restart:?}");
        let _quiet = heard(&mut old);
        assert_eq!(old.shutdown().is_some(), before < 20, "{why}");
        let recall = old.recall();
        drop(old);

        let mut new = start_app(&config);
        on_clock(&mut new, &time);
        new.recalling(recall);
        time.set(time.get() + restart);
        in_front(&mut new, &ctx);
        show(&mut new, &ctx, &time, after);
        let heard = heard(&mut new);
        let said = new.shutdown();
        assert_eq!(said.is_some(), owed, "{why}: {said:?}");
        assert_eq!(heard.borrow().is_empty(), !owed, "{why}");
    }
}

#[test]
fn the_next_start_speaks_for_itself() {
    if !can_record() {
        return;
    }
    let config = recording_studio();
    let (first, second) = (
        temp_path("recall-first.mp4"),
        temp_path("recall-second.mp4"),
    );
    let _scratch = (Scratch(first.clone()), Scratch(second.clone()));
    let ctx = egui::Context::default();
    let mut old = start_app(&config);
    record_and_stop(&mut old, &ctx, &first);
    let _quiet = heard(&mut old);
    old.shutdown();
    let recall = old.recall();
    drop(old);

    let mut new = start_app(&config);
    new.recalling(recall);
    in_front(&mut new, &ctx);
    assert_eq!(
        shown(&mut new).record_path.as_deref(),
        Some(first.as_path())
    );
    // The operator starts the output again: the engine's own session.
    record(&new.handle(), &second);
    in_front(&mut new, &ctx);
    assert!(!new.recalled.is_some(), "forgotten at the first frame");
    let out = shown(&mut new);
    assert_eq!(out.state, OutputState::Running);
    assert_eq!(out.record_path.as_deref(), Some(second.as_path()));
    assert_eq!(out.recordings.len(), 1, "a new show's list: {out:?}");
    // Closed in mid-show: the farewell is of the second file alone.
    let _quiet = heard(&mut new);
    let said = new.shutdown().expect("the shutdown ended a session");
    let files: Vec<&str> = said.files.iter().map(|line| line.text.as_str()).collect();
    let name = second.file_name().unwrap().to_string_lossy();
    assert_eq!(files, [format!("{name}: complete")]);
    // And that end is what the next studio would recall.
    let (mut next, _) = new.recall();
    let blank = Arc::new(crate::ui::fixtures::snapshot());
    let laid = next.over(blank);
    assert_eq!(laid.output.record_path.as_deref(), Some(second.as_path()));
}

#[test]
fn an_output_that_never_ran_leaves_nothing_to_recall() {
    let config = small_studio();
    let ctx = egui::Context::default();
    let mut old = start_app(&config);
    in_front(&mut old, &ctx);
    assert_eq!(old.shutdown(), None);
    let recall = old.recall();
    assert!(!recall.0.is_some());
    drop(old);
    let mut new = start_app(&config);
    new.recalling(recall);
    in_front(&mut new, &ctx);
    let snap = new.handle.snapshot();
    assert_eq!(shown(&mut new), snap.output, "as the engine has it");
    assert_eq!(new.shutdown(), None);
}
