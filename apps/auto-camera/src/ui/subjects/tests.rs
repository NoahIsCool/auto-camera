//! The Subjects card drawn in a panel like the side panel, with the
//! window's theme: what a row says and asks for, where its buttons
//! stand, and that no row widens the panel.

use ac_core::{QueryId, Rect, SourceId, SubjectId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::ui::fixtures::{
    FLOW_CLEAR, SIDE_NARROW as NARROW, SIDE_OPEN as OPEN, Side, draw_at, side, snapshot, widths,
};

/// The card's margin left and right, in points ([`theme::section`]).
const MARGIN: f32 = 14.0;

/// A subject of query `query` with number `id`, tracked at 90 %.
fn subject(query: &str, id: u32) -> SubjectView {
    let bbox = Rect::new(0.4, 0.2, 0.2, 0.6);
    SubjectView {
        source: SourceId("stage".into()),
        id: SubjectId(id),
        query: QueryId(query.into()),
        aliases: Vec::new(),
        bbox,
        anchor: bbox,
        state: TrackState::Tracking,
        confidence: 0.9,
        pinned: false,
        hidden: false,
        protected: false,
    }
}

/// [`snapshot`] listing `subjects`.
fn listing(subjects: Vec<SubjectView>) -> EngineSnapshot {
    let mut snap = snapshot();
    snap.subjects = subjects;
    snap
}

/// What the card draws from and asks for.
struct Listed {
    /// The snapshot drawn.
    snap: EngineSnapshot,
    /// The commands asked for, oldest first.
    asked: Vec<EngineCommand>,
}

/// The card's window.
type Card = Side<Listed>;

/// A window with the card for `snap` in a side panel that opens `width`
/// wide ([`side`]).
fn card(snap: EngineSnapshot, width: f32) -> Harness<'static, Card> {
    let state = Listed {
        snap,
        asked: Vec::new(),
    };
    side(state, "Subjects", width, |ui, listed| {
        let asked = show(ui, &listed.snap);
        listed.asked.extend(asked);
    })
}

/// Every node labelled `label`, top to bottom.
fn all(h: &Harness<'_, Card>, label: &str) -> Vec<egui::Rect> {
    let mut found: Vec<egui::Rect> = h.query_all_by_label(label).map(|n| n.rect()).collect();
    found.sort_by(|a, b| a.top().total_cmp(&b.top()));
    found
}

/// The rows' buttons, top to bottom: every Pin or Unpin, and every Hide
/// or Show.
fn buttons(h: &Harness<'_, Card>) -> [Vec<egui::Rect>; 2] {
    let both = |a: &str, b: &str| {
        let mut found = all(h, a);
        found.extend(all(h, b));
        found.sort_by(|a, b| a.top().total_cmp(&b.top()));
        found
    };
    [both("Pin", "Unpin"), both("Hide", "Show")]
}

/// Presses the button of `column` (0 is Pin or Unpin, 1 is Hide or Show)
/// in row `row`, counted from 0, and draws until the window settles.
fn press(h: &mut Harness<'_, Card>, column: usize, row: usize) {
    let labels = [["Pin", "Unpin"], ["Hide", "Show"]][column];
    let mut found: Vec<_> = labels
        .iter()
        .flat_map(|label| h.query_all_by_label(label))
        .collect();
    found.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    found[row].click();
    h.run();
}

/// Six subjects that say all a row can: both states, the mark, and every
/// label of the buttons.
fn mixed() -> Vec<SubjectView> {
    let mut list: Vec<SubjectView> = (1..=6).map(|id| subject("speaker", id)).collect();
    list[1].protected = true;
    list[2].pinned = true;
    list[3].hidden = true;
    list[4].state = TrackState::Lost;
    (list[5].pinned, list[5].hidden, list[5].protected) = (true, true, true);
    list[5].confidence = 1.0;
    list
}

#[test]
fn a_studio_without_subjects_says_so() {
    let h = card(listing(Vec::new()), OPEN);
    h.get_by_label(NONE);
    assert!(h.query_by_label("Pin").is_none() && h.query_by_label("Hide").is_none());
}

#[test]
fn a_row_says_the_name_the_state_and_the_mark() {
    let h = card(listing(mixed()), OPEN);
    for id in 1..=6 {
        h.get_by_label(&format!("speaker #{id}"));
    }
    // Four are tracked at 90 %, one is lost, one is tracked at 100 %.
    assert_eq!(all(&h, "tracking 90%").len(), 4);
    assert_eq!(all(&h, "lost").len(), 1);
    assert_eq!(all(&h, "tracking 100%").len(), 1);
    // The mark is on the rows of the two subjects on air, and no other.
    let marks = all(&h, ON_AIR);
    let rows = [2, 6].map(|id| h.get_by_label(&format!("speaker #{id}")).rect());
    assert_eq!(marks.len(), 2);
    for (mark, row) in marks.iter().zip(rows) {
        assert!(row.y_range().contains(mark.center().y), "{mark:?}, {row:?}");
    }
    // A button says what a press would do.
    assert_eq!(all(&h, "Pin").len(), 4);
    assert_eq!(all(&h, "Unpin").len(), 2);
    assert_eq!(all(&h, "Hide").len(), 4);
    assert_eq!(all(&h, "Show").len(), 2);
}

#[test]
fn a_studio_with_several_cameras_names_the_camera_first() {
    let mut snap = listing(vec![subject("speaker", 1)]);
    let mut second = snap.sources[0].clone();
    second.id = SourceId("balcony".into());
    snap.sources.push(second);
    snap.subjects.push(SubjectView {
        source: SourceId("balcony".into()),
        ..subject("speaker", 1)
    });
    let h = card(snap.clone(), OPEN);
    h.get_by_label("stage · speaker #1");
    h.get_by_label("balcony · speaker #1");
    // Where the rows have room on one line (they have none in the panel
    // as it opens), the names share their column as they are drawn,
    // camera and all: both states begin a gap past the longer one.
    let h = card(snap, 420.0);
    let longer = h.get_by_label("balcony · speaker #1").rect();
    let states = all(&h, "tracking 90%");
    assert_eq!(states.len(), 2);
    for state in &states {
        assert!(
            (state.left() - longer.right() - 8.0).abs() < 0.01,
            "{states:?}"
        );
    }
    assert_eq!(name(&subject("guitar", 12), false), "guitar #12");
    assert_eq!(name(&subject("guitar", 12), true), "stage · guitar #12");
}

#[test]
fn a_button_asks_for_the_other_state_of_its_own_subject() {
    let mut h = card(listing(mixed()), OPEN);
    let stage = SourceId("stage".into());
    // The fourth row is hidden and not pinned; the sixth is both.
    let cases = [
        (0, 3, (Some(true), None)),
        (1, 3, (None, Some(false))),
        (0, 5, (Some(false), None)),
        (1, 5, (None, Some(false))),
        (1, 0, (None, Some(true))),
    ];
    for (column, row, (pinned, hidden)) in cases {
        press(&mut h, column, row);
        let asked = std::mem::take(&mut h.state_mut().state.asked);
        let subject = SubjectId(u32::try_from(row).unwrap() + 1);
        let wanted = match (pinned, hidden) {
            (Some(pinned), _) => EngineCommand::Pin {
                source: stage.clone(),
                subject,
                pinned,
            },
            (None, hidden) => EngineCommand::Hide {
                source: stage.clone(),
                subject,
                hidden: hidden.expect("one of the two"),
            },
        };
        assert_eq!(asked, [wanted], "column {column}, row {row}");
    }
}

#[test]
fn the_buttons_stand_at_the_cards_right_edge_whatever_the_rows_say() {
    let mut h = card(listing(mixed()), OPEN);
    let [pins, hides] = buttons(&h);
    assert_eq!((pins.len(), hides.len()), (6, 6));
    // One place for Pin and Unpin, one for Hide and Show, in every row:
    // the same left and right edges.
    for column in [&pins, &hides] {
        for button in column {
            assert_eq!(button.x_range(), column[0].x_range(), "{column:?}");
        }
    }
    // Hide ends the card, and Pin stands before it.
    let inner = h.state().inner;
    assert!(
        (hides[0].right() - inner.max).abs() < 0.01,
        "{hides:?}, {inner:?}"
    );
    let gap = hides[0].left() - pins[0].right();
    assert!((gap - 8.0).abs() < 0.01, "{gap}");
    // Each button is on the middle of its row's first line.
    for id in 1..=6_usize {
        let row = h.get_by_label(&format!("speaker #{id}")).rect();
        for button in [pins[id - 1], hides[id - 1]] {
            assert!((button.center().y - row.center().y).abs() <= 1.0);
        }
    }
    // Nothing that the rows come to say moves them: longer names, other
    // states, every mark, another camera.
    let mut other = mixed();
    for s in &mut other {
        s.query = QueryId("lead-guitarist-on-the-left".into());
        s.protected = true;
        (s.pinned, s.hidden) = (!s.pinned, !s.hidden);
    }
    let mut snap = listing(other);
    let mut second = snap.sources[0].clone();
    second.id = SourceId("balcony".into());
    snap.sources.push(second);
    h.state_mut().state.snap = snap;
    h.run();
    let [now_pins, now_hides] = buttons(&h);
    for (now, was) in [(&now_pins, &pins), (&now_hides, &hides)] {
        for button in now {
            assert_eq!(button.x_range(), was[0].x_range());
        }
    }
    assert_eq!(h.state().panel, OPEN);
}

#[test]
fn while_every_row_has_room_the_states_stand_in_a_column() {
    let mut list = mixed();
    list[0].query = QueryId("guitar".into());
    list[3].id = SubjectId(12);
    let h = card(listing(list), OPEN);
    let states: Vec<egui::Rect> = ["tracking 90%", "lost", "tracking 100%"]
        .iter()
        .flat_map(|label| all(&h, label))
        .collect();
    assert_eq!(states.len(), 6);
    // One left edge for all, a gap past the longest name.
    let longest = h.get_by_label("speaker #12").rect();
    for state in &states {
        assert!((state.left() - states[0].left()).abs() < 0.01, "{states:?}");
        assert!((state.left() - longest.right() - 8.0).abs() < 0.01);
    }
    // Every row is one line: its state and its mark are on the name's.
    let names = ["guitar #1", "speaker #2", "speaker #3", "speaker #12"];
    let tops: Vec<f32> = names.map(|n| h.get_by_label(n).rect().top()).to_vec();
    for pair in tops.windows(2) {
        assert!((pair[1] - pair[0] - 30.0).abs() < 0.01, "{tops:?}");
    }
    let marks = all(&h, ON_AIR);
    assert_eq!(marks.len(), 2);
    for mark in marks {
        let state = states
            .iter()
            .find(|state| state.y_range().contains(mark.center().y))
            .expect("a state on the mark's line");
        assert!((mark.left() - state.right() - 8.0).abs() < 0.01, "{mark:?}");
    }
    // A line is as high as its text: a name, which reads on through its
    // line, has the top and the bottom of its state, which stands in the
    // line whole.
    for name in names {
        let name = h.get_by_label(name).rect();
        let state = states
            .iter()
            .find(|state| state.y_range().contains(name.center().y))
            .expect("a state on the name's line");
        let off = (name.top() - state.top()).abs() + (name.bottom() - state.bottom()).abs();
        assert!(off < 0.01, "{name:?}, {state:?}");
    }
    assert_eq!(h.state().panel, OPEN);
}

#[test]
fn a_row_with_no_room_wraps_and_the_panel_is_as_wide_as_it_was() {
    // A name that alone is longer than the card, one that leaves the
    // state no room, and a short one, each on air.
    let mut list = vec![
        subject("the-second-guitarist-from-the-left-with-the-red-guitar", 1),
        subject("lead-guitarist-on-the-left", 2),
        subject("drums", 3),
    ];
    for s in &mut list {
        s.protected = true;
    }
    for width in [OPEN, NARROW] {
        let h = card(listing(list.clone()), width);
        assert_eq!(h.state().panel, width, "the panel grew");
        let inner = h.state().inner;
        assert!((inner.span() - (width - 2.0 * MARGIN)).abs() < 0.01);
        let [pins, hides] = buttons(&h);
        // All that the rows say is left of the buttons.
        let limit = pins[0].left() - 8.0 + 0.01;
        let said: Vec<egui::Rect> = ["tracking 90%", ON_AIR]
            .iter()
            .flat_map(|label| all(&h, label))
            .collect();
        assert_eq!(said.len(), 6);
        for piece in &said {
            assert!(piece.right() <= limit && piece.left() >= inner.min - 0.01);
        }
        // The long names are broken, within the same part.
        let long = h
            .get_by_label("the-second-guitarist-from-the-left-with-the-red-guitar #1")
            .rect();
        assert!(long.right() <= limit && long.height() > 30.0, "{long:?}");
        // Its state follows it on a later line, whole, and its buttons
        // are on its first line, where they are on every row.
        let states = all(&h, "tracking 90%");
        let text = states[0].height();
        assert!(states[0].top() >= long.top() + text, "{states:?} {long:?}");
        assert!(text < 20.0 && states[0].width() > 60.0, "{states:?}");
        assert!((pins[0].center().y - (long.top() + text / 2.0)).abs() <= 1.0);
        assert!((hides[0].right() - inner.max).abs() < 0.01);
        // The rows do not run into one another, and the lines of one row
        // are closer to one another than two rows are.
        let second = h.get_by_label("lead-guitarist-on-the-left #2").rect();
        let third = h.get_by_label("drums #3").rect();
        // (A row ends with its mark, which is smaller than its text.)
        let marks = all(&h, ON_AIR);
        let between = second.top() - marks[0].bottom();
        assert!(between > 4.0, "{between} at {width}");
        assert!((third.top() - marks[1].bottom() - between).abs() < 0.5);
        if width == OPEN {
            // The second name has a line to itself and its state the
            // next, and the short row has the column's freedom: its
            // state follows its own name.
            let within = states[1].top() - second.bottom();
            assert!(second.height() < 20.0, "{second:?}");
            assert!((within - 2.0).abs() < 0.5 && between > 2.0 * within + 4.0);
            assert!((states[2].left() - third.right() - 8.0).abs() < 0.01);
            assert!((states[2].center().y - third.center().y).abs() <= 1.0);
        } else {
            // In the narrowest panel the second name is broken too, and
            // its state ends its last line.
            assert!(second.height() > 30.0, "{second:?}");
            assert!(states[1].bottom() <= second.bottom() + text + 2.5);
        }
    }
}

#[test]
fn a_state_with_no_room_goes_under_its_name_whole() {
    // A name that leaves its line room for the first word of the state,
    // and not for the state.
    let h = card(listing(vec![subject("lead-guitarist-left", 2)]), OPEN);
    let inner = h.state().inner;
    let name = h.get_by_label("lead-guitarist-left #2").rect();
    let state = h.get_by_label("tracking 90%").rect();
    let [pins, hides] = buttons(&h);
    let left = pins[0].left() - 8.0 - inner.min;
    let over = name.width() + 8.0 + state.width() - left;
    assert!(
        over > 0.0 && over < 40.0,
        "{name:?} and {state:?} in {left}"
    );
    // The state is not broken: one line, under the name, from the
    // card's left edge.
    assert!(name.height() < 20.0 && state.height() < 20.0, "{state:?}");
    assert!((state.left() - inner.min).abs() < 0.01, "{state:?}");
    assert!(state.top() >= name.bottom(), "{state:?} under {name:?}");
    // The buttons are on the name's line, at the card's right edge.
    for button in [pins[0], hides[0]] {
        assert!((button.center().y - name.center().y).abs() <= 1.0);
    }
    assert!((hides[0].right() - inner.max).abs() < 0.01);
    assert_eq!(h.state().panel, OPEN);
}

#[test]
fn a_mark_with_no_room_ends_the_column() {
    // A card in which two rows have room beside the longest name, and
    // the mark of a subject on air has not.
    const WIDTH: f32 = 340.0;
    let mut list = vec![subject("guitar", 1), subject("speaker", 12)];
    for s in &mut list {
        s.confidence = 1.0;
    }
    let mut h = card(listing(list.clone()), WIDTH);
    let inner = h.state().inner;
    let names = |h: &Harness<'_, Card>| {
        ["guitar #1", "speaker #12"].map(|name| h.get_by_label(name).rect())
    };
    let [short, long] = names(&h);
    let states = all(&h, "tracking 100%");
    for state in &states {
        assert!(
            (state.left() - long.right() - 8.0).abs() < 0.01,
            "{states:?}"
        );
    }
    // On air, the second row has no room on one line: its mark goes
    // under its name, and each state follows its own name.
    list[1].protected = true;
    h.state_mut().state.snap = listing(list);
    h.run();
    assert_eq!(names(&h), [short, long]);
    let states = all(&h, "tracking 100%");
    assert!(
        (states[0].left() - short.right() - 8.0).abs() < 0.01,
        "{states:?}"
    );
    assert!(
        (states[1].left() - long.right() - 8.0).abs() < 0.01,
        "{states:?}"
    );
    assert!(states[1].left() > states[0].left() + 10.0);
    let mark = h.get_by_label(ON_AIR).rect();
    assert!((mark.left() - inner.min).abs() < 0.01, "{mark:?}");
    assert!(mark.top() >= long.bottom() && mark.right() <= inner.max);
    assert_eq!(h.state().panel, WIDTH);
}

#[test]
fn the_column_is_given_up_as_soon_as_one_row_has_no_room() {
    // Every row fits beside the longest name: its width.
    let rows = [(60.0, 90.0), (80.0, 40.0), (70.0, 120.0)];
    assert_eq!(column(&rows, 300.0, 8.0), Some(80.0));
    // To the point.
    assert_eq!(column(&rows, 208.0, 8.0), Some(80.0));
    assert_eq!(column(&rows, 207.9, 8.0), None);
    // The row that has no room need not be the one with the longest
    // name: it is the one that says most.
    assert_eq!(column(&[(80.0, 40.0)], 128.0, 8.0), Some(80.0));
    assert_eq!(column(&[(80.0, 40.0), (10.0, 41.0)], 128.0, 8.0), None);
    // No rows, no column to speak of; and a part with no width has none.
    assert_eq!(column(&[], 100.0, 8.0), Some(0.0));
    assert_eq!(column(&rows, 0.0, 8.0), None);
}

#[test]
fn at_every_width_the_rows_of_a_column_are_one_line_each() {
    // Short names of three lengths, two of them on air: rows that have
    // room on one line in the panel as it opens and none at its
    // narrowest.
    let mut list = vec![
        subject("speaker", 12),
        subject("drums", 4),
        subject("guitar", 7),
    ];
    list[0].protected = true;
    list[2].protected = true;
    let names: Vec<String> = list.iter().map(|s| name(s, false)).collect();
    let mut h = card(listing(list), NARROW);
    let (mut shared, mut given_up) = (0, 0);
    for width in widths(420.0) {
        draw_at(&mut h, width);
        let names: Vec<egui::Rect> = names.iter().map(|n| h.get_by_label(n).rect()).collect();
        let states = all(&h, "tracking 90%");
        let marks = all(&h, ON_AIR);
        assert_eq!((states.len(), marks.len()), (3, 2));
        // The column: every state a gap past the longest name.
        let column = names[0].right() + 8.0;
        if states
            .iter()
            .any(|state| (state.left() - column).abs() > 0.01)
        {
            given_up += 1;
            continue;
        }
        shared += 1;
        // Then every row was taken to have room: its state and its mark
        // are on its name's line.
        for (name, state) in names.iter().zip(&states) {
            let off = state.center().y - name.center().y;
            assert!(off.abs() <= 1.0, "{state:?} at {width}");
        }
        for (mark, name) in marks.iter().zip([names[0], names[2]]) {
            let off = mark.center().y - name.center().y;
            assert!(off.abs() <= 1.0, "{mark:?} at {width}");
        }
    }
    // Both in one sweep, or it would say nothing of where a column ends.
    assert!(shared > 100 && given_up > 100, "{shared}, {given_up}");
}

#[test]
fn at_every_width_the_rows_keep_to_the_card_and_the_buttons_to_its_edge() {
    // Names that break at their spaces, one that breaks nowhere, and
    // short ones, some on air: at one width or another every piece of a
    // row is the last that has room on its line.
    let mut list = vec![
        subject("the second guitarist from the left with the red guitar", 1),
        subject("the-second-guitarist-from-the-left-with-the-red-guitar", 2),
        subject("lead guitarist on the left", 3),
        subject("speaker", 12),
        subject("drums", 4),
    ];
    for s in list.iter_mut().step_by(2) {
        s.protected = true;
    }
    let names: Vec<String> = list.iter().map(|s| name(s, false)).collect();
    let mut h = card(listing(list), NARROW);
    for width in widths(420.0) {
        draw_at(&mut h, width);
        let inner = h.state().inner;
        let [pins, hides] = buttons(&h);
        for (pin, hide) in pins.iter().zip(&hides) {
            assert!(
                (hide.right() - inner.max).abs() < 0.01,
                "{hide:?} at {width}"
            );
            assert_eq!(pin.x_range(), pins[0].x_range(), "at {width}");
            assert_eq!(hide.x_range(), hides[0].x_range(), "at {width}");
        }
        // A name that reads on keeps clear of the buttons' part.
        let edge = pins[0].left() - 8.0 - FLOW_CLEAR;
        for name in &names {
            let at = h.get_by_label(name).rect();
            assert!(at.right() <= edge, "{at:?} at {width}");
        }
    }
}
