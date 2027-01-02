//! Leaving a form that is open over a running studio: a click beside it
//! and Escape close a form that was only looked at, and do nothing to one
//! that holds changes, which only its own Cancel gives up.

use super::*;

/// A point of the window beside any form: near its top left corner, on the
/// dimmed console.
pub(super) const BESIDE: egui::Pos2 = egui::pos2(8.0, 8.0);

/// Clicks the window at `at` as a mouse does, the press and the release
/// each on a frame of their own, and draws two frames more.
pub(super) fn click_at(h: &mut Harness<'_, Shell>, at: egui::Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
}

/// Presses Escape and draws two frames more.
pub(super) fn escape(h: &mut Harness<'_, Shell>) {
    press(h, egui::Key::Escape, egui::Modifiers::NONE);
    h.run_steps(2);
}

/// Opens the Settings panel from the console's header.
fn open_settings(h: &mut Harness<'_, Shell>) {
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    assert!(h.state().settings.is_some());
}

/// Opens the source picker from the console's header.
fn open_sources(h: &mut Harness<'_, Shell>) {
    h.get_by_label(header::SOURCES).click();
    h.run_steps(2);
    assert!(h.state().picking());
}

#[test]
fn a_form_that_was_only_looked_at_closes_on_escape_and_on_a_click_beside_it() {
    let dir = Folder::new("shell-unsaved-none");
    let (mut h, path) = hall(&dir.0);
    let before = std::fs::read_to_string(&path).unwrap();
    open_settings(&mut h);
    assert!(!h.state().settings.as_ref().unwrap().edited());
    escape(&mut h);
    assert!(h.state().settings.is_none(), "Escape closes it");
    open_settings(&mut h);
    click_at(&mut h, BESIDE);
    assert!(h.state().settings.is_none(), "a click beside it closes it");
    // The picker goes the same way.
    open_sources(&mut h);
    assert!(!h.state().picker.as_ref().unwrap().edited());
    escape(&mut h);
    assert!(!h.state().picking(), "Escape closes it");
    open_sources(&mut h);
    click_at(&mut h, BESIDE);
    assert!(!h.state().picking(), "a click beside it closes it");
    assert!(h.state().running());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    h.state_mut().shutdown();
}

#[test]
fn settings_with_unsaved_changes_are_left_only_by_their_own_buttons() {
    let dir = Folder::new("shell-unsaved-settings");
    let (mut h, path) = hall(&dir.0);
    let before = std::fs::read_to_string(&path).unwrap();
    open_settings(&mut h);
    let stream = "rtmp://new.example/app/new-key";
    {
        let panel = h.state_mut().settings.as_mut().unwrap();
        panel.output.fps = 25;
        panel.output.stream = stream.into();
        assert!(panel.edited());
    }
    h.run_steps(2);
    // Neither Escape nor a click that misses the form throws the changes
    // away, however often.
    for _ in 0..2 {
        escape(&mut h);
        click_at(&mut h, BESIDE);
    }
    let panel = h.state().settings.as_ref().expect("the form stays open");
    assert_eq!(panel.output.fps, 25);
    assert_eq!(panel.output.stream, stream);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    // A field that cannot be applied as it stands is a change all the
    // same.
    h.state_mut().settings.as_mut().unwrap().output.stream = "not an address".into();
    h.run_steps(2);
    assert!(h.state().settings.as_ref().unwrap().settings().is_err());
    escape(&mut h);
    click_at(&mut h, BESIDE);
    assert!(h.state().settings.is_some(), "the form stays open");
    // Its own Cancel gives them up: the form opens again on what the
    // studio file reads.
    h.get_by_label(settings::CANCEL).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none());
    open_settings(&mut h);
    let panel = h.state().settings.as_ref().unwrap();
    assert_eq!(panel.output.fps, 30);
    assert!(!panel.edited());
    // Changed and changed back, nothing is unsaved, so Escape closes it.
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 30;
    h.run_steps(2);
    escape(&mut h);
    assert!(h.state().settings.is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    h.state_mut().shutdown();
}

#[test]
fn sources_with_unsaved_changes_are_left_only_by_their_own_buttons() {
    let dir = Folder::new("shell-unsaved-sources");
    let (mut h, path) = hall(&dir.0);
    let before = std::fs::read_to_string(&path).unwrap();
    open_sources(&mut h);
    let typed = dir.0.join("clip.mp4").display().to_string();
    h.state_mut().picker.as_mut().unwrap().path = typed.clone();
    h.run_steps(2);
    for _ in 0..2 {
        escape(&mut h);
        click_at(&mut h, BESIDE);
    }
    let picker = h.state().picker.as_ref().expect("the form stays open");
    assert_eq!(picker.path, typed);
    assert!(picker.edited());
    h.get_by_label(CANCEL).click();
    h.run_steps(2);
    assert!(!h.state().picking());
    assert!(h.state().running());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    h.state_mut().shutdown();
}

#[test]
fn a_change_that_was_applied_leaves_nothing_unsaved_behind() {
    let dir = Folder::new("shell-unsaved-applied");
    let (mut h, path) = hall(&dir.0);
    open_settings(&mut h);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none(), "{:?}", h.state());
    assert!(std::fs::read_to_string(&path).unwrap().contains("fps = 25"));
    // The form opens on what was applied, and closes like one that was
    // only looked at.
    open_settings(&mut h);
    assert!(!h.state().settings.as_ref().unwrap().edited());
    escape(&mut h);
    assert!(h.state().settings.is_none());
    h.state_mut().shutdown();
}
