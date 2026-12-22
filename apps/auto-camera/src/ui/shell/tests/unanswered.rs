//! Tests of a change asked for while the engine does not answer: the
//! studio is left running with what the operator built in it, and nothing
//! is written, until the engine answers again.

use super::*;
use crate::testing::Holdable;

/// A window on the hall's studio file, written into `dir`, whose engine
/// runs on `clock`; with the file's path.
pub(super) fn hall_on(dir: &Path, clock: Arc<Holdable>) -> (Harness<'static, Shell>, PathBuf) {
    let path = studio_file(dir);
    let setup = Setup {
        options: Some(EngineOptions {
            clock,
            ..EngineOptions::default()
        }),
        ..named(dir, &path)
    };
    let shell = Shell::new(opened(&path, false), setup, QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    (h, path)
}

#[test]
fn a_studio_that_does_not_answer_is_left_running_with_what_the_operator_did() {
    let dir = Folder::new("shell-unanswered");
    let clock = Arc::new(Holdable::default());
    let (mut h, path) = hall_on(&dir.0, clock.clone());
    operate(&mut h);
    operated(&mut h);
    let before = std::fs::read_to_string(&path).unwrap();
    let engine = app(&mut h).handle();
    app(&mut h).wait_for_show(Duration::from_millis(300));
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    h.run_steps(2);
    // The engine hangs, and the operator presses Apply.
    clock.hold(true);
    let hung = engine.snapshot();
    assert!(hung.running);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(4);
    // Nothing was written and nothing stopped: the form is still open and
    // says why, and the engine behind it is the one that ran before.
    assert!(h.state().settings.is_some(), "the form stays open");
    h.get_by_label(restart::SILENT);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(h.state().running());
    assert!(engine.snapshot().running, "the engine was not stopped");
    assert!(
        h.query_by_label_contains(restart::NOT_CARRIED).is_none(),
        "nothing was lost, so nothing says so"
    );
    // Let go, the same engine runs on with what the operator built.
    clock.hold(false);
    let snap = engine
        .wait_until(Duration::from_secs(10), |s| s.tick > hung.tick)
        .expect("the engine runs on");
    assert_eq!(snap.queries.len(), 2);
    assert_eq!(snap.director.mode, DirectorMode::Auto);
    // Asked again, the change is applied, and all of it is carried over.
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none(), "{:?}", h.state());
    assert!(std::fs::read_to_string(&path).unwrap().contains("fps = 25"));
    operated(&mut h);
    assert_eq!(app(&mut h).console_mut().output_form().rtmp_url, TYPED);
    assert!(h.query_by_label_contains(restart::NOT_CARRIED).is_none());
    let stopped = engine.wait_until(Duration::from_secs(10), |s| !s.running);
    assert!(stopped.is_some(), "the engine it replaced was stopped");
    h.state_mut().shutdown();
}
