//! Areas that are in use and not in the studio file: what the window
//! put to use and could not write. A later Apply writes them with its
//! own, the form offers that Apply with nothing drawn, an engine that
//! starts is sent them, and every other list is the studio file's to
//! give, a list written there by hand included.

use super::marked::{BAND, drag, filed_on, hall_with, ignoring_on, near, open_form, read, says};
use super::stopped::hall_with_a_program;
use super::*;
use crate::ui::areas::lines::remove_name;
use crate::ui::areas::{self, Saving};
use crate::ui::shell::marking::{KEPT, not_saved};
use crate::ui::shell::trouble::{NOT_STARTED, TRY_AGAIN};
use ac_core::Rect;

/// A window on a hall with a second camera, "Side", and its studio
/// file's path.
fn two_cameras(dir: &Path) -> (Harness<'static, Shell>, PathBuf) {
    hall_with(dir, |config| {
        let mut side = config.sources[0].clone();
        side.id = "side".into();
        side.name = Some("Side".into());
        config.sources.push(side);
    })
}

/// Whether the open form's Apply is off.
fn apply_is_off(h: &Harness<'_, Shell>) -> bool {
    h.get_by_label(areas::APPLY).accesskit_node().is_disabled()
}

/// Presses the open form's Apply and lets the window act on it.
fn apply(h: &mut Harness<'_, Shell>) {
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(h.state().areas.is_none(), "{:?}", h.state());
}

/// The lower fifth of a picture.
const FLOOR: Rect = Rect {
    x: 0.0,
    y: 0.8,
    w: 1.0,
    h: 0.2,
};

#[test]
fn the_next_apply_saves_what_an_earlier_one_could_not() {
    let dir = Folder::new("shell-owed");
    let (mut h, path) = two_cameras(&dir.0);
    let before = read(&path);
    assert_eq!(h.state().saving(), Saving::Saved);
    // The studio file goes from under the window: the band marked on the
    // first camera is in use and not saved, and the window says so.
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    apply(&mut h);
    assert!(says(
        &h,
        &not_saved(&format!("cannot read {}", path.display()))
    ));
    let stage = ignoring_on(&mut h, 0, 1);
    assert!(near(&stage[0], &BAND), "{stage:?}");
    assert_eq!(h.state().saving(), Saving::Owed);
    // The file is back. An area marked on the other camera is saved,
    // and "saved" is said of all that is in use: the band is written
    // with it.
    std::fs::write(&path, &before).unwrap();
    open_form(&mut h);
    h.get_by_label(areas::OWED);
    h.get_by_label("Side").click();
    h.run_steps(2);
    drag(&mut h, (0.1, 0.1), (0.3, 0.4));
    apply(&mut h);
    assert!(says(&h, KEPT));
    let side = ignoring_on(&mut h, 1, 1);
    assert_eq!(filed_on(&path, 0), stage, "owed since the first Apply");
    assert_eq!(filed_on(&path, 1), side);
    assert_eq!(ignoring_on(&mut h, 0, 1), stage, "and still in use");
    // Nothing is owed any more.
    assert_eq!(h.state().saving(), Saving::Saved);
    open_form(&mut h);
    h.get_by_label(areas::SAVED);
    assert!(apply_is_off(&h), "nothing drawn, nothing owed");
    h.get_by_label(areas::CANCEL).click();
    h.run_steps(2);
    h.state_mut().shutdown();
}

#[test]
fn what_is_owed_can_be_saved_with_nothing_drawn() {
    let dir = Folder::new("shell-owed-retry");
    let (mut h, path) = two_cameras(&dir.0);
    let before = read(&path);
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    apply(&mut h);
    let stage = ignoring_on(&mut h, 0, 1);
    // Still no file: the form offers its Apply, which fails again and
    // says so, and the band stays owed and in use.
    open_form(&mut h);
    h.get_by_label(areas::OWED);
    assert!(!apply_is_off(&h));
    apply(&mut h);
    assert!(says(
        &h,
        &not_saved(&format!("cannot read {}", path.display()))
    ));
    assert_eq!(h.state().saving(), Saving::Owed);
    assert!(!path.exists());
    // With the file back, the same Apply, with nothing drawn, writes it.
    std::fs::write(&path, &before).unwrap();
    open_form(&mut h);
    h.get_by_label(&remove_name(0));
    assert!(!h.state().areas.as_ref().unwrap().edited());
    apply(&mut h);
    assert!(says(&h, KEPT));
    assert_eq!(filed_on(&path, 0), stage);
    assert!(filed_on(&path, 1).is_empty());
    assert_eq!(h.state().saving(), Saving::Saved);
    assert_eq!(ignoring_on(&mut h, 0, 1), stage);
    h.state_mut().shutdown();
}

#[test]
fn a_list_taken_off_and_not_saved_is_taken_off_the_file_by_the_next_apply() {
    let dir = Folder::new("shell-owed-emptied");
    let (mut h, path) = hall_with(&dir.0, |config| {
        config.sources[0].ignore = vec![FLOOR];
        let mut side = config.sources[0].clone();
        side.id = "side".into();
        side.name = Some("Side".into());
        side.ignore = Vec::new();
        config.sources.push(side);
    });
    let before = read(&path);
    assert_eq!(ignoring_on(&mut h, 0, 1), [FLOOR]);
    // The floor is taken off the first camera while the file cannot be
    // written: off in the engine, still in the file.
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    h.get_by_label(&remove_name(0)).click();
    h.run_steps(2);
    apply(&mut h);
    assert!(ignoring_on(&mut h, 0, 0).is_empty());
    std::fs::write(&path, &before).unwrap();
    assert_eq!(filed_on(&path, 0), [FLOOR]);
    // A restart reads the file, with the floor in it, and the engine
    // that starts is told that it was taken off.
    muted::apply_fps(&mut h, 25);
    assert!(ignoring_on(&mut h, 0, 0).is_empty());
    assert_eq!(h.state().saving(), Saving::Owed, "still owed");
    // An area for the other camera: saved, and the floor goes from the
    // file with it.
    open_form(&mut h);
    h.get_by_label("Side").click();
    h.run_steps(2);
    drag(&mut h, (0.1, 0.1), (0.3, 0.4));
    apply(&mut h);
    assert!(says(&h, KEPT));
    assert!(filed_on(&path, 0).is_empty());
    assert_eq!(filed_on(&path, 1).len(), 1);
    assert!(before.contains("y = 0.8"), "{before}");
    assert!(!read(&path).contains("y = 0.8"), "{}", read(&path));
    h.state_mut().shutdown();
}

#[test]
fn a_list_written_into_the_studio_file_by_hand_is_what_a_restart_uses() {
    let dir = Folder::new("shell-owed-by-hand");
    let (mut h, path) = hall_with(&dir.0, |_| {});
    assert!(ignoring_on(&mut h, 0, 0).is_empty());
    // Behind the window: the key written into the studio file. Nothing
    // was marked in the window, so nothing is the window's to send.
    let by_hand = |areas: &[Rect]| {
        let mut config = StudioConfig::load_with_warnings(&path).unwrap().config;
        config.sources[0].ignore = areas.to_vec();
        let text = format!("{COMMENT}{}", toml::to_string(&config).unwrap());
        std::fs::write(&path, text).unwrap();
    };
    by_hand(&[FLOOR]);
    muted::apply_fps(&mut h, 25);
    assert_eq!(ignoring_on(&mut h, 0, 1), [FLOOR]);
    assert_eq!(filed_on(&path, 0), [FLOOR], "the change kept the key");
    // Taken out by hand again, it is gone after the next restart.
    by_hand(&[]);
    muted::apply_fps(&mut h, 30);
    assert!(ignoring_on(&mut h, 0, 0).is_empty());
    // A list the window saved is the file's as well: changed by hand
    // behind the window, the restart uses what the file says now.
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    apply(&mut h);
    assert!(says(&h, KEPT));
    assert_eq!(ignoring_on(&mut h, 0, 1).len(), 1);
    by_hand(&[FLOOR, BAND]);
    muted::apply_fps(&mut h, 25);
    assert_eq!(ignoring_on(&mut h, 0, 2), [FLOOR, BAND]);
    h.state_mut().shutdown();
}

#[test]
fn a_studio_opened_where_none_ran_is_sent_what_could_not_be_saved() {
    let dir = Folder::new("shell-owed-reopened");
    let (mut h, path) = two_cameras(&dir.0);
    let before = read(&path);
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    apply(&mut h);
    let stage = ignoring_on(&mut h, 0, 1);
    std::fs::write(&path, &before).unwrap();
    // The studio is gone, as after a change that did not start and a
    // way back that did not either: no engine holds the band now.
    let mut gone = h.state_mut().studio.take().expect("a studio runs");
    gone.app.shutdown();
    drop(gone);
    assert!(!h.state().running());
    // Settings applied from there start a studio on the same cameras:
    // the form said the band would last until the app is closed.
    let ctx = h.ctx.clone();
    let wanted = setup::current_settings(&before, &dir.0);
    h.state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .expect("the studio opens");
    h.run_steps(2);
    assert!(h.state().running());
    assert_eq!(ignoring_on(&mut h, 0, 1), stage);
    assert!(ignoring_on(&mut h, 1, 0).is_empty());
    assert_eq!(h.state().saving(), Saving::Owed);
    assert!(filed_on(&path, 0).is_empty(), "and it is still not saved");
    h.state_mut().shutdown();
}

#[test]
fn another_try_from_the_trouble_card_keeps_what_could_not_be_saved() {
    let dir = Folder::new("shell-owed-another-try");
    let (mut h, path, script) = hall_with_a_program(&dir.0);
    let before = read(&path);
    // A band is marked while the studio file cannot be written.
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    apply(&mut h);
    let stage = ignoring_on(&mut h, 0, 1);
    std::fs::write(&path, &before).unwrap();
    // A change that does not start, and the studio as it was does not
    // start again either: what both run on has gone.
    std::fs::remove_file(&script).unwrap();
    let mut wanted = setup::current_settings(&before, &dir.0);
    wanted.output.fps = 25;
    let ctx = h.ctx.clone();
    h.state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    h.run_steps(2);
    assert!(!h.state().running());
    h.get_by_label(NOT_STARTED);
    assert_eq!(read(&path), before, "the file is as it was");
    // It is there again. Another try reads the launch once more, which
    // knows nothing of the band, and the studio that starts ignores it
    // all the same: it was to last until the app is closed.
    std::fs::write(&script, "while read -r line; do :; done\n").unwrap();
    h.get_by_label(TRY_AGAIN).click();
    h.run_steps(3);
    assert!(h.state().running(), "{:?}", h.state());
    assert_eq!(ignoring_on(&mut h, 0, 1), stage);
    assert_eq!(h.state().saving(), Saving::Owed);
    assert!(filed_on(&path, 0).is_empty(), "and it is still not saved");
    // The next Apply, with nothing drawn, saves it.
    open_form(&mut h);
    h.get_by_label(areas::OWED);
    apply(&mut h);
    assert!(says(&h, KEPT));
    assert_eq!(filed_on(&path, 0), stage);
    h.state_mut().shutdown();
}
