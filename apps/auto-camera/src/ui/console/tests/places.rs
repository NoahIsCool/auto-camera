//! A press on a tile or a number key counts only for the shot that the
//! operator can have aimed at ([`crate::ui::places`]): the tiles move
//! when a subject comes or goes, and a hand on its way cannot be called
//! back.
//!
//! These tests press with the pointer itself, at a place and at a time,
//! as a mouse does: a click made through the accessibility tree names
//! its tile, and so needs no place. The harness's own clock steps a
//! quarter of a second a frame, so every press here says when it is.
//!
//! A layout is seen from the first frame after the one that drew it, and
//! a press is as old as the frame before the one that brings it
//! ([`crate::ui::places`]), so the tests draw those frames: [`stand`]
//! and [`almost`] after a move, for a press that is to come a moment
//! after it or just short of one.

use super::*;
use crate::ui::MIN_SIZE;
use crate::ui::notices::NOTICE_FOR;
use crate::ui::places::{MOMENT, MOVED};
use ac_core::{QueryId, SourceId, SubjectId, TrackState};
use ac_engine::{ShotView, SubjectView};

/// The window's clock now, in seconds.
fn now<S>(h: &Harness<'_, S>) -> f64 {
    h.ctx.input(|i| i.time)
}

/// Draws one frame at `time`.
fn frame_at<S>(h: &mut Harness<'_, S>, time: f64) {
    h.input_mut().time = Some(time);
    h.step();
    h.input_mut().time = None;
}

/// Puts the pointer over `at` and draws a frame at `time`.
fn point<S>(h: &mut Harness<'_, S>, at: egui::Pos2, time: f64) {
    h.input_mut().events.push(Event::PointerMoved(at));
    frame_at(h, time);
}

/// The primary button going down (`pressed`) or up at `at`.
fn button(at: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// Presses the primary button at `at` on a frame at `time`.
fn press_at<S>(h: &mut Harness<'_, S>, at: egui::Pos2, time: f64) {
    h.input_mut().events.push(button(at, true));
    frame_at(h, time);
}

/// Lets the primary button go at `at` on a frame at `time`.
fn release_at<S>(h: &mut Harness<'_, S>, at: egui::Pos2, time: f64) {
    h.input_mut().events.push(button(at, false));
    frame_at(h, time);
}

/// Presses the primary button at `at` on a frame at `time` and lets it
/// go on a frame a fiftieth of a second later.
fn click_at<S>(h: &mut Harness<'_, S>, at: egui::Pos2, time: f64) {
    press_at(h, at, time);
    release_at(h, at, time + 0.02);
}

/// Presses `keys` one after the other, and lets them go, all on one
/// frame at `time`. (A key that the harness presses itself has a frame
/// for its press and one for its release; and egui takes a press of a
/// key that it has not seen released for a repeat.)
fn keys_at<S>(h: &mut Harness<'_, S>, keys: &[Key], time: f64) {
    for pressed in [true, false] {
        for key in keys {
            h.input_mut().events.push(Event::Key {
                key: *key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
    }
    frame_at(h, time);
}

/// Presses `key` on a frame at `time`.
fn key_at<S>(h: &mut Harness<'_, S>, key: Key, time: f64) {
    keys_at(h, &[key], time);
}

/// After a frame at `drawn` drew a layout for the first time: draws the
/// frame that has seen it, a hundredth of a second later, and one more
/// than a moment after that. A press that the next frame brings counts
/// for that layout. Returns the time of the last frame drawn.
fn stand<S>(h: &mut Harness<'_, S>, drawn: f64) -> f64 {
    let last = drawn + 0.01 + MOMENT + 0.01;
    frame_at(h, drawn + 0.01);
    frame_at(h, last);
    last
}

/// As [`stand`], with the last frame just short of a moment after the
/// one that has seen the layout: a press that the next frame brings does
/// not count for it yet.
fn almost<S>(h: &mut Harness<'_, S>, drawn: f64) -> f64 {
    let last = drawn + 0.01 + MOMENT - 0.01;
    frame_at(h, drawn + 0.01);
    frame_at(h, last);
    last
}

/// [`nine_tiles`] after the subject of its fourth tile left: that tile
/// is gone and every later one stands a place earlier.
fn one_left(snap: &EngineSnapshot) -> EngineSnapshot {
    let mut moved = snap.clone();
    moved.shots.remove(3);
    moved.tick += 1;
    moved
}

/// The shot of `snap` whose tile is under `at` in the newest frame.
fn under<S>(h: &Harness<'_, S>, snap: &EngineSnapshot, at: egui::Pos2) -> Option<ShotView> {
    let has = |(i, shot): &(usize, &ShotView)| {
        h.query_by_label(&tile_name(*i, shot))
            .is_some_and(|tile| tile.rect().contains(at))
    };
    let found = snap.shots.iter().enumerate().find(has);
    found.map(|(_, shot)| shot.clone())
}

/// The middle of the tile at `index` of `snap` in the newest frame.
fn middle<S>(h: &Harness<'_, S>, snap: &EngineSnapshot, index: usize) -> egui::Pos2 {
    h.get_by_label(&tile_name(index, &snap.shots[index]))
        .rect()
        .center()
}

/// Whether the status bar says that a press did nothing.
fn said<S>(h: &Harness<'_, S>) -> bool {
    h.query_by_label(MOVED).is_some()
}

/// The command that stages `shot`.
fn staged(shot: &ShotView) -> EngineCommand {
    EngineCommand::SetPreview {
        shot: shot.id.clone(),
    }
}

/// The command that cuts to `shot` at once.
fn cut_to(shot: &ShotView) -> EngineCommand {
    EngineCommand::CutTo {
        shot: shot.id.clone(),
    }
}

#[test]
fn a_double_click_that_a_move_comes_between_cuts_nothing() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let aimed = &snap.shots[4];
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    click_at(&mut h, at, start + 0.05);
    assert_eq!(sent(&mut h), [staged(aimed)]);
    // A subject leaves between the two clicks, and another shot's tile
    // is under the pointer for the second.
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.10);
    let other = under(&h, &moved, at).expect("a tile under the pointer");
    assert_ne!(other.id, aimed.id);
    click_at(&mut h, at, start + 0.15);
    h.run();
    // Neither on air nor staged: the operator never chose it.
    assert_eq!(sent(&mut h), []);
    assert!(said(&h));
    // The next double click, on what has stood there for a moment, is
    // one again.
    let later = now(&h) + 1.0;
    click_at(&mut h, at, later);
    click_at(&mut h, at, later + 0.05);
    assert_eq!(sent(&mut h), [staged(&other), cut_to(&other)]);
}

#[test]
fn the_second_click_of_a_double_click_follows_the_first_without_a_look() {
    // What the window sends after the move, and whether it says that a
    // press did nothing, when the click a moment after the move is the
    // second of a double click (`double`) or a click on its own.
    let after_the_move = |double: bool| {
        let snap = nine_tiles();
        let mut h = window(snap.clone());
        let aimed = snap.shots[4].clone();
        let at = middle(&h, &snap, 4);
        let start = now(&h) + 1.0;
        point(&mut h, at, start);
        if double {
            press_at(&mut h, at, start + 0.05);
        }
        // The subject before it leaves on the frame that lets the
        // button go: the click is still the tile's that was pressed.
        let moved = one_left(&snap);
        h.state_mut().snap = moved.clone();
        if double {
            release_at(&mut h, at, start + 0.07);
            assert_eq!(sent(&mut h), [staged(&aimed)]);
        } else {
            frame_at(&mut h, start + 0.07);
        }
        let other = under(&h, &moved, at).expect("a tile under the pointer");
        assert_ne!(other.id, aimed.id);
        // The next click comes as late as the second of a double click
        // can, and the other shot has stood under the pointer for a
        // moment by then.
        let last = stand(&mut h, start + 0.07);
        assert!(last < start + 0.34);
        press_at(&mut h, at, start + 0.34);
        release_at(&mut h, at, start + 0.35);
        let commands = sent(&mut h);
        h.run();
        (commands, said(&h), other)
    };
    // On its own it is the operator's choice of the shot that stands
    // there now.
    let (commands, said, other) = after_the_move(false);
    assert_eq!(commands, [staged(&other)]);
    assert!(!said);
    // As the second click of a double click it was aimed where the
    // first was: at a shot that is there no more.
    let (commands, said, _) = after_the_move(true);
    assert_eq!(commands, []);
    assert!(said);
}

#[test]
fn a_double_click_that_one_frame_brings_whole_cuts() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 6);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The window stood still for a fifth of a second, and the next
    // frame has both clicks: egui reports one click, a double one.
    for pressed in [true, false, true, false] {
        h.input_mut().events.push(button(at, pressed));
    }
    frame_at(&mut h, start + 0.2);
    assert_eq!(sent(&mut h), [cut_to(&snap.shots[6])]);
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_double_click_in_a_tiles_menu_does_not_reach_the_tile_under_it() {
    let snap = with_subject();
    let stage = SourceId("stage".into());
    let mut h = window(snap.clone());
    // A tile's menu opens at the pointer, over the tiles.
    h.get_by_label(&tile_name(1, &snap.shots[1]))
        .click_secondary();
    h.run();
    let item = h.get_by_label("Pin (never retire)").rect().center();
    let beneath = under(&h, &snap, item).expect("a tile under the menu's button");
    // A double click on the button. Its first click pins and closes the
    // menu, and its second finds the tile that lay under it: to egui a
    // double click on that tile, which would cut it.
    let start = now(&h) + 1.0;
    point(&mut h, item, start);
    click_at(&mut h, item, start + 0.05);
    let pin = EngineCommand::Pin {
        source: stage,
        subject: SubjectId(1),
        pinned: true,
    };
    assert_eq!(sent(&mut h), [pin]);
    frame_at(&mut h, start + 0.10);
    assert!(h.query_by_label("Pin (never retire)").is_none());
    click_at(&mut h, item, start + 0.15);
    h.run();
    // Nothing, and nothing to say: nobody waits for that click.
    assert_eq!(sent(&mut h), []);
    assert!(!said(&h));
    // On its own a click there is the tile's, and the next double click
    // is one.
    let later = now(&h) + 1.0;
    click_at(&mut h, item, later);
    click_at(&mut h, item, later + 0.05);
    assert_eq!(sent(&mut h), [staged(&beneath), cut_to(&beneath)]);
}

#[test]
fn a_press_of_the_wheel_and_a_click_are_no_double_click() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    click_at(&mut h, at, start + 0.05);
    assert_eq!(sent(&mut h), [staged(&snap.shots[4])]);
    // egui counts the clicks of every button as one row: a press of the
    // wheel and a click a tenth of a second after it are a double click
    // of the primary button to it.
    let later = start + 1.0;
    for (pressed, time) in [(true, 0.05), (false, 0.07)] {
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Middle,
            pressed,
            modifiers: Modifiers::NONE,
        });
        frame_at(&mut h, later + time);
    }
    assert_eq!(sent(&mut h), []);
    click_at(&mut h, at, later + 0.15);
    assert_eq!(sent(&mut h), [staged(&snap.shots[4])]);
    assert!(!said(&h));
}

#[test]
fn a_double_click_half_a_second_after_a_click_cuts() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let shot = &snap.shots[4];
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // To egui the last of these three is the third of a triple click,
    // which is no double click. It is the second click of its own row.
    click_at(&mut h, at, start + 0.05);
    click_at(&mut h, at, start + 0.45);
    click_at(&mut h, at, start + 0.50);
    assert_eq!(sent(&mut h), [staged(shot), staged(shot), cut_to(shot)]);
    // The clicks that follow a double click stage, as the third of a
    // triple click does.
    click_at(&mut h, at, start + 0.55);
    click_at(&mut h, at, start + 0.60);
    assert_eq!(sent(&mut h), [staged(shot), staged(shot)]);
    assert!(!said(&h));
}

#[test]
fn two_clicks_at_two_places_of_a_tile_are_two_clicks() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let tile = h.get_by_label(&tile_name(4, &snap.shots[4])).rect();
    let (left, right) = (
        tile.center() - vec2(20.0, 0.0),
        tile.center() + vec2(20.0, 0.0),
    );
    let start = now(&h) + 1.0;
    point(&mut h, left, start);
    click_at(&mut h, left, start + 0.05);
    // As soon after it as the second click of a double click, and too
    // far from it to be one: egui says so, and it is heard.
    point(&mut h, right, start + 0.10);
    click_at(&mut h, right, start + 0.15);
    assert_eq!(
        sent(&mut h),
        [staged(&snap.shots[4]), staged(&snap.shots[4])]
    );
}

#[test]
fn a_click_counts_only_for_the_shot_that_stood_there_a_moment_before() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let aimed = &snap.shots[4];
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    let other = under(&h, &moved, at).expect("a tile under the pointer");
    assert_ne!(other.id, aimed.id);
    // A click that arrives before anyone can have seen the move and
    // called their hand back.
    let last = almost(&mut h, start + 0.02);
    click_at(&mut h, at, last + 0.01);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // The same click a moment after the move is the operator's choice
    // of the shot that stands there now.
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    point(&mut h, at, start);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    let last = stand(&mut h, start + 0.02);
    click_at(&mut h, at, last + 0.01);
    assert_eq!(sent(&mut h), [staged(&other)]);
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_click_is_judged_when_its_button_goes_down() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let aimed = &snap.shots[4];
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    let other = under(&h, &moved, at).expect("a tile under the pointer");
    assert_ne!(other.id, aimed.id);
    // The button goes down a tenth of a second after the move and
    // rests for half a second: the hand was on its way to the shot
    // that stood there, however long it stays.
    press_at(&mut h, at, start + 0.10);
    for tenth in 2..=5 {
        frame_at(&mut h, start + 0.1 * f64::from(tenth));
    }
    release_at(&mut h, at, start + 0.60);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));

    // A press on a tile that has stood for long, which a move takes
    // from under the pointer while the button is down: egui reports the
    // click on the tile that was pressed, and it was aimed at it.
    let later = now(&h) + 1.0;
    let at = middle(&h, &moved, 5);
    let pressed = &moved.shots[5];
    point(&mut h, at, later);
    press_at(&mut h, at, later + 0.05);
    h.state_mut().snap = snap.clone();
    h.state_mut().snap.tick = moved.tick + 1;
    frame_at(&mut h, later + 0.10);
    let other = under(&h, &snap, at).expect("a tile under the pointer");
    assert_ne!(other.id, pressed.id);
    release_at(&mut h, at, later + 0.15);
    assert_eq!(sent(&mut h), [staged(pressed)]);
}

#[test]
fn a_press_that_comes_with_a_move_was_aimed_at_what_stood_there() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let aimed = &snap.shots[4];
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The frame that brings the press is the first to draw the move:
    // nobody has seen it, and egui gives the press to the tile that
    // the frame before drew there.
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    click_at(&mut h, at, start + 0.05);
    assert_eq!(sent(&mut h), [staged(aimed)]);
    let there = under(&h, &moved, at).map(|shot| shot.id);
    assert_ne!(there, Some(aimed.id.clone()));
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_click_on_a_tile_that_kept_its_place_counts_at_once() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    // The third tile stands before the one that goes.
    let at = middle(&h, &snap, 2);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    // The tiles were fitted anew, and this one is still under the
    // pointer.
    let was = h.get_by_label(&tile_name(2, &moved.shots[2])).rect();
    assert!(was.contains(at));
    click_at(&mut h, at, start + 0.05);
    assert_eq!(sent(&mut h), [staged(&snap.shots[2])]);
    assert!(!said(&h));
    // And a double click on it cuts it.
    click_at(&mut h, at, start + 0.10);
    assert_eq!(sent(&mut h), [cut_to(&snap.shots[2])]);
}

#[test]
fn a_number_key_counts_only_for_the_shot_that_carried_it_a_moment_before() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    let moved = one_left(&snap);
    // A key on the very frame that draws the move for the first time,
    // and one a little later: 7 meant another shot when it was read.
    h.state_mut().snap = moved.clone();
    key_at(&mut h, Key::Num7, start + 0.02);
    assert_eq!(sent(&mut h), []);
    let last = almost(&mut h, start + 0.02);
    key_at(&mut h, Key::Num7, last + 0.01);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // 3 means what it meant: the tile before the one that left.
    let again = now(&h) + 1.0;
    h.state_mut().snap = snap.clone();
    frame_at(&mut h, again);
    stand(&mut h, again);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, again + 0.5);
    key_at(&mut h, Key::Num3, again + 0.55);
    assert_eq!(sent(&mut h), [staged(&snap.shots[2])]);
    // And a moment after the move 7 is the shot that carries it now
    // (the frame of the 3 was the first to have seen the move).
    let last = stand(&mut h, again + 0.55);
    key_at(&mut h, Key::Num7, last + 0.01);
    assert_eq!(sent(&mut h), [staged(&moved.shots[6])]);
    // 9 has no tile any more, and says nothing of it.
    frame_at(&mut h, again + 11.0);
    key_at(&mut h, Key::Num9, again + 12.0);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_take_right_after_a_press_that_did_not_count_takes_nothing() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    // "7, Space" as one gesture, a tenth of a second after the move:
    // the 7 was read on another shot, and the Space was meant for it.
    keys_at(&mut h, &[Key::Num7, Key::Space], start + 0.12);
    assert_eq!(sent(&mut h), []);
    // So was an Enter that a later frame of that moment brings.
    key_at(&mut h, Key::Enter, start + 0.12 + MOMENT - 0.05);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // A moment after the press that did not count, Space is a cut of
    // what preview shows again.
    let later = now(&h) + 1.0;
    key_at(&mut h, Key::Space, later);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: None }]);
    // And the gesture counts whole once the tiles have stood a moment.
    keys_at(&mut h, &[Key::Num7, Key::Space], later + 1.0);
    let seven = moved.shots[6].id.clone();
    assert_eq!(
        sent(&mut h),
        [
            staged(&moved.shots[6]),
            EngineCommand::Cut {
                preview: Some(seven)
            }
        ]
    );
}

#[test]
fn a_press_that_counts_is_followed_by_its_take_at_once() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    // 7 does not count, and "3, Space" a tenth of a second later does:
    // 3 means what it meant, and the Space is its own.
    key_at(&mut h, Key::Num7, start + 0.10);
    assert_eq!(sent(&mut h), []);
    keys_at(&mut h, &[Key::Num3, Key::Space], start + 0.20);
    let three = moved.shots[2].id.clone();
    assert_eq!(
        sent(&mut h),
        [
            staged(&moved.shots[2]),
            EngineCommand::Cut {
                preview: Some(three)
            }
        ]
    );
    // While a transition runs, what is staged waits for its end: the
    // Space that follows in the same frame takes the preview that was
    // seen before it.
    let first = Some(moved.shots[0].id.clone());
    let mut mixing = moved.clone();
    mixing.switcher.in_transition = true;
    mixing.switcher.preview = first.clone();
    mixing.tick += 1;
    h.state_mut().snap = mixing;
    let later = now(&h) + 1.0;
    frame_at(&mut h, later);
    keys_at(&mut h, &[Key::Num3, Key::Space], later + 0.1);
    assert_eq!(
        sent(&mut h),
        [
            staged(&moved.shots[2]),
            EngineCommand::Cut { preview: first }
        ]
    );
}

#[test]
fn cut_and_auto_right_after_a_press_that_did_not_count_take_nothing() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let cut = h.get_by_label("CUT").rect().center();
    let auto = h.get_by_label("AUTO").rect().center();
    let start = now(&h) + 1.0;
    point(&mut h, cut, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    // 7 with one hand, which was read on another shot, and the button
    // with the other.
    key_at(&mut h, Key::Num7, start + 0.10);
    click_at(&mut h, cut, start + 0.15);
    click_at(&mut h, auto, start + 0.20);
    assert_eq!(sent(&mut h), []);
    // What takes nothing to program is not held: the transition's kind.
    let dip = h.get_by_label("Dip").rect().center();
    click_at(&mut h, dip, start + 0.25);
    let commands = sent(&mut h);
    assert!(
        matches!(
            commands.as_slice(),
            [EngineCommand::SetTransition { transition }]
                if transition.kind == ac_switcher::TransitionKind::Dip
        ),
        "{commands:?}"
    );
    // A moment after the key they take what preview shows.
    frame_at(&mut h, start + 0.10 + MOMENT + 0.01);
    click_at(&mut h, cut, start + 0.40);
    assert_eq!(
        sent(&mut h),
        [EngineCommand::Cut {
            preview: preview.clone()
        }]
    );
    click_at(&mut h, auto, start + 0.50);
    assert_eq!(sent(&mut h), [EngineCommand::Auto { preview }]);
}

#[test]
fn a_click_on_cut_is_judged_when_its_button_goes_down() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let cut = h.get_by_label("CUT").rect().center();
    let start = now(&h) + 1.0;
    point(&mut h, cut, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    // 7, which was read on another shot, and the button goes down a
    // fifth of a second after it and rests for as long again: the hand
    // was on its way with the 7, however late it lets go.
    key_at(&mut h, Key::Num7, start + 0.10);
    frame_at(&mut h, start + 0.25);
    press_at(&mut h, cut, start + 0.30);
    frame_at(&mut h, start + 0.40);
    release_at(&mut h, cut, start + 0.50);
    assert_eq!(sent(&mut h), []);
    // The next click is its own.
    click_at(&mut h, cut, start + 0.60);
    assert_eq!(
        sent(&mut h),
        [EngineCommand::Cut {
            preview: preview.clone()
        }]
    );
    // What one frame brings is weighed in the order in which it came.
    // The subject is back, 7 is read on another shot again, and the
    // frame that brings it has the button going down after it: the
    // hand was on its way with the 7.
    let seven = |pressed: bool| Event::Key {
        key: Key::Num7,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let again = start + 2.0;
    h.state_mut().snap = snap.clone();
    h.state_mut().snap.tick = moved.tick + 1;
    frame_at(&mut h, again);
    let events = [seven(true), seven(false), button(cut, true)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, again + 0.10);
    frame_at(&mut h, again + 0.40);
    release_at(&mut h, cut, again + 0.50);
    assert_eq!(sent(&mut h), []);
    // The subject leaves once more, and the button goes down before
    // the 7 of its frame: that press was on its way before the number
    // was, and its click comes a moment after it.
    let once_more = again + 2.0;
    h.state_mut().snap = moved.clone();
    h.state_mut().snap.tick = moved.tick + 2;
    frame_at(&mut h, once_more);
    let events = [button(cut, true), seven(true), seven(false)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, once_more + 0.10);
    assert_eq!(sent(&mut h), []);
    frame_at(&mut h, once_more + 0.40);
    release_at(&mut h, cut, once_more + 0.50);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview }]);
}

#[test]
fn the_window_says_of_a_press_that_did_nothing_that_it_did_nothing() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    key_at(&mut h, Key::Num7, start + 0.10);
    // The status bar of that frame was drawn before the key was
    // weighed. The next frame says it, as a failure,
    assert!(!said(&h));
    frame_at(&mut h, start + 0.13);
    assert!(said(&h));
    let notice = h.state().console.notice(&moved);
    assert_eq!(notice, Some((MOVED.to_owned(), true)));
    // and for as long as any notice is shown.
    let shown = NOTICE_FOR.as_secs_f64();
    frame_at(&mut h, start + 0.10 + shown - 0.5);
    assert!(said(&h));
    frame_at(&mut h, start + 0.10 + shown + 0.5);
    assert!(!said(&h));
}

#[test]
fn a_console_that_has_just_opened_takes_no_press_for_its_tiles() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 2);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // A studio that restarts has a new console, and a key and a click
    // that were made while the window stood still come with its first
    // frames: nobody has seen its tiles yet.
    h.state_mut().console = Console::new(&fixtures::config(), &snap);
    key_at(&mut h, Key::Num3, start + 3.0);
    // The frame of the click's press is the first to have seen them.
    let seen = start + 3.01;
    click_at(&mut h, at, seen);
    assert_eq!(sent(&mut h), []);
    assert!(said(&h));
    // Just short of a moment after that, they are still nobody's.
    frame_at(&mut h, seen + MOMENT - 0.01);
    key_at(&mut h, Key::Num3, seen + MOMENT);
    assert_eq!(sent(&mut h), []);
    // A moment after they were seen, they are the operator's: by key,
    // and by a click that is late enough to be no second click of the
    // one that did nothing.
    frame_at(&mut h, seen + MOMENT + 0.02);
    key_at(&mut h, Key::Num3, seen + MOMENT + 0.03);
    assert_eq!(sent(&mut h), [staged(&snap.shots[2])]);
    click_at(&mut h, at, seen + 0.5);
    assert_eq!(sent(&mut h), [staged(&snap.shots[2])]);
}

#[test]
fn with_no_shot_to_show_a_number_is_no_press() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    // Every source is gone, and with it every tile.
    let mut none = snap.clone();
    none.shots.clear();
    none.tick += 1;
    h.state_mut().snap = none;
    frame_at(&mut h, start + 0.02);
    h.get_by_label_contains("No shots yet");
    // Within the moment 1 was read on a tile, and the window says that
    // it did nothing.
    key_at(&mut h, Key::Num1, start + 0.10);
    assert_eq!(sent(&mut h), []);
    frame_at(&mut h, start + 0.12);
    assert!(said(&h));
    // Long after, 1 means nothing, and has meant nothing for as long
    // as anyone can have looked.
    let later = start + 0.10 + NOTICE_FOR.as_secs_f64() + 1.0;
    frame_at(&mut h, later);
    assert!(!said(&h));
    key_at(&mut h, Key::Num1, later + 0.5);
    h.run();
    assert_eq!(sent(&mut h), []);
    assert!(!said(&h));
}

#[test]
fn the_number_of_a_tile_that_has_just_gone_takes_its_take_with_it() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    // The last tile goes: 9 means nothing any more.
    let mut fewer = snap.clone();
    fewer.shots.pop();
    fewer.tick += 1;
    h.state_mut().snap = fewer;
    frame_at(&mut h, start + 0.02);
    keys_at(&mut h, &[Key::Num9, Key::Space], start + 0.12);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
}

#[test]
fn a_click_through_the_accessibility_tree_names_its_shot_and_counts() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let start = now(&h) + 1.0;
    frame_at(&mut h, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    h.get_by_label(&tile_name(6, &moved.shots[6]))
        .click_accesskit();
    frame_at(&mut h, start + 0.05);
    assert_eq!(sent(&mut h), [staged(&moved.shots[6])]);
    assert!(!said(&h));
    // The harness's own click is a pointer's, at the middle of the
    // tile: within the same moment it does not count.
    h.get_by_label(&tile_name(6, &moved.shots[6])).click();
    frame_at(&mut h, start + 0.10);
    assert_eq!(sent(&mut h), []);
    // A press that did not count holds a take back, and a click that
    // names its tile counts: the take after it is its own.
    h.get_by_label(&tile_name(6, &moved.shots[6]))
        .click_accesskit();
    frame_at(&mut h, start + 0.12);
    key_at(&mut h, Key::Space, start + 0.14);
    let named = moved.shots[6].id.clone();
    assert_eq!(
        sent(&mut h),
        [
            staged(&moved.shots[6]),
            EngineCommand::Cut {
                preview: Some(named)
            }
        ]
    );
}

/// The Space key going down (`pressed`) or up.
fn space(pressed: bool) -> Event {
    Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn a_click_counts_for_the_tile_that_its_button_went_down_on() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 6);
    let on = middle(&h, &snap, 7);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The window stood still while the seventh tile was double clicked
    // and the pointer went on to the eighth. The next frame has it all,
    // and egui looks for the widget of both presses where the pointer
    // is now: a double click on the eighth tile, which would cut it.
    for pressed in [true, false, true, false] {
        h.input_mut().events.push(button(at, pressed));
    }
    h.input_mut().events.push(Event::PointerMoved(on));
    frame_at(&mut h, start + 0.2);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // The same with one click: the eighth tile is not staged.
    let later = now(&h) + 1.0;
    point(&mut h, at, later);
    let events = [button(at, true), button(at, false)];
    h.input_mut().events.extend(events);
    h.input_mut().events.push(Event::PointerMoved(on));
    frame_at(&mut h, later + 0.2);
    assert_eq!(sent(&mut h), []);
    // A pointer that went on within the tile has not left it.
    let still = now(&h) + 1.0;
    point(&mut h, at, still);
    let events = [button(at, true), button(at, false)];
    h.input_mut().events.extend(events);
    let within = at + vec2(20.0, 10.0);
    h.input_mut().events.push(Event::PointerMoved(within));
    frame_at(&mut h, still + 0.2);
    assert_eq!(sent(&mut h), [staged(&snap.shots[6])]);
}

#[test]
fn a_click_that_the_pointer_carries_on_to_cut_takes_nothing() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let cut = h.get_by_label("CUT").rect().center();
    let at = middle(&h, &snap, 6);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The window stood still while a tile was clicked and the pointer
    // went on to CUT: egui gives that click to CUT, which would put on
    // air what preview held before.
    let events = [button(at, true), button(at, false)];
    h.input_mut().events.extend(events);
    h.input_mut().events.push(Event::PointerMoved(cut));
    frame_at(&mut h, start + 0.2);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // The same when CUT itself is clicked after the tile in that frame:
    // the click that was to stage the tile is lost, and the take was
    // meant for that tile.
    let again = now(&h) + 1.0;
    point(&mut h, at, again);
    let events = [
        button(at, true),
        button(at, false),
        Event::PointerMoved(cut),
        button(cut, true),
        button(cut, false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, again + 0.2);
    assert_eq!(sent(&mut h), []);
    // And when the pointer left the window from CUT in that frame:
    // egui looks where it was last.
    let gone = now(&h) + 1.0;
    point(&mut h, at, gone);
    let events = [
        button(at, true),
        button(at, false),
        Event::PointerMoved(cut),
        Event::PointerGone,
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, gone + 0.2);
    assert_eq!(sent(&mut h), []);
    // A click that one frame brings whole on CUT itself takes, with the
    // pointer resting there or a little on.
    let later = now(&h) + 1.0;
    point(&mut h, cut, later);
    let events = [button(cut, true), button(cut, false)];
    h.input_mut().events.extend(events);
    h.input_mut()
        .events
        .push(Event::PointerMoved(cut + vec2(3.0, 0.0)));
    frame_at(&mut h, later + 0.2);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview }]);
}

#[test]
fn a_click_on_a_tile_that_a_click_elsewhere_overtakes_did_not_count() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let cut = h.get_by_label("CUT").rect().center();
    let at = middle(&h, &snap, 6);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The button goes down on a tile, and the window stands still while
    // it is let go and CUT is clicked. egui reports the last click of a
    // frame alone: the one that was to stage the tile is dropped, and
    // CUT would put on air what preview held before.
    press_at(&mut h, at, start + 0.1);
    let events = [
        button(at, false),
        Event::PointerMoved(cut),
        button(cut, true),
        button(cut, false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 0.5);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // The same with a click where nothing is, and Space after it. egui
    // reports the click on the tile after all, and it is not the click
    // of the press that the frame let go last: it is refused, and the
    // take with it.
    let nothing = h.get_by_label("SHOTS").rect().center();
    let again = now(&h) + 1.0;
    point(&mut h, at, again);
    press_at(&mut h, at, again + 0.1);
    let events = [
        button(at, false),
        Event::PointerMoved(nothing),
        button(nothing, true),
        button(nothing, false),
        space(true),
        space(false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, again + 0.5);
    assert_eq!(sent(&mut h), []);
    // Let go on its own frame, the tile's click is the tile's.
    let later = now(&h) + 1.0;
    point(&mut h, at, later);
    press_at(&mut h, at, later + 0.1);
    release_at(&mut h, at, later + 0.2);
    assert_eq!(sent(&mut h), [staged(&snap.shots[6])]);
}

#[test]
fn a_click_that_the_pointer_carries_off_the_tiles_did_not_count() {
    let mut snap = nine_tiles();
    snap.switcher.preview = Some(snap.shots[0].id.clone());
    let mut h = window(snap.clone());
    let nothing = h.get_by_label("SHOTS").rect().center();
    let at = middle(&h, &snap, 6);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The window stood still while a tile was clicked, the pointer went
    // on to where nothing is, and Space was pressed. egui gives that
    // click to nothing, and the Space would put on air what preview
    // held before.
    let events = [
        button(at, true),
        button(at, false),
        Event::PointerMoved(nothing),
        space(true),
        space(false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 0.2);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
}

#[test]
fn a_click_on_a_tile_whose_shot_leaves_under_the_button_did_not_count() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 3);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    press_at(&mut h, at, start + 0.05);
    // The subject of the pressed tile leaves while the button is down.
    // egui forgets the press with its tile, and reports no click.
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.08);
    release_at(&mut h, at, start + 0.12);
    assert_eq!(sent(&mut h), []);
    // The Space that was to take the shot takes nothing: not what
    // preview held before.
    key_at(&mut h, Key::Space, start + 0.20);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    let later = now(&h) + 1.0;
    key_at(&mut h, Key::Space, later);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview }]);
}

#[test]
fn a_click_where_a_tile_has_just_gone_did_not_count() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 8);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The last tile leaves, and nothing takes its place.
    let mut fewer = snap.clone();
    fewer.shots.truncate(8);
    fewer.tick += 1;
    h.state_mut().snap = fewer.clone();
    frame_at(&mut h, start + 0.02);
    let there = under(&h, &fewer, at).map(|shot| shot.id);
    assert_eq!(there, None, "the place is empty");
    // A click there a tenth of a second later was meant for the tile
    // that stood there. No tile is left to refuse it, and the window
    // says it all the same, and holds the take that follows.
    click_at(&mut h, at, start + 0.12);
    key_at(&mut h, Key::Space, start + 0.20);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // Once the place has been seen empty for a moment, a click there is
    // a click on nothing, and a take is its own.
    let later = now(&h) + NOTICE_FOR.as_secs_f64() + 1.0;
    frame_at(&mut h, later);
    assert!(!said(&h));
    click_at(&mut h, at, later + 0.05);
    key_at(&mut h, Key::Space, later + 0.10);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview }]);
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_press_that_is_no_click_on_a_tile_that_leaves_is_not_spoken_of() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 3);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    press_at(&mut h, at, start + 0.05);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.08);
    // The button is held for longer than a click lasts.
    frame_at(&mut h, start + 0.60);
    release_at(&mut h, at, start + 1.20);
    h.run();
    assert_eq!(sent(&mut h), []);
    assert!(!said(&h));
}

#[test]
fn a_take_that_follows_a_click_in_one_frame_takes_what_the_click_staged() {
    let mut snap = nine_tiles();
    let old = Some(snap.shots[0].id.clone());
    snap.switcher.preview = old.clone();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 6);
    let seventh = snap.shots[6].clone();
    let take = |shot: &ShotView| EngineCommand::Cut {
        preview: Some(shot.id.clone()),
    };
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // "Click, Space" in a frame that took a fifth of a second: the
    // click stages the tile first, and the Space takes that tile.
    let events = [
        button(at, true),
        button(at, false),
        space(true),
        space(false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 0.2);
    assert_eq!(sent(&mut h), [staged(&seventh), take(&seventh)]);
    // The other way round the Space came first, for what preview held.
    let events = [
        space(true),
        space(false),
        button(at, true),
        button(at, false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 1.2);
    let first = EngineCommand::Cut {
        preview: old.clone(),
    };
    assert_eq!(sent(&mut h), [first, staged(&seventh)]);
    // A Space while the button is still down on another tile comes
    // before the click that the release makes, as it does in frames of
    // their own: it takes what was staged last, not the tile under the
    // button.
    let on = middle(&h, &snap, 7);
    let eighth = snap.shots[7].clone();
    point(&mut h, on, start + 2.0);
    let events = [button(on, true), space(true), space(false)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 2.2);
    assert_eq!(sent(&mut h), [take(&seventh)]);
    // The release and what follows it: a number after the click is
    // staged after it, and the take is that number's.
    let two = |pressed: bool| Event::Key {
        key: Key::Num2,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let events = [button(on, false), two(true), two(false), space(true)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 2.3);
    let second = snap.shots[1].clone();
    assert_eq!(
        sent(&mut h),
        [staged(&eighth), staged(&second), take(&second)]
    );
    h.input_mut().events.push(space(false));
    frame_at(&mut h, start + 2.4);
    // A number before the click and Space after it: the take is of the
    // shot that was staged last, the click's.
    let events = [
        two(true),
        two(false),
        button(at, true),
        button(at, false),
        space(true),
        space(false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 2.6);
    assert_eq!(
        sent(&mut h),
        [staged(&second), staged(&seventh), take(&seventh)]
    );

    // A subject leaves, and the frame a tenth of a second later brings
    // "click, Space": the click does not count, and its take takes
    // nothing.
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    point(&mut h, at, start + 3.0);
    assert_ne!(under(&h, &moved, at).map(|shot| shot.id), Some(seventh.id));
    let events = [
        button(at, true),
        button(at, false),
        space(true),
        space(false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 3.1);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // A number that follows such a click in its frame is a press of its
    // own and stages its tile; the take after both is held with the
    // click.
    let then = now(&h) + 1.0;
    let there = middle(&h, &moved, 4);
    let again = one_left(&moved);
    h.state_mut().snap = again.clone();
    point(&mut h, there, then);
    let fifth = moved.shots[4].id.clone();
    assert_ne!(under(&h, &again, there).map(|shot| shot.id), Some(fifth));
    let events = [
        button(there, true),
        button(there, false),
        two(true),
        two(false),
        space(true),
        space(false),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, then + 0.1);
    assert_eq!(sent(&mut h), [staged(&second)]);
}

#[test]
fn a_take_right_after_a_click_that_did_not_count_takes_nothing() {
    let mut snap = nine_tiles();
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = window(snap.clone());
    let cut = h.get_by_label("CUT").rect().center();
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    // A click a tenth of a second after the move, on a tile that was
    // another shot's and answers for the click: it stages nothing, and
    // the Space, the Enter and the CUT of its moment were meant for the
    // shot that it meant.
    let other = under(&h, &moved, at).expect("a tile stands there");
    assert_ne!(other.id, snap.shots[4].id);
    click_at(&mut h, at, start + 0.12);
    key_at(&mut h, Key::Space, start + 0.20);
    key_at(&mut h, Key::Enter, start + 0.25);
    click_at(&mut h, cut, start + 0.30);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    let later = now(&h) + 1.0;
    key_at(&mut h, Key::Space, later);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview }]);
}

#[test]
fn a_press_beside_a_tile_is_the_nearest_tiles_as_egui_has_it() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let left = h.get_by_label(&tile_name(3, &snap.shots[3])).rect();
    let right = h.get_by_label(&tile_name(4, &snap.shots[4])).rect();
    assert_eq!(right.left() - left.right(), 8.0, "a gap apart");
    let start = now(&h) + 1.0;
    // In the gap, nearer to the one or to the other.
    let off_left = left.right_center() + vec2(2.0, 0.0);
    let off_right = right.left_center() - vec2(2.0, 0.0);
    point(&mut h, off_left, start);
    click_at(&mut h, off_left, start + 0.05);
    assert_eq!(sent(&mut h), [staged(&snap.shots[3])]);
    point(&mut h, off_right, start + 1.0);
    click_at(&mut h, off_right, start + 1.05);
    assert_eq!(sent(&mut h), [staged(&snap.shots[4])]);
    // Halfway between the two it is the later one's.
    let between = left.right_center() + vec2(4.0, 0.0);
    point(&mut h, between, start + 2.0);
    click_at(&mut h, between, start + 2.05);
    assert_eq!(sent(&mut h), [staged(&snap.shots[4])]);
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_shot_that_takes_the_place_of_another_has_moved_there() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let at = middle(&h, &snap, 4);
    let tile = h.get_by_label(&tile_name(4, &snap.shots[4])).rect();
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // One subject goes and another comes on the same tick: as many
    // tiles, each where one stood, and the fifth shows another shot.
    let mut swapped = snap.clone();
    swapped.shots[4] =
        fixtures::subject_shot("stage/9/medium", ac_engine::ShotStatus::Tracking, 0.9);
    swapped.tick += 1;
    h.state_mut().snap = swapped.clone();
    frame_at(&mut h, start + 0.02);
    let there = h.get_by_label(&tile_name(4, &swapped.shots[4])).rect();
    assert_eq!(there, tile, "no tile has moved");
    click_at(&mut h, at, start + 0.12);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    let later = now(&h) + 1.0;
    click_at(&mut h, at, later);
    assert_eq!(sent(&mut h), [staged(&swapped.shots[4])]);
}

/// [`nine_tiles`] with the subject of its subject shots, so that their
/// menu has its buttons.
fn with_subject() -> EngineSnapshot {
    let mut snap = nine_tiles();
    let bbox = ac_core::Rect::new(0.4, 0.3, 0.2, 0.5);
    snap.subjects.push(SubjectView {
        source: SourceId("stage".into()),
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
    snap
}

#[test]
fn a_click_in_a_menu_is_not_a_click_on_the_tile_under_it() {
    let snap = with_subject();
    let mut h = window(snap.clone());
    // The menu of the second tile lies over other tiles too.
    h.get_by_label(&tile_name(1, &snap.shots[1]))
        .click_secondary();
    h.run();
    let item = h.get_by_label("Re-acquire at last box").rect().center();
    let beneath = under(&h, &snap, item).expect("a tile under the menu's button");
    assert_ne!(beneath.id, snap.shots[1].id, "another tile than the menu's");
    let start = now(&h) + 1.0;
    point(&mut h, item, start);
    press_at(&mut h, item, start + 0.05);
    // The shot of the tile under the button leaves while the button is
    // down. Had the press been that tile's, its click would have been
    // lost with the tile, and the window would say so.
    let mut fewer = snap.clone();
    fewer.shots.retain(|shot| shot.id != beneath.id);
    fewer.tick += 1;
    h.state_mut().snap = fewer;
    release_at(&mut h, item, start + 0.10);
    let reacquire = EngineCommand::Reacquire {
        source: SourceId("stage".into()),
        subject: SubjectId(1),
        bbox: snap.subjects[0].bbox,
    };
    assert_eq!(sent(&mut h), [reacquire]);
    h.run();
    assert!(!said(&h));
}

/// A snapshot with `count` subject shots after the wide.
fn many(count: usize) -> EngineSnapshot {
    let mut snap = snapshot();
    for i in 1..=count {
        snap.shots.push(fixtures::subject_shot(
            &format!("stage/{i}/medium"),
            ac_engine::ShotStatus::Tracking,
            0.9,
        ));
    }
    snap
}

/// Turns the wheel by `down` points over the pointer on a frame at
/// `time`, and draws the frames of the next three tenths of a second,
/// over which egui spreads the turn.
fn wheel<S>(h: &mut Harness<'_, S>, down: f32, time: f64) {
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -down),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    frame_at(h, time);
    for i in 1..=30 {
        frame_at(h, time + 0.01 * f64::from(i));
    }
}

#[test]
fn scrolling_the_tiles_is_the_operators_own_move() {
    // More tiles than the smallest window shows at once.
    let snap = many(60);
    let mut h = sized(snap.clone(), egui::Vec2::from(MIN_SIZE));
    let first = h.get_by_label(&tile_name(1, &snap.shots[1])).rect();
    let at = first.center();
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The wheel brings the next row under the pointer.
    wheel(&mut h, first.height() + 8.0, start + 0.02);
    let other = under(&h, &snap, at).expect("a tile under the pointer");
    assert_ne!(other.id, snap.shots[1].id, "the wheel moved the tiles");
    click_at(&mut h, at, start + 0.33);
    assert_eq!(sent(&mut h), [staged(&other)]);
    assert!(!said(&h));
    // A click counts as soon as the tiles have come to rest under the
    // pointer, with no moment to wait: the turn was the operator's.
    let turn = start + 1.0;
    h.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, first.height() + 8.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    frame_at(&mut h, turn);
    let mut rest = turn;
    let mut before = None;
    let back = loop {
        rest += 0.01;
        frame_at(&mut h, rest);
        let now_under = under(&h, &snap, at).map(|shot| shot.id);
        if now_under == before && now_under.as_ref() == Some(&snap.shots[1].id) {
            break snap.shots[1].clone();
        }
        assert!(rest < turn + 0.10, "the turn is over within a moment");
        before = now_under;
    };
    click_at(&mut h, at, rest + 0.01);
    assert_eq!(sent(&mut h), [staged(&back)]);
    assert!(!said(&h));
    wheel(&mut h, first.height() + 8.0, rest + 0.05);
    // And long after, with every layout that is kept drawn as it is
    // scrolled now, the tile beside it is that tile.
    let beside = at + vec2(first.width() + 8.0, 0.0);
    let next = under(&h, &snap, beside).expect("a tile beside it");
    assert_ne!(next.id, other.id);
    let later = start + 2.0;
    point(&mut h, beside, later);
    frame_at(&mut h, later + 0.5);
    click_at(&mut h, beside, later + 0.6);
    assert_eq!(sent(&mut h), [staged(&next)]);
    assert!(!said(&h));
    // The wheel back up is the operator's own as well.
    let back = later + 2.0;
    point(&mut h, at, back);
    wheel(&mut h, -(first.height() + 8.0), back + 0.02);
    let again = under(&h, &snap, at).expect("a tile under the pointer");
    assert_eq!(again.id, snap.shots[1].id, "the wheel moved the tiles back");
    click_at(&mut h, at, back + 0.33);
    assert_eq!(sent(&mut h), [staged(&again)]);
    assert!(!said(&h));
}

#[test]
fn tiles_that_the_list_pulls_back_into_view_have_moved() {
    let snap = many(60);
    let mut h = sized(snap.clone(), egui::Vec2::from(MIN_SIZE));
    let tile = |h: &Harness<'_, Window>, snap: &EngineSnapshot, i: usize| {
        h.get_by_label(&tile_name(i, &snap.shots[i])).rect()
    };
    let start = now(&h) + 1.0;
    let over = tile(&h, &snap, 1).center();
    point(&mut h, over, start);
    // The wheel takes the list to its end.
    wheel(&mut h, 5000.0, start + 0.02);
    let last = tile(&h, &snap, 60);
    let row = last.height() + 8.0;
    // A point on the tile over the last one,
    let at = last.center() - vec2(0.0, row - 30.0);
    point(&mut h, at, start + 0.5);
    let above = under(&h, &snap, at).expect("a tile over the last one");
    assert_ne!(above.id, snap.shots[60].id);
    // and the last row leaves: as many shots as stand in it.
    let gone = (0..=60)
        .filter(|&i| tile(&h, &snap, i).top() == last.top())
        .count();
    let mut fewer = snap.clone();
    fewer.shots.truncate(61 - gone);
    fewer.tick += 1;
    h.state_mut().snap = fewer.clone();
    let then = start + 1.0;
    frame_at(&mut h, then);
    // That frame drew the shorter list where it was scrolled to, and
    // egui has pulled it back into view by the next: the row over it
    // is under the pointer, and nobody scrolled it there.
    let there = under(&h, &fewer, at).map(|shot| shot.id);
    assert_eq!(there, Some(above.id.clone()));
    frame_at(&mut h, then + 0.01);
    let pulled = under(&h, &fewer, at).expect("a tile under the pointer");
    assert_ne!(pulled.id, above.id);
    click_at(&mut h, at, then + 0.10);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // A moment later it is the operator's choice of that tile.
    let later = now(&h) + 1.0;
    click_at(&mut h, at, later);
    assert_eq!(sent(&mut h), [staged(&pulled)]);
}

#[test]
fn a_press_beside_the_multiview_is_not_one_on_a_tile_scrolled_out_of_sight() {
    let mut snap = many(60);
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut h = sized(snap.clone(), egui::Vec2::from(MIN_SIZE));
    let rect =
        |h: &Harness<'_, Window>, i: usize| h.get_by_label(&tile_name(i, &snap.shots[i])).rect();
    let cut = h.get_by_label("CUT").rect().center();
    // A tile of the second row that CUT stands over, were the row
    // scrolled up to it.
    let hidden = (5..10)
        .find(|&i| rect(&h, i).x_range().contains(cut.x))
        .expect("a tile under CUT's column");
    let up = rect(&h, hidden).center().y - cut.y;
    let below = rect(&h, hidden + 10);
    let start = now(&h) + 1.0;
    let over = rect(&h, 2).center();
    point(&mut h, over, start);
    wheel(&mut h, up, start + 0.02);
    let scrolled = below.top() - rect(&h, hidden + 10).top();
    assert!((scrolled - up).abs() < 1.0, "scrolled {scrolled} for {up}");
    // CUT is pressed, and the shot of that tile leaves while the button
    // is down: the press was CUT's, and no click went missing.
    point(&mut h, cut, start + 1.0);
    press_at(&mut h, cut, start + 1.05);
    let mut fewer = snap.clone();
    fewer.shots.remove(hidden);
    fewer.tick += 1;
    h.state_mut().snap = fewer;
    release_at(&mut h, cut, start + 1.10);
    key_at(&mut h, Key::Space, start + 1.15);
    let take = EngineCommand::Cut { preview };
    assert_eq!(sent(&mut h), [take.clone(), take]);
    h.run();
    assert!(!said(&h));
}

#[test]
fn a_press_where_the_tiles_room_has_just_changed_did_not_count() {
    let mut snap = many(60);
    let preview = Some(snap.shots[0].id.clone());
    snap.switcher.preview = preview.clone();
    let mut failed = snap.clone();
    failed.output.state = OutputState::Failed("ffmpeg exited with status 1".into());
    failed.tick += 1;
    let acknowledge = "Acknowledge: output failed: ffmpeg exited with status 1";
    // Where the alarm of a failed output has its row, over the status
    // bar: in the foot of the room that the tiles have without it.
    let row = {
        let mut alarmed = sized(failed.clone(), egui::Vec2::from(MIN_SIZE));
        alarmed.step();
        alarmed.get_by_label(acknowledge).rect()
    };
    let mut h = sized(snap.clone(), egui::Vec2::from(MIN_SIZE));
    let at = egui::pos2(middle(&h, &snap, 2).x, row.top() + 1.0);
    let there = under(&h, &snap, at).expect("a tile where the alarm will be");
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // A press there stages that tile.
    click_at(&mut h, at, start + 0.1);
    assert_eq!(sent(&mut h), [staged(&there)]);
    // The output fails, and the alarm takes the foot of the tiles' room
    // (its row is laid out on the second frame). A press there a tenth
    // of a second later was aimed at the tile, and lands on the alarm:
    // it did nothing, and the Space after it was meant for that tile.
    h.state_mut().snap = failed.clone();
    frame_at(&mut h, start + 1.00);
    frame_at(&mut h, start + 1.01);
    assert!(h.query_by_label(acknowledge).is_some());
    click_at(&mut h, at, start + 1.10);
    key_at(&mut h, Key::Space, start + 1.20);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    // A moment later a press there is one on the alarm, and says
    // nothing of the tiles.
    let later = now(&h) + NOTICE_FOR.as_secs_f64() + 1.0;
    frame_at(&mut h, later);
    assert!(!said(&h));
    click_at(&mut h, at, later + 0.1);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(!said(&h));
    // The output is stopped and the alarm goes: the tile's foot is back
    // where its row was. A press there a tenth of a second later was
    // aimed at the alarm.
    let then = now(&h) + 1.0;
    let mut stopped = snap.clone();
    stopped.tick = failed.tick + 1;
    h.state_mut().snap = stopped;
    frame_at(&mut h, then);
    frame_at(&mut h, then + 0.01);
    assert!(h.query_by_label(acknowledge).is_none());
    click_at(&mut h, at, then + 0.10);
    assert_eq!(sent(&mut h), []);
    h.run();
    assert!(said(&h));
    let last = now(&h) + 1.0;
    click_at(&mut h, at, last);
    assert_eq!(sent(&mut h), [staged(&there)]);
}

mod after;
