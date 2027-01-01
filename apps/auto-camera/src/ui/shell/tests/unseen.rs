//! A close request that reaches a window of which no frame is drawn
//! (minimized, or wholly covered): the shell answers it in `logic`, which
//! is all that eframe runs for such a window, as the console would have
//! in a frame.

use super::live::{can_record, delivering, recording, stopped};
use super::*;
use crate::ui::close_guard::{KEEP_RUNNING, Question};

/// What the window says of itself: whether it is minimized and whether
/// other windows cover it, as the system reports them (`None` where it
/// does not).
type Sight = (Option<bool>, Option<bool>);

/// A window that is minimized.
const MINIMIZED: Sight = (Some(true), Some(false));

/// A window that other windows cover.
const COVERED: Sight = (Some(false), Some(true));

/// A window that is in sight.
const IN_SIGHT: Sight = (Some(false), Some(false));

/// A window on a system that says neither.
const UNSAID: Sight = (None, None);

/// One pass as eframe makes it for a window it does not draw: the app's
/// `logic` alone, on a window in the state `sight`, which was asked to
/// close if `close`. Returns what the pass asked of the window.
fn pass(h: &mut Harness<'_, Shell>, sight: Sight, close: bool) -> Vec<egui::ViewportCommand> {
    let mut input = egui::RawInput::default();
    let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    (window.minimized, window.occluded) = sight;
    if close {
        window.events.push(egui::ViewportEvent::Close);
    }
    let mut frame = eframe::Frame::_new_kittest();
    let out = egui::Context::default().run_ui(input, |ui| {
        eframe::App::logic(h.state_mut(), ui.ctx(), &mut frame);
    });
    out.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .clone()
}

/// Whether `commands` hold the close request back.
fn holds(commands: &[egui::ViewportCommand]) -> bool {
    commands.contains(&egui::ViewportCommand::CancelClose)
}

/// A window on a hall that records into `dir`.
fn on_air(dir: &Path) -> Harness<'static, Shell> {
    let (mut h, _) = hall(dir);
    let handle = app(&mut h).handle();
    delivering(&handle);
    recording(&handle, dir);
    h.run_steps(2);
    h
}

#[test]
fn a_close_request_that_no_frame_sees_is_held_back_while_the_output_is_live() {
    if !can_record() {
        return;
    }
    for (name, sight) in [("minimized", MINIMIZED), ("covered", COVERED)] {
        let dir = Folder::new(&format!("shell-unseen-{name}"));
        let mut h = on_air(&dir.0);
        let handle = app(&mut h).handle();
        let title = Question::Close.title();
        assert!(h.query_by_label(title).is_none(), "{name}: no question yet");
        let sent = pass(&mut h, sight, true);
        // Held back, and the window is brought to where it can be answered.
        assert!(holds(&sent), "{name}: {sent:?}");
        assert!(
            sent.contains(&egui::ViewportCommand::Minimized(false)),
            "{name}: {sent:?}"
        );
        assert!(
            sent.contains(&egui::ViewportCommand::Focus),
            "{name}: {sent:?}"
        );
        assert!(!h.state().leaving, "{name}: nothing is shut down");
        assert!(handle.snapshot().output.live(), "{name}: still on air");
        // The first frame that is drawn asks the question.
        h.run_steps(2);
        h.get_by_label(title);
        // Asked again before it was answered, unseen again: held back again.
        let sent = pass(&mut h, sight, true);
        assert!(holds(&sent), "{name}: {sent:?}");
        // The safe answer leaves the show running.
        h.run_steps(2);
        h.get_by_label(KEEP_RUNNING).click();
        h.run_steps(2);
        assert!(h.query_by_label(title).is_none(), "{name}: answered");
        assert!(handle.snapshot().output.live(), "{name}: still on air");
        assert!(h.state().running());
        stopped(&handle);
        h.state_mut().shutdown();
    }
}

#[test]
fn a_pass_without_a_close_request_asks_nothing_of_a_window_on_air() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-unseen-quiet");
    let mut h = on_air(&dir.0);
    for sight in [MINIMIZED, COVERED] {
        let sent = pass(&mut h, sight, false);
        assert!(sent.is_empty(), "{sight:?}: {sent:?}");
    }
    h.run_steps(2);
    assert!(h.query_by_label(Question::Close.title()).is_none());
    let handle = app(&mut h).handle();
    stopped(&handle);
    h.state_mut().shutdown();
}

#[test]
fn a_window_that_is_seen_is_left_to_its_frame() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-unseen-seen");
    let mut h = on_air(&dir.0);
    // `logic` runs before every frame too: there the frame decides, and
    // a window that does not say whether it is seen is taken as seen, as
    // eframe takes it.
    for sight in [IN_SIGHT, UNSAID, (Some(false), None), (None, Some(false))] {
        let sent = pass(&mut h, sight, true);
        assert!(sent.is_empty(), "{sight:?}: {sent:?}");
    }
    h.run_steps(2);
    assert!(
        h.query_by_label(Question::Close.title()).is_none(),
        "no question was opened behind the frame's back"
    );
    let handle = app(&mut h).handle();
    stopped(&handle);
    h.state_mut().shutdown();
}

#[test]
fn an_unseen_close_request_goes_through_when_nothing_is_on_air() {
    let dir = Folder::new("shell-unseen-idle");
    let (mut h, _) = hall(&dir.0);
    for sight in [MINIMIZED, COVERED] {
        let sent = pass(&mut h, sight, true);
        assert!(sent.is_empty(), "{sight:?}: {sent:?}");
    }
    // The window then goes without another frame; what eframe calls on
    // its way out shuts the engine down.
    assert!(h.state().running());
    eframe::App::on_exit(h.state_mut(), None);
    assert!(!h.state().running());
}

#[test]
fn an_unseen_close_request_goes_through_once_a_signal_came() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-unseen-signal");
    let path = studio_file(&dir.0);
    let quit = QuitSignal::new();
    let shell = Shell::new(opened(&path, false), named(&dir.0, &path), quit.clone());
    let mut h = harness(shell);
    h.run_steps(2);
    let handle = app(&mut h).handle();
    delivering(&handle);
    recording(&handle, &dir.0);
    h.run_steps(2);
    assert!(holds(&pass(&mut h, MINIMIZED, true)), "on air: held back");
    quit.signal();
    let sent = pass(&mut h, MINIMIZED, true);
    assert!(sent.is_empty(), "{sent:?}");
    h.state_mut().shutdown();
}

#[test]
fn an_unseen_close_request_goes_through_once_closing_was_confirmed() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-unseen-confirmed");
    let mut h = on_air(&dir.0);
    let handle = app(&mut h).handle();
    // Asked in a frame and confirmed: the window asks itself to close.
    request_close(&mut h);
    h.run_steps(3);
    h.get_by_label(Question::Close.confirm()).click();
    h.step();
    assert!(asked(&h).contains(&egui::ViewportCommand::Close));
    // Should that request find the window out of sight, it is not asked
    // about once more, live as the output still is.
    assert!(handle.snapshot().output.live());
    assert!(!h.state().leaving);
    for sight in [MINIMIZED, COVERED] {
        let sent = pass(&mut h, sight, true);
        assert!(sent.is_empty(), "{sight:?}: {sent:?}");
    }
    // Nor is one that comes after the frame that said the window is
    // closing, before the frame that shuts the engine down.
    request_close(&mut h);
    h.step();
    assert!(h.state().leaving);
    assert!(handle.snapshot().running, "not shut down yet");
    for sight in [MINIMIZED, COVERED] {
        let sent = pass(&mut h, sight, true);
        assert!(sent.is_empty(), "{sight:?}: {sent:?}");
    }
    // The window then goes without another frame, and what eframe calls
    // on its way out shuts the engine down.
    eframe::App::on_exit(h.state_mut(), None);
    assert!(!h.state().running());
    assert!(!handle.snapshot().running);
}

#[test]
fn an_unseen_close_request_is_not_held_back_by_a_window_without_a_studio() {
    let dir = Folder::new("shell-unseen-picker");
    let shell = Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    let sent = pass(&mut h, MINIMIZED, true);
    assert!(sent.is_empty(), "{sent:?}");
}
