//! How the output ended stays on the Output card across a restart of
//! the engine: a change applied in Settings, and another after it, and a
//! change that did not start, after which the old studio runs again. The
//! operator's next Start takes it away, as it does in an engine that was
//! never restarted.

use super::live::{can_record, delivering, recording, stopped};
use super::muted::apply_fps;
use super::*;
use ac_engine::{OutputState, OutputView};

/// Records a moment of show into `dir` with the studio that runs, stops,
/// and gives the output as its engine then shows it.
fn a_show(h: &mut Harness<'_, Shell>, dir: &Path) -> OutputView {
    let handle = app(h).handle();
    delivering(&handle);
    recording(&handle, dir);
    stopped(&handle);
    h.run_steps(2);
    handle.snapshot().output.clone()
}

/// The two lines the Output card has of `ended` alone: where the output
/// went, and how many frames it was given.
fn lines(ended: &OutputView) -> [String; 2] {
    let file = ended.record_path.as_ref().expect("it recorded");
    [
        file.display().to_string(),
        format!("{} frames pushed", ended.frames_pushed),
    ]
}

/// Asserts that the Output card shows each of `lines`, or none of them.
fn card_has(h: &Harness<'_, Shell>, lines: &[String; 2], shown: bool) {
    for line in lines {
        let found = h.query_by_label(line).is_some();
        assert_eq!(found, shown, "{line:?}");
    }
}

#[test]
fn an_apply_keeps_what_the_output_card_says_of_the_show_that_ended() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-recalled");
    let (mut h, _path) = hall(&dir.0);
    let ended = a_show(&mut h, &dir.0);
    assert_eq!(ended.state, OutputState::Finished);
    assert_eq!(
        ended.record_path.as_deref(),
        Some(dir.0.join("show.mp4").as_path())
    );
    let said = lines(&ended);
    card_has(&h, &said, true);
    let old = app(&mut h).handle();
    apply_fps(&mut h, 25);
    assert!(!old.snapshot().running, "the old engine was stopped");
    // The engine that runs now has had no output of its own, and the
    // card says of the show what it said before.
    let new = app(&mut h).handle();
    delivering(&new);
    h.run_steps(2);
    assert_eq!(new.snapshot().output.state, OutputState::Idle);
    assert!(new.snapshot().output.record_path.is_none());
    card_has(&h, &said, true);
    // So it does after a second change.
    apply_fps(&mut h, 30);
    assert!(!new.snapshot().running, "that engine was stopped too");
    h.run_steps(2);
    card_has(&h, &said, true);
    // The next Start is a new show's: its file, and its own count.
    let newest = app(&mut h).handle();
    delivering(&newest);
    recording(&newest, &dir.0);
    h.run_steps(2);
    let running = newest.snapshot().output.clone();
    assert_eq!(
        running.record_path.as_deref(),
        Some(dir.0.join("show-2.mp4").as_path()),
        "beside the first, which is kept"
    );
    assert!(h.query_by_label(&said[0]).is_none(), "the old file's line");
    h.get_by_label(&lines(&running)[0]);
    stopped(&newest);
    h.state_mut().shutdown();
}

#[test]
fn a_change_that_does_not_start_leaves_the_old_studio_saying_how_its_output_ended() {
    if !can_record() {
        return;
    }
    let dir = Folder::new("shell-recalled-failed");
    let (mut h, path) = hall(&dir.0);
    let ended = a_show(&mut h, &dir.0);
    let said = lines(&ended);
    card_has(&h, &said, true);
    let old = app(&mut h).handle();
    let before = std::fs::read_to_string(&path).unwrap();
    let ctx = h.ctx.clone();
    // A detector whose program is not installed loads as a config but
    // does not start: the old studio is started again.
    let wanted = setup::Settings {
        detector: Detector::Sam,
        ..setup::current_settings(&before, &dir.0)
    };
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(why.ends_with("the studio runs as it was."), "{why}");
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert!(h.state().running());
    let again = app(&mut h).handle();
    delivering(&again);
    h.run_steps(2);
    assert_eq!(again.snapshot().output.state, OutputState::Idle);
    card_has(&h, &said, true);
    h.state_mut().shutdown();
}

#[test]
fn a_studio_whose_output_never_ran_has_nothing_of_it_after_an_apply() {
    let dir = Folder::new("shell-recalled-nothing");
    let (mut h, _path) = hall(&dir.0);
    let old = app(&mut h).handle();
    delivering(&old);
    h.run_steps(2);
    assert!(h.query_by_label_contains("frames pushed").is_none());
    apply_fps(&mut h, 25);
    h.run_steps(2);
    assert!(h.query_by_label_contains("frames pushed").is_none());
    assert_eq!(
        app(&mut h).handle().snapshot().output.state,
        OutputState::Idle
    );
    h.state_mut().shutdown();
}
