//! Closing a window whose studio runs: the frame that lets the close
//! request through says that the window is closing, the next one shuts
//! the engine down, and a request that comes again starts nothing twice.

use std::time::Instant;

use super::*;
use crate::testing::Holdable;
use crate::ui::shell::busy::{CLOSING, CLOSING_MOMENT, Job, painted};

/// Whether the last frame said that the window is closing.
fn says_closing(h: &Harness<'_, Shell>) -> bool {
    let shapes = &h.output().shapes;
    painted(shapes, CLOSING) && painted(shapes, CLOSING_MOMENT)
}

/// Whether the last frame held a close request back.
fn held_back(h: &Harness<'_, Shell>) -> bool {
    asked(h).contains(&egui::ViewportCommand::CancelClose)
}

#[test]
fn a_window_that_closes_says_so_a_frame_before_it_shuts_the_engine_down() {
    let dir = Folder::new("shell-closing");
    let (mut h, _) = hall(&dir.0);
    let handle = app(&mut h).handle();
    assert!(!says_closing(&h) && !h.state().leaving);
    // The close button: nothing is live, so the console lets it through.
    request_close(&mut h);
    h.step();
    // The request is held back for this one frame, which says what is
    // about to happen while the engine still runs.
    assert!(held_back(&h));
    assert!(says_closing(&h));
    assert!(h.state().leaving);
    assert_eq!(h.state().job.waiting(), Some(&Job::Close));
    assert!(handle.snapshot().running, "not shut down yet");
    assert!(
        h.query_by_label(crate::ui::close_guard::Question::Close.title())
            .is_none()
    );
    // The next frame shuts the engine down before it draws, and asks the
    // window to close; the notice stays while the window goes.
    h.step();
    assert!(!handle.snapshot().running, "the engine was shut down");
    assert!(!h.state().running(), "and the studio let go");
    assert!(!h.state().job.waits());
    assert!(!held_back(&h));
    assert!(asked(&h).contains(&egui::ViewportCommand::Close));
    assert!(says_closing(&h));
    // That request comes back and goes through.
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
    assert!(says_closing(&h));
    // What eframe calls next finds nothing left to stop.
    let started = Instant::now();
    eframe::App::on_exit(h.state_mut(), None);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!h.state().running());
}

#[test]
fn a_second_request_to_close_holds_nothing_back_and_starts_no_second_shutdown() {
    let dir = Folder::new("shell-closing-twice");
    let (mut h, _) = hall(&dir.0);
    let handle = app(&mut h).handle();
    request_close(&mut h);
    h.step();
    assert!(held_back(&h) && h.state().leaving);
    // The operator presses the quit key again, or clicks the close button
    // a second time, before the engine is down: the request arrives in the
    // frame that shuts it down, and is let through.
    press(&mut h, egui::Key::Q, CMD);
    assert!(!handle.snapshot().running, "the engine was shut down");
    assert!(!held_back(&h));
    assert_eq!(
        h.state().job.waiting(),
        None,
        "no second shutdown is asked for"
    );
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
    assert_eq!(h.state().job.waiting(), None);
    // And again, with the engine long gone.
    for _ in 0..3 {
        request_close(&mut h);
        h.step();
        assert!(!held_back(&h));
        assert_eq!(h.state().job.waiting(), None);
        assert!(says_closing(&h));
    }
    // The shell's own shutdown, called again by whatever comes next,
    // changes nothing and returns at once.
    let started = Instant::now();
    h.state_mut().shutdown();
    eframe::App::on_exit(h.state_mut(), None);
    eframe::App::on_exit(h.state_mut(), None);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_window_on_an_engine_that_hangs_has_said_that_it_is_closing_before_it_waits() {
    let dir = Folder::new("shell-closing-hung");
    let clock = Arc::new(Holdable::default());
    let (mut h, _) = unanswered::hall_on(&dir.0, clock.clone());
    let handle = app(&mut h).handle();
    // The engine hangs: its last snapshot still says that it runs.
    clock.hold(true);
    assert!(handle.snapshot().running);
    // The frame that takes the close request does not wait for the engine,
    // which would hold it for the half minute a shutdown gives up after:
    // it says that the window is closing, and ends.
    let started = Instant::now();
    request_close(&mut h);
    h.step();
    let said_in = started.elapsed();
    assert!(says_closing(&h));
    assert!(held_back(&h));
    assert!(handle.snapshot().running, "nothing was stopped yet");
    assert!(said_in < Duration::from_secs(10), "{said_in:?}");
    // The next frame is the one that waits, for as long as the engine
    // takes: here until it is let go, a moment later.
    let wait = Duration::from_millis(400);
    let started = Instant::now();
    let release = {
        let clock = clock.clone();
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            clock.hold(false);
        })
    };
    h.step();
    let waited = started.elapsed();
    release.join().unwrap();
    assert!(!handle.snapshot().running, "the engine was shut down");
    assert!(
        waited >= wait,
        "the shutdown waited for the engine: {waited:?}"
    );
    assert!(says_closing(&h));
    assert!(!held_back(&h));
}

#[test]
fn a_termination_signal_closes_the_window_the_same_way_without_a_question() {
    let dir = Folder::new("shell-closing-signal");
    let path = studio_file(&dir.0);
    let quit = QuitSignal::new();
    let shell = Shell::new(opened(&path, false), named(&dir.0, &path), quit.clone());
    let mut h = harness(shell);
    h.run_steps(2);
    let handle = app(&mut h).handle();
    // The signal makes the window ask itself to close.
    quit.signal();
    h.step();
    assert!(asked(&h).contains(&egui::ViewportCommand::Close));
    // That request is held back once, for the notice.
    request_close(&mut h);
    h.step();
    assert!(held_back(&h) && says_closing(&h));
    assert!(handle.snapshot().running);
    // A window that a signal is closing does no other job, but this one
    // it does: the engine is shut down, and the request goes through.
    request_close(&mut h);
    h.step();
    assert!(!handle.snapshot().running, "the engine was shut down");
    assert!(!held_back(&h));
}

#[test]
fn a_close_asked_for_in_the_frame_of_a_change_takes_its_place() {
    let dir = Folder::new("shell-closing-over-apply");
    let (mut h, path) = hall(&dir.0);
    let before = std::fs::read_to_string(&path).unwrap();
    let mut wanted = setup::current_settings(&before, &dir.0);
    wanted.output.fps = 25;
    let ctx = h.ctx.clone();
    let handle = app(&mut h).handle();
    // The number of the frame drawn next: both are asked for in it.
    let frame = ctx.cumulative_frame_nr();
    let shell = h.state_mut();
    shell.job.ask(Job::Apply(Change::Settings(wanted)), frame);
    shell.closing(true, frame, &ctx);
    assert_eq!(shell.job.waiting(), Some(&Job::Close));
    // That frame says that the window is closing, the one after it shuts
    // the engine down, and the change was not made.
    h.step();
    assert!(says_closing(&h));
    assert!(handle.snapshot().running);
    h.step();
    assert!(!handle.snapshot().running);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    // A window that is leaving begins nothing else: not a second
    // shutdown, and not a change pressed in a form while it waited.
    let frame = ctx.cumulative_frame_nr();
    let shell = h.state_mut();
    shell.closing(true, frame, &ctx);
    assert_eq!(shell.job.waiting(), None);
    let late = setup::current_settings(&before, &dir.0);
    shell.job.ask(Job::Apply(Change::Settings(late)), frame);
    shell.closing(false, frame, &ctx);
    assert_eq!(shell.job.waiting(), None);
    h.run_steps(2);
    assert!(!h.state().running(), "nothing was started again");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn a_window_without_a_studio_closes_at_once_and_says_nothing() {
    let dir = Folder::new("shell-closing-picker");
    let shell = Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
    assert!(!says_closing(&h) && !h.state().leaving);
}
