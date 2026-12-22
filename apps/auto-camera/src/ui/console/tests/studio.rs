//! Window tests of the console's part in changing the studio: the header's
//! Sources and Settings buttons and when they are off, the Prompts panel's
//! line for a studio without a detector, and what the operator typed going
//! to the console of the studio that restarts.

use super::*;
use crate::ui::fixtures::preparing_snapshot;
use crate::ui::header::{SETTINGS, SOURCES};
use crate::ui::panels::NO_DETECTOR;

/// Whether Sources and Settings are off, in that order.
fn off(h: &Harness<'_, Window>) -> [bool; 2] {
    [SOURCES, SETTINGS].map(|button| h.get_by_label(button).accesskit_node().is_disabled())
}

#[test]
fn sources_and_settings_are_asked_for_once_each() {
    let mut h = window(snapshot());
    h.run_steps(2);
    h.get_by_label(SETTINGS).click();
    h.run_steps(2);
    assert!(h.state_mut().console.take_settings());
    assert!(!h.state_mut().console.take_settings(), "taken once");
    assert!(!h.state_mut().console.take_sources());
    h.get_by_label(SOURCES).click();
    h.run_steps(2);
    assert!(h.state_mut().console.take_sources());
    assert!(!h.state_mut().console.take_settings());
    assert!(sent(&mut h).is_empty(), "neither is an engine command");
}

#[test]
fn both_are_off_while_the_output_is_live_and_in_a_studio_that_stays_as_it_is() {
    let mut h = window(snapshot());
    h.run_steps(2);
    assert_eq!(off(&h), [false, false]);
    h.state_mut().snap.output.state = OutputState::Running;
    h.run_steps(2);
    assert_eq!(off(&h), [true, true]);
    h.state_mut().snap.output.state = OutputState::Idle;
    h.state_mut()
        .console
        .lock(Some("The demo studio stays as it is.".into()));
    h.run_steps(2);
    assert_eq!(off(&h), [true, true]);
    h.state_mut().console.lock(None);
    h.run_steps(2);
    assert_eq!(off(&h), [false, false]);
}

#[test]
fn the_prompts_panel_says_for_as_long_as_no_detector_runs() {
    let mut h = window(snapshot());
    h.run_steps(2);
    h.get_by_label(NO_DETECTOR);
    // It is no passing notice: it outlasts one.
    let steps = (crate::ui::notices::NOTICE_FOR.as_secs_f64() / 0.25) as usize;
    h.run_steps(steps + 4);
    h.get_by_label(NO_DETECTOR);
    // With a detector, even one still loading, it is not there.
    let mut h = window(preparing_snapshot());
    h.run_steps(2);
    assert!(h.query_by_label(NO_DETECTOR).is_none());
}

#[test]
fn what_was_typed_goes_to_the_console_of_the_restarted_studio() {
    let mut old = Console::new(&fixtures::config(), &snapshot());
    old.output_form().rtmp_url = "rtmp://typed.example/app/key".into();
    old.output_form().record_path = "typed.mp4".into();
    old.query_form().name = "Drummer".into();
    let typed = old.typed();
    let mut config = fixtures::config();
    config.output.rtmp_url = Some("rtmp://stored.example/app/key".into());
    let fresh = || Console::new(&config, &snapshot());
    // Nothing stored changed with the restart: everything typed is back.
    let mut new = fresh();
    new.retype(typed.clone(), true, true);
    assert_eq!(new.typed(), typed);
    // A stream address just stored shows instead of the typed one; the rest
    // of what was typed stays.
    let mut new = fresh();
    new.retype(typed.clone(), false, true);
    assert_eq!(new.output_form().rtmp_url, "rtmp://stored.example/app/key");
    assert_eq!(new.output_form().record_path, "typed.mp4");
    assert_eq!(new.query_form().name, "Drummer");
    // And so for the recording file.
    let mut new = fresh();
    new.retype(typed, true, false);
    assert_eq!(new.output_form().rtmp_url, "rtmp://typed.example/app/key");
    assert_eq!(new.output_form().record_path, "");
}
