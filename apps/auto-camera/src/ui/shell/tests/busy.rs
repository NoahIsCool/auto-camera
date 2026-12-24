//! Tests of the word the window says before it stops answering: the frame
//! in which a restart is asked for only announces it, and the next one
//! does it.

use super::*;
use crate::ui::shell::busy::{MOMENT, RESTARTING, STARTING, painted};
use crate::ui::shell::trouble::{NOT_OPENED, TRY_AGAIN};

/// Whether the last frame painted the notice `text`, for the eye and not
/// only into the accessibility tree.
fn says(h: &Harness<'_, Shell>, text: &str) -> bool {
    painted(&h.output().shapes, text)
}

/// Whether the last frame holds `text` somewhere, painted or not.
fn holds(h: &Harness<'_, Shell>, text: &str) -> bool {
    h.query_by_label(text).is_some()
}

#[test]
fn a_change_over_a_running_studio_is_announced_a_frame_before_it_is_made() {
    let dir = Folder::new("shell-busy-apply");
    let (mut h, path) = hall(&dir.0);
    let before = std::fs::read_to_string(&path).unwrap();
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    h.run_steps(2);
    assert!(!says(&h, RESTARTING));
    h.get_by_label(settings::APPLY).click();
    // The frame the press lands in says what is about to happen, over the
    // form, and asks for the next one. Nothing has been done yet.
    h.step();
    assert!(says(&h, RESTARTING) && says(&h, MOMENT));
    assert!(h.ctx.has_requested_repaint());
    assert!(h.state().job.waits() && h.state().settings.is_some());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let old = app(&mut h).handle();
    assert!(old.snapshot().running, "the studio runs on meanwhile");
    // The next frame does it, and draws what came of it.
    h.step();
    assert!(!says(&h, RESTARTING), "the notice goes with the work");
    assert!(!h.state().job.waits() && h.state().settings.is_none());
    assert!(std::fs::read_to_string(&path).unwrap().contains("fps = 25"));
    assert!(h.state().running());
    let stopped = old.wait_until(Duration::from_secs(10), |s| !s.running);
    assert!(stopped.is_some(), "the engine that ran before was stopped");
    h.state_mut().shutdown();
}

#[test]
fn a_first_studio_and_another_try_say_that_the_studio_is_starting() {
    // The first run's picker: no studio runs, so none is restarted.
    let dir = Folder::new("shell-busy-first");
    let studio = dir.0.join("default.toml");
    let mut h = harness(Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new()));
    h.run_steps(2);
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.step();
    assert!(says(&h, STARTING) && !says(&h, RESTARTING));
    assert!(!h.state().running() && h.state().picking());
    assert!(!studio.exists(), "nothing is written yet");
    h.step();
    assert!(
        h.state().running() && !says(&h, STARTING),
        "{:?}",
        h.state()
    );
    assert!(studio.exists());
    h.state_mut().shutdown();

    // Try again on the trouble card starts an engine too.
    let dir = Folder::new("shell-busy-retry");
    let path = studio_file(&dir.0);
    let good = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, "this is = = not a studio\n").unwrap();
    let setup = named(&dir.0, &path);
    let error = load(&setup.launch, None, setup.shows.clone()).expect_err("it does not load");
    let mut h = harness(Shell::new(Start::Unloaded(error), setup, QuitSignal::new()));
    h.run_steps(2);
    std::fs::write(&path, good).unwrap();
    h.get_by_label(TRY_AGAIN).click();
    h.step();
    assert!(says(&h, STARTING));
    // The card is still what the window is on, under the notice.
    assert!(holds(&h, NOT_OPENED) && !h.state().running());
    h.step();
    assert!(h.state().running(), "{:?}", h.state());
    assert!(!says(&h, STARTING) && !holds(&h, NOT_OPENED));
    h.state_mut().shutdown();
}

#[test]
fn a_change_that_fails_shows_its_reason_in_the_form_once_the_notice_has_gone() {
    let dir = Folder::new("shell-busy-fails");
    let (mut h, path) = hall(&dir.0);
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    // The file is spoilt behind the form's back.
    let spoilt = "this is = = not a studio\n";
    std::fs::write(&path, spoilt).unwrap();
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.step();
    assert!(says(&h, RESTARTING));
    assert!(h.query_by_label_contains("not valid TOML").is_none());
    // The frame that tries it draws the form again, with why it failed.
    h.step();
    assert!(!says(&h, RESTARTING) && !h.state().job.waits());
    h.get_by_label_contains("not valid TOML");
    assert!(h.state().settings.is_some() && h.state().running());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), spoilt);
    h.state_mut().shutdown();
}

#[test]
fn a_window_that_is_closing_does_not_start_what_it_announced() {
    let dir = Folder::new("shell-busy-quit");
    let studio = dir.0.join("default.toml");
    let quit = QuitSignal::new();
    let mut h = harness(Shell::new(Start::Picker, setup(&dir.0), quit.clone()));
    h.run_steps(2);
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.step();
    assert!(says(&h, STARTING) && h.state().job.waits());
    // The termination signal comes before the frame that would do it.
    quit.signal();
    h.step();
    assert!(asked(&h).contains(&egui::ViewportCommand::Close));
    assert!(!h.state().job.waits() && !h.state().running());
    assert!(!studio.exists(), "nothing was written");
}

#[test]
fn a_frame_drawn_twice_neither_does_the_job_early_nor_loses_the_notice() {
    let dir = Folder::new("shell-busy-passes");
    let studio = dir.0.join("default.toml");
    let shell = Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new());
    // A window that throws away the pass in which a job is asked for and
    // draws the frame again at once, as egui does for a layout that had
    // to change: the second pass comes without the frame's input.
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui_state(
            |ui, (shell, again): &mut (Shell, bool)| {
                shell.frame(ui);
                if shell.job.waits() && std::mem::take(again) {
                    ui.ctx().request_discard("a layout that changed");
                }
            },
            (shell, true),
        );
    h.run_steps(2);
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().0.picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    let before = (h.ctx.cumulative_pass_nr(), h.ctx.cumulative_frame_nr());
    h.step();
    let passes = h.ctx.cumulative_pass_nr() - before.0;
    let frames = h.ctx.cumulative_frame_nr() - before.1;
    assert_eq!(passes, frames + 1, "one frame was drawn twice");
    assert!(!h.state().1, "the one that asked for the job");
    // The pass that is shown has the notice, though the press was in the
    // one thrown away, and the job still waits for the next frame.
    assert!(painted(&h.output().shapes, STARTING));
    let shell = &h.state().0;
    assert!(shell.job.waits() && !shell.running() && !studio.exists());
    h.step();
    let shell = &h.state().0;
    assert!(shell.running() && !shell.job.waits(), "{shell:?}");
    assert!(studio.exists() && !painted(&h.output().shapes, STARTING));
    h.state_mut().0.shutdown();
}
