//! A studio whose output is live is not restarted from the window: no
//! form opens over it, and a change is not applied to it, whatever the
//! frame that drew the buttons knew.

use super::*;
use crate::ui::shell::forms::{SETTINGS_HELD, SOURCES_HELD};
use ac_engine::{EngineHandle, OutputState};

/// Whether these tests can run: they record, which takes ffmpeg.
pub(super) fn can_record() -> bool {
    let can = crate::testing::have("ffmpeg") && crate::testing::have("ffprobe");
    if !can {
        eprintln!("skipped: ffmpeg is not installed");
    }
    can
}

/// Waits until the studio's source delivers frames, which an output needs
/// before it starts.
pub(super) fn delivering(handle: &EngineHandle) {
    handle
        .wait_until(Duration::from_secs(10), |s| {
            s.shots.first().is_some_and(|w| w.available)
        })
        .expect("the source delivers frames");
}

/// The command that starts a recording into `dir`.
fn record(dir: &Path) -> EngineCommand {
    EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(dir.join("show.mp4")),
    }
}

/// Starts a recording into `dir` and waits until it runs.
pub(super) fn recording(handle: &EngineHandle, dir: &Path) {
    handle.send(record(dir)).unwrap();
    handle
        .wait_until(Duration::from_secs(20), |s| {
            s.output.state == OutputState::Running
        })
        .expect("the recording runs");
}

/// Stops the output and waits until the recording is finished.
pub(super) fn stopped(handle: &EngineHandle) {
    handle.send(EngineCommand::StopOutput).unwrap();
    handle
        .wait_until(Duration::from_secs(20), |s| {
            s.output.state == OutputState::Finished
        })
        .expect("the output stops");
}

#[test]
fn a_change_is_not_applied_to_an_output_that_went_live_behind_the_form() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-live-apply");
    let (mut h, path) = hall(&dir.0);
    let handle = app(&mut h).handle();
    delivering(&handle);
    let before = std::fs::read_to_string(&path).unwrap();
    // The form opens while nothing is on air, and is left open.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    // The recording starts behind it (the output's own restart does this
    // without anyone at the window).
    recording(&handle, &dir.0);
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    // The form grows by the reason's line: let it settle.
    h.run_steps(4);
    assert!(h.state().settings.is_some(), "the form stays open");
    h.get_by_label_contains(restart::LIVE);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    // The same engine records on.
    let seen = handle.snapshot();
    assert!(seen.running);
    handle
        .wait_until(Duration::from_secs(10), |s| {
            s.output.frames_pushed > seen.output.frames_pushed
        })
        .expect("the recording goes on");
    // Once the output is stopped, the same Apply goes through.
    stopped(&handle);
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none(), "{:?}", h.state());
    assert!(std::fs::read_to_string(&path).unwrap().contains("fps = 25"));
    assert!(!handle.snapshot().running, "the old engine was replaced");
    assert!(h.state().running());
    h.state_mut().shutdown();
}

#[test]
fn a_start_still_on_its_way_to_the_engine_stops_the_change() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-live-race");
    let (mut h, path) = hall(&dir.0);
    let handle = app(&mut h).handle();
    delivering(&handle);
    let before = std::fs::read_to_string(&path).unwrap();
    let mut wanted = setup::current_settings(&before, &dir.0);
    wanted.output.fps = 25;
    let ctx = h.ctx.clone();
    // Start was pressed, and the change is applied before the engine has
    // shown that the output is starting.
    let _started = handle.post(record(&dir.0));
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert_eq!(why, restart::LIVE);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let snap = handle.snapshot();
    assert!(snap.running, "the engine was left running");
    assert!(close_guard::output_live(&snap), "{:?}", snap.output.state);
    stopped(&handle);
    h.state_mut().shutdown();
}

#[test]
fn a_press_while_the_output_is_live_opens_nothing_and_says_why() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-live-press");
    let (mut h, _) = hall(&dir.0);
    let handle = app(&mut h).handle();
    delivering(&handle);
    recording(&handle, &dir.0);
    let ctx = h.ctx.clone();
    // A press that a frame drawn before the recording let through.
    h.state_mut().pressed(true, false, &ctx);
    assert!(!h.state().picking());
    h.run_steps(2);
    h.get_by_label_contains(SOURCES_HELD);
    h.state_mut().pressed(false, true, &ctx);
    assert!(h.state().settings.is_none());
    h.run_steps(2);
    h.get_by_label_contains(SETTINGS_HELD);
    // With the output stopped, the same press opens the form.
    stopped(&handle);
    h.state_mut().pressed(false, true, &ctx);
    assert!(h.state().settings.is_some());
    h.state_mut().shutdown();
}

#[test]
fn a_press_while_a_form_is_open_is_dropped() {
    let dir = Folder::new("shell-press-over-form");
    let (mut h, _) = hall(&dir.0);
    let ctx = h.ctx.clone();
    h.state_mut().pressed(false, true, &ctx);
    assert!(h.state().settings.is_some());
    h.state_mut().pressed(true, false, &ctx);
    assert!(!h.state().picking(), "one form at a time");
    // No press at all opens nothing.
    h.state_mut().close_forms();
    h.state_mut().pressed(false, false, &ctx);
    assert!(h.state().settings.is_none() && !h.state().picking());
    h.state_mut().shutdown();
}
