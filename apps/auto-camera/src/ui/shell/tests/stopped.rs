//! A change applied over a running studio that leaves none running: the
//! changed studio does not start, and the studio as it was does not start
//! again either. The window is on its trouble card, with both reasons and
//! every way out.

use super::*;
use crate::ui::shell::trouble::{
    AS_BEFORE, FILE_AS_BEFORE, FRESH, NOT_STARTED, SHOW_NOT_KEPT, STOPPED, TRY_AGAIN, WITH_CHANGE,
};
use ac_engine::{DetectorSettings, SidecarSettings};

/// What the stand-in detector program is: a script that reads what it is
/// sent and never answers, and ends when the engine lets go of it.
const SCRIPT: &str = "while read -r line; do :; done\n";

/// A window on a studio like [`hall`]'s whose detector runs in a process
/// of its own, the script [`SCRIPT`]: the engine starts only while the
/// script is there. Returns the window, the studio file and the script.
pub(super) fn hall_with_a_program(dir: &Path) -> (Harness<'static, Shell>, PathBuf, PathBuf) {
    let script = dir.join("detector.sh");
    std::fs::write(&script, SCRIPT).unwrap();
    let path = studio_file(dir);
    let mut config = StudioConfig::load_with_warnings(&path).unwrap().config;
    let command = ["/bin/sh".to_owned(), script.display().to_string()];
    config.detector = DetectorSettings::Sidecar(SidecarSettings::new(command));
    let text = format!("{COMMENT}{}", toml::to_string(&config).unwrap());
    std::fs::write(&path, text).unwrap();
    let shell = Shell::new(opened(&path, false), named(dir, &path), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    (h, path, script)
}

/// Why an engine does not start once `script` has gone.
fn gone(script: &Path) -> String {
    format!(
        "detector sidecar: detector.command[1]: not found: {}",
        script.display()
    )
}

#[test]
fn a_change_that_leaves_no_studio_running_puts_the_window_on_its_card() {
    let dir = Folder::new("shell-stopped-both");
    let (mut h, path, script) = hall_with_a_program(&dir.0);
    operate(&mut h);
    operated(&mut h);
    let before = std::fs::read_to_string(&path).unwrap();
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    // What the studio runs on goes while it runs.
    std::fs::remove_file(&script).unwrap();
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(4);
    // Neither the changed studio nor the old one started: the window is on
    // the card, with no form left standing over nothing.
    assert!(!h.state().running());
    assert!(h.state().settings.is_none() && !h.state().picking());
    assert_eq!(h.state().title(), "Auto Camera");
    h.get_by_label(NOT_STARTED);
    h.get_by_label_contains(STOPPED);
    h.get_by_label_contains(FILE_AS_BEFORE);
    h.get_by_label_contains(SHOW_NOT_KEPT);
    // Both reasons, each under its own name.
    let trouble = h.state().trouble.clone().expect("the card");
    let reason = gone(&script);
    assert_eq!(
        trouble.detail(),
        format!("{WITH_CHANGE}{reason}\n{AS_BEFORE}{reason}")
    );
    h.get_by_label_contains(WITH_CHANGE);
    h.get_by_label_contains(AS_BEFORE);
    for way in [header::SOURCES, header::SETTINGS, FRESH, TRY_AGAIN] {
        h.get_by_label(way);
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

    // The way on is in the window: Settings… turns the detector off, and
    // the studio runs.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(3);
    assert_eq!(h.state().title(), "Auto Camera · Settings");
    h.state_mut().settings.as_mut().unwrap().detector.choice = Detector::Off;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(h.state().trouble.is_none() && h.state().settings.is_none());
    assert!(h.query_by_label(NOT_STARTED).is_none());
    let now = setup::current_settings(&std::fs::read_to_string(&path).unwrap(), &dir.0);
    assert_eq!(now.detector, Detector::Off);
    h.state_mut().shutdown();
}

#[test]
fn each_reason_is_told_apart_and_another_try_starts_the_studio_once_it_can() {
    let dir = Folder::new("shell-stopped-reasons");
    let (mut h, path, script) = hall_with_a_program(&dir.0);
    // Behind the window the studio file comes to name another program,
    // which is not there, and the one the running studio started on goes:
    // the changed studio and the studio as it was fail on different things.
    let other = dir.0.join("other.sh");
    let named = std::fs::read_to_string(&path).unwrap();
    let named = named.replace("detector.sh", "other.sh");
    std::fs::write(&path, &named).unwrap();
    std::fs::remove_file(&script).unwrap();
    let mut wanted = setup::current_settings(&named, &dir.0);
    wanted.output.fps = 25;
    let ctx = h.ctx.clone();
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(!h.state().running());
    let trouble = h.state().trouble.clone().expect("the card");
    let (changed, before) = (gone(&other), gone(&script));
    assert_ne!(changed, before);
    assert_eq!(
        trouble.detail(),
        format!("{WITH_CHANGE}{changed}\n{AS_BEFORE}{before}")
    );
    // What goes to the log names both too, and the file is as it was.
    assert!(why.contains(&changed) && why.contains(&before), "{why}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), named);
    h.run_steps(2);
    h.get_by_label(NOT_STARTED);

    // The program the file names comes to be there (a drive plugged in
    // again): another try starts the studio.
    std::fs::write(&other, SCRIPT).unwrap();
    h.get_by_label(TRY_AGAIN).click();
    h.run_steps(3);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(h.state().trouble.is_none());
    assert!(h.query_by_label(NOT_STARTED).is_none());
    h.state_mut().shutdown();
}
