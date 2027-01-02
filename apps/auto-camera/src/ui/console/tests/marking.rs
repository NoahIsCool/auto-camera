//! The console's ways into the form that marks areas to ignore: the
//! button at the end of the Subjects heading, a wide tile's right-click
//! menu and a subject tile's. The console only notes what was asked
//! ([`Console::take_areas`]) and sends the engine nothing: the form is
//! the shell's to open, and nothing is marked before its Apply.

use super::*;
use crate::ui::areas::lines::marked_line;
use crate::ui::areas::{self, Ask};
use crate::ui::fixtures::subject_shot;
use ac_core::{QueryId, Rect, SourceId, SubjectId, TrackState};
use ac_engine::{ShotStatus, SubjectView};

/// The fixtures' camera.
fn stage() -> SourceId {
    SourceId("stage".into())
}

/// [`snapshot`] with a second camera, "side", and its wide shot after
/// the first camera's.
fn two_cameras() -> EngineSnapshot {
    let mut snap = snapshot();
    let mut side = snap.sources[0].clone();
    side.id = SourceId("side".into());
    side.name = "Side".into();
    snap.sources.push(side);
    let mut wide = snap.shots[0].clone();
    wide.id = ac_core::ShotId("side/wide".into());
    wide.name = "Side wide".into();
    wide.source = SourceId("side".into());
    snap.shots.push(wide);
    snap
}

/// [`snapshot`] with the subject 1 of the fixtures' camera at `bbox`
/// and its medium shot after the wide.
fn with_subject(bbox: Rect) -> EngineSnapshot {
    let mut snap = snapshot();
    snap.subjects.push(SubjectView {
        source: stage(),
        id: SubjectId(1),
        query: QueryId("speaker".into()),
        aliases: Vec::new(),
        bbox,
        anchor: bbox,
        state: TrackState::Tracking,
        confidence: 0.9,
        pinned: false,
        hidden: false,
        protected: false,
    });
    snap.shots
        .push(subject_shot("stage/1/medium", ShotStatus::Tracking, 0.9));
    snap
}

/// Right-clicks the tile at `index` and runs until its menu is up.
fn open_menu(h: &mut Harness<'_, Window>, index: usize) {
    let name = tile_name(index, &h.state().snap.shots[index]);
    h.get_by_label(&name).click_secondary();
    h.run();
}

#[test]
fn the_button_by_the_subjects_heading_asks_for_the_form_on_the_first_camera() {
    let mut h = window(two_cameras());
    h.run();
    assert_eq!(h.state_mut().console.take_areas(), None);
    h.get_by_label(areas::OPEN).click();
    h.run();
    let wanted = Ask {
        source: stage(),
        around: None,
    };
    assert_eq!(h.state_mut().console.take_areas(), Some(wanted));
    assert_eq!(h.state_mut().console.take_areas(), None, "taken once");
    assert!(sent(&mut h).is_empty(), "asking marks nothing");
}

#[test]
fn the_button_says_how_many_areas_are_in_use() {
    let floor = Rect::new(0.0, 0.8, 1.0, 0.2);
    let screen = Rect::new(0.6, 0.1, 0.3, 0.25);
    let marked = |h: &Harness<'_, Window>| -> Vec<String> {
        (0..=4)
            .map(marked_line)
            .filter(|line| h.query_by_label(line).is_some())
            .collect()
    };
    let mut h = window(two_cameras());
    h.run();
    assert!(marked(&h).is_empty(), "nothing is said of none");
    h.state_mut().snap.sources[1].ignore = vec![floor];
    h.run();
    assert_eq!(marked(&h), ["1 area marked"]);
    // Counted over all cameras.
    h.state_mut().snap.sources[0].ignore = vec![floor, screen];
    h.run();
    assert_eq!(marked(&h), ["3 areas marked"]);
    h.state_mut().snap.sources[1].ignore.clear();
    h.run();
    assert_eq!(marked(&h), ["2 areas marked"]);
    // A studio without a camera has no picture to mark on.
    h.state_mut().snap.sources.clear();
    h.run();
    assert!(h.query_by_label(areas::OPEN).is_none());
    assert!(marked(&h).is_empty());
}

#[test]
fn the_button_costs_the_side_panel_no_height() {
    // The side panel's column has no height to spare for a row that a
    // show rarely needs. So the button stands on the row of the
    // Subjects heading, with the count before it, and what follows the
    // subjects (the output's statistics) stands where it stands without
    // them.
    let output = |h: &Harness<'_, Window>| {
        let heading = crate::ui::output::STATISTICS.to_uppercase();
        h.get_by_label(&heading).rect().top()
    };
    let mut h = window(two_cameras());
    h.state_mut().snap.output.state = OutputState::Running;
    h.state_mut().snap.sources[0].ignore = vec![Rect::new(0.0, 0.8, 1.0, 0.2)];
    h.run();
    let (heading, count, button) = (
        h.get_by_label("SUBJECTS").rect(),
        h.get_by_label(&marked_line(1)).rect(),
        h.get_by_label(areas::OPEN).rect(),
    );
    for on_the_row in [count, button] {
        assert!(
            (on_the_row.center().y - heading.center().y).abs() <= 1.0
                && on_the_row.height() <= heading.height() + 2.5,
            "{on_the_row:?} on the row of {heading:?}"
        );
    }
    assert!(
        heading.right() < count.left() && count.right() < button.left(),
        "{heading:?}, {count:?}, {button:?} side by side"
    );
    let with_it = output(&h);
    // A studio without a camera has no button.
    h.state_mut().snap.sources.clear();
    h.run();
    assert!(h.query_by_label(areas::OPEN).is_none());
    assert_eq!(output(&h), with_it);
}

#[test]
fn a_wide_tiles_menu_asks_for_the_form_on_its_camera() {
    let mut h = window(two_cameras());
    h.run();
    let button = h.get_by_label(areas::OPEN).rect();
    // The second camera's wide shot is the second tile.
    open_menu(&mut h, 1);
    let entry = h
        .query_all_by_label(areas::OPEN)
        .find(|n| n.rect() != button)
        .expect("the menu has the entry");
    entry.click();
    h.run();
    let wanted = Ask {
        source: SourceId("side".into()),
        around: None,
    };
    assert_eq!(h.state_mut().console.take_areas(), Some(wanted));
    assert_eq!(
        h.query_all_by_label(areas::OPEN).count(),
        1,
        "the menu closed"
    );
    assert!(sent(&mut h).is_empty(), "asking marks nothing");
    // A wide shot has no subject, so nothing is drawn around one.
    assert!(h.query_by_label(areas::IGNORE_ITS_AREA).is_none());
}

#[test]
fn a_subject_tiles_menu_asks_for_an_area_around_its_subject() {
    let bbox = Rect::new(0.4, 0.2, 0.2, 0.5);
    let mut h = window(with_subject(bbox));
    h.run();
    assert!(h.query_by_label(areas::IGNORE_ITS_AREA).is_none());
    open_menu(&mut h, 1);
    h.get_by_label(areas::IGNORE_ITS_AREA).click();
    h.run();
    let wanted = Ask {
        source: stage(),
        around: Some(bbox),
    };
    assert_eq!(h.state_mut().console.take_areas(), Some(wanted));
    assert!(
        h.query_by_label(areas::IGNORE_ITS_AREA).is_none(),
        "the menu closed"
    );
    assert!(
        sent(&mut h).is_empty(),
        "the subject is given up by the form's Apply, not by the menu"
    );
    // A shot whose subject is gone has nothing to draw an area around.
    h.state_mut().snap.subjects.clear();
    h.run();
    open_menu(&mut h, 1);
    h.get_by_label("subject gone");
    assert!(h.query_by_label(areas::IGNORE_ITS_AREA).is_none());
}
