//! A window that the operator closes in mid-show: it goes at once when
//! the output ended well, and stays up on a card that says how the output
//! ended when that needs a look. The card settles before it can be
//! answered, so that nothing pressed while the window waited for its
//! engine takes it away, however long that wait was; then its button or
//! a new close request lets the window go, and a termination signal
//! does at any time. A key that is held down is no new request, at
//! whatever rate it repeats, and requests in quick succession are held
//! back together.
//!
//! The first tests put the card up themselves and need no ffmpeg; the
//! rest close a window on a real recording. Two draw every frame in two
//! passes, as egui does when a widget asks for it: what a first pass
//! did must hold, and nothing may be done twice.

use std::time::Instant;

use super::live::{can_record, delivering, recording};
use super::*;
use crate::ui::close_guard::Question;
use crate::ui::farewell::{Farewell, HEADING, QUIT};
use crate::ui::recordings;
use crate::ui::shell::busy::{CLOSING, painted};
use crate::ui::shell::leaving::{BURST, SETTLE};
use ac_engine::{OutputState, PartEnd, RecordingPart};
use ac_output::RecordingEnd;

/// Seconds of egui's time that one frame of [`fine`] takes.
const STEP: f32 = 0.05;

/// A harness on `shell` whose frames are [`STEP`] apart, so that several
/// of them fit into the time a card settles for. With `twice`, egui runs
/// every frame's ui two times: a first pass that it discards, as a
/// widget that has yet to learn its size asks for, and the one it keeps.
fn fine(shell: Shell, twice: bool) -> Harness<'static, Shell> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_step_dt(STEP)
        .build_ui_state(
            move |ui, shell: &mut Shell| {
                if twice && ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("a test of frames in two passes");
                }
                shell.frame(ui);
            },
            shell,
        );
    h.run_steps(2);
    h
}

/// A window on the studio in `dir` whose frames are [`STEP`] apart, each
/// drawn in two passes when `twice`, with the signal that closes it.
fn hall_drawn(dir: &Path, twice: bool) -> (Harness<'static, Shell>, QuitSignal) {
    let path = studio_file(dir);
    let quit = QuitSignal::new();
    let shell = Shell::new(opened(&path, false), named(dir, &path), quit.clone());
    (fine(shell, twice), quit)
}

/// A window on the studio in `dir` whose frames are [`STEP`] apart, with
/// the signal that closes it.
fn fine_hall(dir: &Path) -> (Harness<'static, Shell>, QuitSignal) {
    hall_drawn(dir, false)
}

/// A farewell that keeps the window: the output failed.
fn refused() -> Farewell {
    Farewell {
        status: "Output failed: refused".into(),
        failed: true,
        note: None,
        listed: false,
        files: Vec::new(),
        open: false,
    }
}

/// Leaves `h`'s window as the closing job leaves one that has `farewell`
/// to say: its engine shut down, its studio gone, and the card put up in
/// the frame that comes next.
fn parted(h: &mut Harness<'_, Shell>, farewell: Farewell) {
    let frame = h.ctx.cumulative_frame_nr();
    let shell = h.state_mut();
    shell.leaving = true;
    shell.stop();
    shell.stay(farewell, frame);
}

/// Draws frames for as long as a card settles, and one more.
fn settle(h: &mut Harness<'_, Shell>) {
    // The frame that put the card up does not count.
    let frames = (SETTLE / f64::from(STEP)).ceil() as usize + 2;
    h.run_steps(frames);
}

/// Draws one frame `secs` of egui's time after the one before: the frame
/// that follows a wait in which the window did not answer.
fn step_after(h: &mut Harness<'_, Shell>, secs: f64) {
    let now = h.ctx.input(|i| i.time);
    h.input_mut().time = Some(now + secs);
    h.step();
    h.input_mut().time = None;
}

/// Draws one frame [`STEP`] after `clock`, with that time for each of
/// its passes: eframe gives a frame one time however many passes it
/// takes, where the harness by itself moves the time on with every
/// pass.
fn step_timed(h: &mut Harness<'_, Shell>, clock: &mut f64) {
    *clock += f64::from(STEP);
    h.input_mut().time = Some(*clock);
    h.step();
    h.input_mut().time = None;
}

/// What the tests of repeated close requests take for granted: presses
/// a fifth of a second apart are a burst, presses a second apart are
/// not, and the second of those finds a card settled that the first
/// did not.
const _: () = assert!(0.2 < BURST && BURST < 1.0 && 1.0 < SETTLE && SETTLE < 2.0);

/// The number of frames that `secs` of egui's time take.
fn frames(secs: f64) -> usize {
    (secs / f64::from(STEP)).round() as usize
}

/// The quit key with the Mac's Cmd held, going down or let go. Whether
/// a press is a repeat is egui's to say: it is one when the key was not
/// let go since its last press.
fn quit_key(pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: egui::Key::Q,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: CMD,
    }
}

/// Draws one frame in which the quit key, held down since [`press`]
/// put it down, repeats. Returns what the frame asked of the window.
fn repeat_quit_key(h: &mut Harness<'_, Shell>) -> Vec<egui::ViewportCommand> {
    h.input_mut().events.push(quit_key(true));
    h.step();
    asked(h)
}

/// Whether the last frame asked the window to close.
fn asked_to_close(h: &Harness<'_, Shell>) -> bool {
    asked(h).contains(&egui::ViewportCommand::Close)
}

/// Whether the last frame held a close request back.
fn held_back(h: &Harness<'_, Shell>) -> bool {
    asked(h).contains(&egui::ViewportCommand::CancelClose)
}

#[test]
fn the_card_stays_up_alone_in_place_of_the_closing_notice() {
    let dir = Folder::new("shell-parting-card");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    h.run_steps(3);
    h.get_by_label(HEADING);
    h.get_by_label("Output failed: refused");
    assert!(!h.state().running());
    assert!(!asked_to_close(&h), "the window stays up");
    assert!(!painted(&h.output().shapes, CLOSING));
    // And for as long as nobody answers it.
    settle(&mut h);
    h.run_steps(20);
    h.get_by_label(HEADING);
    assert!(h.state().parting.is_some() && !asked_to_close(&h));
}

#[test]
fn what_was_pressed_while_the_window_waited_does_not_take_the_card_away() {
    let dir = Folder::new("shell-parting-early");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    // A second press of the close button, made while the window waited
    // for its engine, comes with the frame that puts the card up, or
    // with the next ones: each is held back.
    for frame in 0..4 {
        request_close(&mut h);
        h.step();
        assert!(held_back(&h), "frame {frame}");
        assert!(!asked_to_close(&h), "frame {frame}");
    }
    // The quit key asks what the close button asks, and gets the same.
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    request_close(&mut h);
    h.step();
    assert!(held_back(&h));
    // A click that was meant for the close question lands on a button
    // that is not live yet.
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    h.get_by_label(HEADING);
    assert!(!asked_to_close(&h), "the button was not live");
    // A frame without a close request holds nothing back.
    h.step();
    assert!(!held_back(&h));
}

#[test]
fn the_card_settles_from_the_first_frame_after_the_wait() {
    let dir = Folder::new("shell-parting-wait");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    // The frame that shut the engine down began before the wait and put
    // the card up after it.
    h.step();
    // The next frame's time is after the wait, ten seconds on. A close
    // request made meanwhile comes with it and is held back, and the
    // button is not live: a wait that drew no card has settled nothing.
    request_close(&mut h);
    step_after(&mut h, 10.0);
    assert!(held_back(&h));
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(!asked_to_close(&h), "the button was not live");
    // From that frame on the card settles as ever: half its time on,
    // clicks and all, the button is still not live.
    let half = (SETTLE / f64::from(STEP)) as usize / 2;
    h.run_steps(half);
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(!asked_to_close(&h), "{half} frames after the wait");
    settle(&mut h);
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(asked_to_close(&h));
}

#[test]
fn a_quit_key_that_is_held_down_asks_nothing_of_the_card() {
    let dir = Folder::new("shell-parting-held");
    let (mut h, _) = fine_hall(&dir.0);
    // The press that closes the window: the key goes down, and stays
    // down through the wait for the engine and on.
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    parted(&mut h, refused());
    // What its repeats asked before the card was up comes with the
    // card's first frames, and is held back as anything is there.
    request_close(&mut h);
    h.step();
    assert!(held_back(&h));
    // With the card up its repeats ask nothing, at whatever rate the
    // system sends them: one in every frame for twice as long as the
    // card settles, then one every two seconds, which is longer than
    // any wait of the card's.
    for frame in 0..frames(2.0 * SETTLE) {
        let sent = repeat_quit_key(&mut h);
        assert!(
            !sent.contains(&egui::ViewportCommand::Close),
            "frame {frame}: {sent:?}"
        );
    }
    for round in 0..3 {
        h.run_steps(frames(2.0));
        let sent = repeat_quit_key(&mut h);
        assert!(
            !sent.contains(&egui::ViewportCommand::Close),
            "round {round}: {sent:?}"
        );
    }
    h.get_by_label(HEADING);
    assert!(h.state().parting.is_some());
    // Let go and pressed anew, the key asks what the close button asks,
    // and the card, long settled, lets the window go.
    h.input_mut().events.push(quit_key(false));
    h.step();
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
}

#[test]
fn only_the_repeats_of_the_close_keys_are_taken_out_of_a_frame() {
    let dir = Folder::new("shell-parting-held-other");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    settle(&mut h);
    // Q without Cmd is typing: held down, its repeat stays among the
    // frame's events.
    let typed = egui::Event::Key {
        key: egui::Key::Q,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    for _ in 0..2 {
        h.input_mut().events.push(typed.clone());
        h.step();
    }
    assert_eq!(h.ctx.input(|i| i.num_presses(egui::Key::Q)), 1);
    // So does the repeat of another key with Cmd, which closes nothing.
    for _ in 0..2 {
        h.input_mut().events.push(egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: CMD,
        });
        h.step();
    }
    assert_eq!(h.ctx.input(|i| i.num_presses(egui::Key::A)), 1);
    // Q with Cmd is the quit key: its repeat is gone before egui reads
    // it.
    assert!(!repeat_quit_key(&mut h).contains(&egui::ViewportCommand::Close));
    assert_eq!(h.ctx.input(|i| i.num_presses(egui::Key::Q)), 0);
}

#[test]
fn the_cards_button_answers_while_a_quit_key_is_held_down() {
    let dir = Folder::new("shell-parting-held-button");
    let (mut h, _) = fine_hall(&dir.0);
    press(&mut h, egui::Key::Q, CMD);
    parted(&mut h, refused());
    for _ in 0..frames(2.0 * SETTLE) {
        assert!(!repeat_quit_key(&mut h).contains(&egui::ViewportCommand::Close));
    }
    // The key asks nothing for as long as it is held, and the button
    // is the way out all the while.
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(asked_to_close(&h));
    // Once it is pressed nothing is held back, whatever asks: the
    // window asks to be closed until it has gone.
    request_close(&mut h);
    let sent = repeat_quit_key(&mut h);
    assert!(
        !sent.contains(&egui::ViewportCommand::CancelClose),
        "{sent:?}"
    );
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
}

#[test]
fn close_requests_in_quick_succession_are_held_back_one_and_all() {
    let dir = Folder::new("shell-parting-burst");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    // The close button pressed again and again from the wait on, five
    // times a second, for twice as long as the card settles: each
    // press is held back, also long after the card has settled.
    let apart = frames(0.2);
    for round in 0..frames(2.0 * SETTLE) / apart {
        h.run_steps(apart - 1);
        request_close(&mut h);
        h.step();
        assert!(held_back(&h), "round {round}");
    }
    h.get_by_label(HEADING);
    // The first press after a pause is an answer.
    h.run_steps(frames(BURST) + 1);
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
}

#[test]
fn a_close_request_a_second_after_one_held_back_lets_a_settled_card_go() {
    let dir = Folder::new("shell-parting-patient");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    // The close button once a second. The first press comes before the
    // card has settled and is held back; the second finds it settled,
    // and is the answer that the card's words promise.
    h.run_steps(frames(1.0) - 1);
    request_close(&mut h);
    h.step();
    assert!(held_back(&h));
    h.run_steps(frames(1.0) - 1);
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
}

#[test]
fn a_settled_card_lets_the_window_go_on_its_button() {
    let dir = Folder::new("shell-parting-button");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    settle(&mut h);
    assert!(h.state().parting.is_some() && !asked_to_close(&h));
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    // The window asks to be closed, and its last frames show the card
    // still, not the closing notice once more.
    assert!(asked_to_close(&h));
    h.get_by_label(HEADING);
    assert!(!painted(&h.output().shapes, CLOSING));
    // That request goes through, and what eframe calls next finds
    // nothing left to stop.
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
    let started = Instant::now();
    eframe::App::on_exit(h.state_mut(), None);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_settled_card_lets_the_window_go_on_a_close_request() {
    let dir = Folder::new("shell-parting-close");
    let (mut h, _) = fine_hall(&dir.0);
    parted(&mut h, refused());
    // Just before it has settled the request is still held back.
    let before = (SETTLE / f64::from(STEP)) as usize;
    h.run_steps(before);
    request_close(&mut h);
    h.step();
    assert!(held_back(&h), "{before} frames after the card came up");
    settle(&mut h);
    // The close button again, or the quit key: nothing is left to ask
    // about, so the request is not held back, and the card starts no
    // shutdown of its own.
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
    assert_eq!(h.state().job.waiting(), None);
    // The quit key makes a close request of its own, which comes with
    // the frame after its press and is not held back either.
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    request_close(&mut h);
    h.step();
    assert!(!held_back(&h));
}

#[test]
fn a_termination_signal_takes_the_card_away_while_it_settles() {
    let dir = Folder::new("shell-parting-signal");
    let (mut h, quit) = fine_hall(&dir.0);
    parted(&mut h, refused());
    h.run_steps(2);
    h.get_by_label(HEADING);
    quit.signal();
    // The request that the signal makes of the window is not held back.
    request_close(&mut h);
    h.step();
    assert!(h.state().parting.is_none());
    assert!(asked_to_close(&h) && !held_back(&h));
    h.step();
    assert!(h.query_by_label(HEADING).is_none());
}

#[test]
fn the_card_and_its_button_fit_the_smallest_window_with_the_longest_list() {
    let dir = Folder::new("shell-parting-fit");
    let path = studio_file(&dir.0);
    let shell = Shell::new(
        opened(&path, false),
        named(&dir.0, &path),
        QuitSignal::new(),
    );
    let mut h = Harness::builder()
        .with_size(egui::Vec2::from(crate::ui::MIN_SIZE))
        .build_ui_state(|ui, shell: &mut Shell| shell.frame(ui), shell);
    h.run_steps(2);
    // Twelve files, each cut short, with a stretch that is in none: more
    // than the list shows, so it counts the oldest.
    let cut = |n: usize| RecordingPart {
        path: dir.0.join(format!("show-{n}.mp4")),
        end: PartEnd::Interrupted(Some(RecordingEnd::Cut)),
        lost: Some("the disk is full".into()),
    };
    let parts: Vec<RecordingPart> = (1..=12).map(cut).collect();
    let files = recordings::lines(&parts);
    assert!(files.len() > recordings::MAX_ROWS, "{}", files.len());
    let long = "the output had not finished 8 s after it was told to; the end of the recording \
                may be missing";
    let farewell = Farewell {
        status: format!("Output failed: {long}"),
        failed: true,
        note: Some(format!("The recording had stopped: {long}.")),
        listed: true,
        files,
        open: false,
    };
    parted(&mut h, farewell.clone());
    h.run_steps(3);
    let screen = h.ctx.content_rect();
    for label in [HEADING, QUIT] {
        let rect = h.get_by_label(label).rect();
        assert!(
            screen.contains_rect(rect),
            "{label}: {rect:?} in {screen:?}"
        );
    }
    // And with a reason of any length, as ffmpeg's last lines can be:
    // the words scroll, and the button stays in reach.
    let endless = Farewell {
        status: format!("Output failed: {}", [long; 40].join(" / ")),
        ..farewell
    };
    parted(&mut h, endless);
    h.run_steps(3);
    for label in [HEADING, QUIT] {
        let rect = h.get_by_label(label).rect();
        assert!(
            screen.contains_rect(rect),
            "{label}: {rect:?} in {screen:?}"
        );
    }
}

/// Moves the recording in `dir` away from under its ffmpeg, once ffmpeg
/// has begun to write it. The show goes on as it was (ffmpeg writes into
/// the file it holds open), and the finish then cannot read the file's
/// end under its name: an end that needs a look.
fn moved(dir: &Path) {
    let file = dir.join("show.mp4");
    let deadline = Instant::now() + Duration::from_secs(20);
    // Not before ffmpeg holds it: it would make the file anew.
    while std::fs::metadata(&file).map_or(0, |m| m.len()) == 0 {
        assert!(Instant::now() < deadline, "ffmpeg never wrote its file");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::rename(&file, dir.join("moved.mp4")).unwrap();
}

/// Closes the window as the operator does during a show: the close
/// button, the confirming button of the question it brings, the frame
/// that says the window is closing, and the one that shuts the engine
/// down.
fn close_confirmed(h: &mut Harness<'_, Shell>) {
    request_close(h);
    h.run_steps(3);
    h.get_by_label(Question::Close.confirm()).click();
    h.step();
    assert!(asked_to_close(h));
    request_close(h);
    h.step();
    assert!(h.state().leaving && h.state().running());
    assert!(painted(&h.output().shapes, CLOSING));
    h.step();
    assert!(!h.state().running(), "the engine was shut down");
}

/// A window on the studio in `dir` that records into it, with the
/// engine's handle and the signal that closes the window. `None` where
/// ffmpeg is missing.
fn on_air(dir: &Path) -> Option<(Harness<'static, Shell>, ac_engine::EngineHandle, QuitSignal)> {
    on_air_drawn(dir, false)
}

/// [`on_air`], every frame drawn in two passes when `twice`.
fn on_air_drawn(
    dir: &Path,
    twice: bool,
) -> Option<(Harness<'static, Shell>, ac_engine::EngineHandle, QuitSignal)> {
    if !can_record() {
        return None;
    }
    let (mut h, quit) = hall_drawn(dir, twice);
    let handle = app(&mut h).handle();
    delivering(&handle);
    recording(&handle, dir);
    Some((h, handle, quit))
}

#[test]
fn a_show_that_ended_well_lets_the_window_go_at_once() {
    let dir = Folder::new("shell-farewell-clean");
    let Some((mut h, handle, _)) = on_air(&dir.0) else {
        return;
    };
    h.run_steps(2);
    close_confirmed(&mut h);
    // The shutdown finished the recording, and nothing of that needs a
    // look: the window asks to be closed in the very frame, behind its
    // closing notice, and no card comes up.
    let last = handle.snapshot();
    assert_eq!(last.output.state, OutputState::Finished);
    assert_eq!(last.output.finish_note, None);
    assert!(h.state().parting.is_none());
    assert!(asked_to_close(&h));
    assert!(painted(&h.output().shapes, CLOSING));
    h.run_steps(2);
    assert!(h.query_by_label(HEADING).is_none());
    assert!(asked_to_close(&h));
}

#[test]
fn a_show_whose_file_needs_a_look_keeps_the_window_up_until_its_button() {
    let dir = Folder::new("shell-farewell-card");
    let Some((mut h, _, _)) = on_air(&dir.0) else {
        return;
    };
    moved(&dir.0);
    h.run_steps(2);
    close_confirmed(&mut h);
    // The frame that shut the engine down does not ask the window to
    // close: it stays, on the card, without the closing notice.
    assert!(h.state().parting.is_some());
    assert!(!asked_to_close(&h));
    // The next frame comes as much later as the shutdown took, with
    // what was pressed meanwhile: held back, and the button not live.
    request_close(&mut h);
    step_after(&mut h, 12.0);
    assert!(held_back(&h));
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(!asked_to_close(&h), "the button was not live");
    h.run_steps(3);
    assert!(!asked_to_close(&h), "the window stays up");
    assert!(!painted(&h.output().shapes, CLOSING));
    h.get_by_label(HEADING);
    h.get_by_label_contains("Output failed: ");
    h.get_by_label_contains("show.mp4: could not be checked");
    h.get_by_label(format!("In {}", dir.0.display()).as_str());
    assert!(!h.state().running() && !h.state().picking());
    // Its one button lets the window go, once the card has settled.
    settle(&mut h);
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(asked_to_close(&h));
    h.get_by_label(HEADING);
    assert!(!painted(&h.output().shapes, CLOSING));
}

#[test]
fn a_form_left_open_is_gone_when_the_card_comes_up() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-farewell-form");
    let (mut h, _) = fine_hall(&dir.0);
    let handle = app(&mut h).handle();
    delivering(&handle);
    // The form opens while nothing is on air, and is left open while the
    // recording starts behind it.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    assert!(h.state().settings.is_some());
    recording(&handle, &dir.0);
    moved(&dir.0);
    h.run_steps(2);
    close_confirmed(&mut h);
    // The card stands alone: a form over nothing would lie on it.
    assert!(h.state().parting.is_some());
    assert!(h.state().settings.is_none());
    h.run_steps(2);
    h.get_by_label(HEADING);
    assert!(h.query_by_label(settings::APPLY).is_none());
    assert!(!asked_to_close(&h));
}

#[test]
fn a_stop_that_ended_just_before_the_close_still_gets_its_word() {
    let dir = Folder::new("shell-farewell-stopped");
    let Some((mut h, handle, _)) = on_air(&dir.0) else {
        return;
    };
    moved(&dir.0);
    h.run_steps(2);
    // The operator presses Stop and closes the window at once. The
    // finish comes before any frame shows it.
    handle.send(EngineCommand::StopOutput).unwrap();
    let failed = |s: &ac_engine::EngineSnapshot| matches!(s.output.state, OutputState::Failed(_));
    let ended = handle.wait_until(Duration::from_secs(20), failed);
    assert!(ended.is_some(), "the finish could not read the file");
    // Nothing is live, so the close is not asked about: the notice, the
    // shutdown, which ends no session.
    request_close(&mut h);
    h.step();
    assert!(h.state().leaving && painted(&h.output().shapes, CLOSING));
    h.step();
    assert!(!h.state().running(), "the engine was shut down");
    // The window stays up on the card all the same: nobody has read how
    // that Stop came out.
    assert!(h.state().parting.is_some());
    h.run_steps(2);
    h.get_by_label(HEADING);
    h.get_by_label_contains("Output failed: ");
    h.get_by_label_contains("show.mp4: could not be checked");
    assert!(!asked_to_close(&h));
}

#[test]
fn a_termination_signal_takes_the_window_away_without_a_farewell_card() {
    let dir = Folder::new("shell-farewell-signal");
    let Some((mut h, handle, quit)) = on_air(&dir.0) else {
        return;
    };
    moved(&dir.0);
    h.run_steps(2);
    // The signal closes the window without a question; its request is
    // held back once, for the closing notice.
    quit.signal();
    h.step();
    assert!(asked_to_close(&h));
    request_close(&mut h);
    h.step();
    assert!(h.state().leaving && painted(&h.output().shapes, CLOSING));
    request_close(&mut h);
    h.step();
    assert!(!h.state().running(), "the engine was shut down");
    // How the output ended would have kept the window, and is on stderr
    // and in the log; the window shows no card, not for a frame, and
    // goes.
    assert!(h.query_by_label(HEADING).is_none());
    let last = handle.snapshot();
    assert!(
        matches!(last.output.state, OutputState::Failed(_)),
        "{:?}",
        last.output.state
    );
    assert!(h.state().parting.is_none());
    assert!(asked_to_close(&h) && !held_back(&h));
    h.run_steps(2);
    assert!(h.query_by_label(HEADING).is_none());
}

#[test]
fn a_signal_takes_a_window_away_that_is_on_its_farewell_card() {
    let dir = Folder::new("shell-farewell-then-signal");
    let Some((mut h, _, quit)) = on_air(&dir.0) else {
        return;
    };
    moved(&dir.0);
    h.run_steps(2);
    close_confirmed(&mut h);
    settle(&mut h);
    h.get_by_label(HEADING);
    assert!(!asked_to_close(&h));
    quit.signal();
    h.step();
    assert!(h.state().parting.is_none());
    assert!(asked_to_close(&h));
}

#[test]
fn a_card_drawn_in_two_passes_settles_and_answers_as_one_drawn_in_one() {
    let dir = Folder::new("shell-parting-twice");
    let (mut h, _) = hall_drawn(&dir.0, true);
    // The key that closed the window is still down.
    press(&mut h, egui::Key::Q, CMD);
    parted(&mut h, refused());
    h.step();
    h.get_by_label(HEADING);
    request_close(&mut h);
    step_after(&mut h, 10.0);
    assert!(held_back(&h));
    // The card settles from that frame. From here on every frame has
    // one time for both of its passes, as eframe's frames have.
    let since = h.ctx.input(|i| i.time);
    let mut clock = since;
    while clock < since + SETTLE - 5.0 * f64::from(STEP) {
        step_timed(&mut h, &mut clock);
    }
    // Events are seen by the first pass alone, which is discarded: what
    // it did must hold. A repeat of the key asks nothing, and short of
    // its settling time the card's button is not live.
    h.input_mut().events.push(quit_key(true));
    step_timed(&mut h, &mut clock);
    assert!(!asked_to_close(&h), "a repeat asked");
    h.get_by_label(QUIT).click();
    step_timed(&mut h, &mut clock);
    step_timed(&mut h, &mut clock);
    assert!(clock < since + SETTLE);
    assert!(!asked_to_close(&h), "the button was not live");
    // Once that time is up a close request is not held back, and the
    // button lets the window go.
    while clock < since + SETTLE {
        step_timed(&mut h, &mut clock);
    }
    request_close(&mut h);
    step_timed(&mut h, &mut clock);
    assert!(!held_back(&h));
    h.get_by_label(QUIT).click();
    step_timed(&mut h, &mut clock);
    step_timed(&mut h, &mut clock);
    assert!(clock < since + SETTLE + 5.0 * f64::from(STEP));
    assert!(asked_to_close(&h));
    h.get_by_label(HEADING);
}

#[test]
fn a_window_drawn_in_two_passes_closes_on_a_show_as_one_drawn_in_one() {
    let dir = Folder::new("shell-farewell-twice");
    let Some((mut h, handle, _)) = on_air_drawn(&dir.0, true) else {
        return;
    };
    moved(&dir.0);
    h.run_steps(2);
    // The question, its answer, the closing notice and the shutdown,
    // each in a frame of two passes: the engine is shut down once, in
    // the frame after the notice.
    close_confirmed(&mut h);
    let last = handle.snapshot();
    assert!(!last.running);
    assert!(matches!(last.output.state, OutputState::Failed(_)));
    assert!(h.state().parting.is_some());
    assert!(!asked_to_close(&h));
    request_close(&mut h);
    step_after(&mut h, 12.0);
    assert!(held_back(&h));
    h.get_by_label(HEADING);
    h.get_by_label_contains("show.mp4: could not be checked");
    settle(&mut h);
    h.get_by_label(QUIT).click();
    h.run_steps(2);
    assert!(asked_to_close(&h));
    assert!(!painted(&h.output().shapes, CLOSING));
}
