//! What follows a press that did not count, press by press, and what a
//! press is lost to.
//!
//! A take within a moment of a press that did not count takes nothing,
//! until a press counts that was made after it. These tests put the
//! presses in the orders that try that: a press on CUT in the frame
//! that lets go of a refused click, a click whose button was down while
//! a key did not count, a row of quick clicks after a move, a click
//! that a frame which stood still carries on to Accept, and a press
//! under another tile's hover text, which egui gives to nothing.

use super::*;

/// The 7 key going down (`pressed`) or up.
fn seven(pressed: bool) -> Event {
    Event::Key {
        key: Key::Num7,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// Nine tiles with the first one's shot on preview, in a window.
fn staged_first() -> (EngineSnapshot, Harness<'static, Window>) {
    let mut snap = nine_tiles();
    snap.switcher.preview = Some(snap.shots[0].id.clone());
    let h = window(snap.clone());
    (snap, h)
}

#[test]
fn cut_pressed_in_the_frame_that_lets_go_of_a_click_that_did_not_count_takes_nothing() {
    let (snap, mut h) = staged_first();
    let cut = h.get_by_label("CUT").rect().center();
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    let other = under(&h, &moved, at).expect("a tile under the pointer");
    assert_ne!(other.id, snap.shots[4].id);
    // The button goes down on the tile a tenth of a second after the
    // move: it was aimed at the shot that stood there before.
    press_at(&mut h, at, start + 0.12);
    // The window stands still for a fifth of a second. The next frame
    // brings the release, the way to CUT and the press on CUT: nobody
    // knows that the click did not count when CUT is pressed.
    let events = [
        button(at, false),
        Event::PointerMoved(cut),
        button(cut, true),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 0.32);
    assert_eq!(sent(&mut h), [], "the click on the tile does not count");
    // CUT is let go three tenths of a second later: long after the
    // click, and pressed right after it.
    frame_at(&mut h, start + 0.45);
    frame_at(&mut h, start + 0.60);
    assert!(said(&h));
    release_at(&mut h, cut, start + 0.62);
    assert_eq!(sent(&mut h), []);

    // The same with the press on CUT on a frame of its own.
    let (snap, mut h) = staged_first();
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    h.state_mut().snap = one_left(&snap);
    frame_at(&mut h, start + 0.02);
    press_at(&mut h, at, start + 0.12);
    release_at(&mut h, at, start + 0.32);
    h.input_mut().events.push(Event::PointerMoved(cut));
    press_at(&mut h, cut, start + 0.33);
    frame_at(&mut h, start + 0.60);
    release_at(&mut h, cut, start + 0.62);
    assert_eq!(sent(&mut h), []);

    // And a press on CUT a moment after the click takes.
    let (snap, mut h) = staged_first();
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    h.state_mut().snap = one_left(&snap);
    frame_at(&mut h, start + 0.02);
    press_at(&mut h, at, start + 0.12);
    release_at(&mut h, at, start + 0.32);
    assert_eq!(sent(&mut h), []);
    h.input_mut().events.push(Event::PointerMoved(cut));
    frame_at(&mut h, start + 0.40);
    let after = start + 0.32 + MOMENT + 0.01;
    frame_at(&mut h, after);
    press_at(&mut h, cut, after + 0.02);
    release_at(&mut h, cut, after + 0.06);
    let preview = snap.switcher.preview.clone();
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview }]);
}

#[test]
fn a_click_ends_the_wait_only_of_what_was_pressed_before_its_button_went_down() {
    // The button is down on a tile that kept its place while 7 is
    // pressed, which was read on another shot and does not count. The
    // click counts when it is let go, and the 7 is the later press of
    // the two: Space within a moment of it takes nothing.
    let (snap, mut h) = staged_first();
    let at = middle(&h, &snap, 2);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    h.state_mut().snap = one_left(&snap);
    frame_at(&mut h, start + 0.02);
    press_at(&mut h, at, start + 0.10);
    key_at(&mut h, Key::Num7, start + 0.13);
    assert_eq!(sent(&mut h), []);
    release_at(&mut h, at, start + 0.16);
    assert_eq!(sent(&mut h), [staged(&snap.shots[2])]);
    key_at(&mut h, Key::Space, start + 0.20);
    assert_eq!(sent(&mut h), []);
    assert!(said(&h));

    // The same when one frame brings the release and then the 7: the
    // click is judged as that frame is drawn, after the key.
    let (snap, mut h) = staged_first();
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    h.state_mut().snap = one_left(&snap);
    frame_at(&mut h, start + 0.02);
    press_at(&mut h, at, start + 0.10);
    let events = [button(at, false), seven(true), seven(false)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 0.14);
    assert_eq!(sent(&mut h), [staged(&snap.shots[2])]);
    key_at(&mut h, Key::Space, start + 0.19);
    assert_eq!(sent(&mut h), []);

    // A click whose button goes down after the 7 is the later press:
    // it counts, and Space right after it takes its tile.
    let (snap, mut h) = staged_first();
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    h.state_mut().snap = one_left(&snap);
    frame_at(&mut h, start + 0.02);
    key_at(&mut h, Key::Num7, start + 0.08);
    assert_eq!(sent(&mut h), []);
    press_at(&mut h, at, start + 0.10);
    release_at(&mut h, at, start + 0.13);
    key_at(&mut h, Key::Space, start + 0.17);
    let third = snap.shots[2].clone();
    let take = EngineCommand::Cut {
        preview: Some(third.id.clone()),
    };
    assert_eq!(sent(&mut h), [staged(&third), take]);
}

#[test]
fn every_click_of_a_quick_row_after_a_move_is_spoken_of_and_holds_the_take() {
    let (snap, mut h) = staged_first();
    let at = middle(&h, &snap, 4);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    let moved = one_left(&snap);
    h.state_mut().snap = moved.clone();
    frame_at(&mut h, start + 0.02);
    let there = under(&h, &moved, at).expect("a tile stands there");
    assert_ne!(there.id, snap.shots[4].id);
    frame_at(&mut h, start + 0.04);
    // The first click, a tenth of a second after the move.
    press_at(&mut h, at, start + 0.10);
    release_at(&mut h, at, start + 0.14);
    frame_at(&mut h, start + 0.20);
    assert!(said(&h), "the first click is spoken of");
    // The operator presses again, as the window asks, a fifth of a
    // second later, and once more a fifth of a second after that, on a
    // tile that has stood for half a second by then. Each follows the
    // one before it as the second click of a double click does.
    frame_at(&mut h, start + 0.30);
    press_at(&mut h, at, start + 0.32);
    release_at(&mut h, at, start + 0.36);
    frame_at(&mut h, start + 0.44);
    press_at(&mut h, at, start + 0.52);
    release_at(&mut h, at, start + 0.56);
    assert_eq!(sent(&mut h), []);
    frame_at(&mut h, start + 0.64);
    // Space, a sixth of a second after the third click, takes nothing.
    key_at(&mut h, Key::Space, start + 0.72);
    assert_eq!(sent(&mut h), []);
    // The third is spoken of as the others were: its notice still
    // shows when the second one's would have gone.
    let shown = NOTICE_FOR.as_secs_f64();
    frame_at(&mut h, start + 0.46 + shown);
    assert!(said(&h), "the third click is spoken of");
    // A click on its own, after a look, is the operator's choice.
    click_at(&mut h, at, start + 0.56 + shown + 1.0);
    assert_eq!(sent(&mut h), [staged(&there)]);
}

#[test]
fn a_click_that_the_pointer_carries_on_to_accept_takes_nothing() {
    let mut snap = nine_tiles();
    snap.switcher.preview = Some(snap.shots[0].id.clone());
    snap.director.mode = DirectorMode::Suggest;
    snap.director.suggestion = Some(snap.shots[1].id.clone());
    let mut h = window(snap.clone());
    let accept = h.get_by_label("Accept").rect().center();
    let at = middle(&h, &snap, 6);
    let start = now(&h) + 1.0;
    point(&mut h, at, start);
    // The window stood still while the seventh tile was clicked and the
    // pointer went on to Accept: egui gives that click to Accept, which
    // would stage the suggestion and take it.
    let events = [
        button(at, true),
        button(at, false),
        Event::PointerMoved(accept),
    ];
    h.input_mut().events.extend(events);
    frame_at(&mut h, start + 0.2);
    assert_eq!(sent(&mut h), []);
    frame_at(&mut h, start + 0.3);
    assert!(said(&h));
    // A click on Accept itself accepts.
    frame_at(&mut h, start + 0.9);
    click_at(&mut h, accept, start + 1.0);
    let shot = snap.shots[1].id.clone();
    assert_eq!(sent(&mut h), [EngineCommand::AcceptSuggestion { shot }]);
}

/// What the window sends and whether it says that a press did nothing,
/// for a click on the fifth tile and Space after it, when the frame that
/// brings the click's press also brings the pointer there from the
/// second tile, where it rested for `rest` seconds (long enough for that
/// tile's hover text to come up, or not); that frame comes `gap` seconds
/// after the one before it. Last, whether the hover text was up.
fn click_under_hover_text(rest: f64, gap: f64) -> (Vec<EngineCommand>, bool, bool) {
    let (snap, mut h) = staged_first();
    let over = middle(&h, &snap, 1);
    let below = h.get_by_label(&tile_name(4, &snap.shots[4])).rect();
    let start = now(&h) + 1.0;
    point(&mut h, over, start);
    let mut time = start;
    while time < start + rest {
        time += 0.05;
        frame_at(&mut h, time);
    }
    let tip = h
        .query_all_by_label_contains("double-click: cut")
        .map(|node| node.rect())
        .next();
    // A place near the top of the fifth tile, where the second tile's
    // hover text lies when it is up.
    let at = egui::pos2(below.center().x, below.top() + 18.0);
    if let Some(tip) = tip {
        assert!(tip.shrink(5.0).contains(at), "{tip:?} {at:?}");
    }
    assert!(below.contains(at));
    // The window stood still while the pointer went there and the
    // button went down.
    let events = [Event::PointerMoved(at), button(at, true)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, time + gap);
    release_at(&mut h, at, time + gap + 0.04);
    key_at(&mut h, Key::Space, time + gap + 0.10);
    let commands = sent(&mut h);
    h.run();
    (commands, said(&h), tip.is_some())
}

#[test]
fn a_press_under_the_hover_text_of_another_tile_is_spoken_of() {
    let snap = nine_tiles();
    let fifth = snap.shots[4].clone();
    let take = EngineCommand::Cut {
        preview: Some(fifth.id.clone()),
    };
    // With no hover text up, the click stages the tile and Space cuts
    // it.
    let (commands, said, tip) = click_under_hover_text(0.2, 0.2);
    assert!(!tip, "no hover text yet");
    assert_eq!(commands, [staged(&fifth), take]);
    assert!(!said);
    // With the hover text of the tile above over that place in the
    // frame before, egui gives the press to nothing. The tile had stood
    // for seconds: the window says that the press did nothing, and the
    // Space after it takes nothing. The frame that brings the pointer
    // and the press comes a sixtieth of a second after the one before
    // it, or a fifth of one.
    for gap in [0.016, 0.2] {
        let (commands, said, tip) = click_under_hover_text(1.0, gap);
        assert!(tip, "the hover text is up");
        assert_eq!(commands, [], "gap {gap}");
        assert!(said, "gap {gap}");
    }
}

#[test]
fn a_press_a_frame_after_the_pointer_left_the_tile_above_counts() {
    let (snap, mut h) = staged_first();
    let over = middle(&h, &snap, 1);
    let below = h.get_by_label(&tile_name(4, &snap.shots[4])).rect();
    let start = now(&h) + 1.0;
    point(&mut h, over, start);
    let mut time = start;
    while time < start + 1.0 {
        time += 0.05;
        frame_at(&mut h, time);
    }
    let mut tips = h.query_all_by_label_contains("double-click: cut");
    assert!(tips.next().is_some(), "the hover text is up");
    drop(tips);
    // The pointer comes under the hover text on a frame of its own: the
    // hover text is gone by the next one, which brings the press.
    let at = egui::pos2(below.center().x, below.top() + 18.0);
    point(&mut h, at, time + 0.016);
    press_at(&mut h, at, time + 0.032);
    release_at(&mut h, at, time + 0.07);
    key_at(&mut h, Key::Space, time + 0.13);
    let fifth = snap.shots[4].clone();
    let take = EngineCommand::Cut {
        preview: Some(fifth.id.clone()),
    };
    assert_eq!(sent(&mut h), [staged(&fifth), take]);
}

#[test]
fn clicks_that_follow_one_lost_under_a_hover_text_are_spoken_of() {
    let (snap, mut h) = staged_first();
    let over = middle(&h, &snap, 1);
    let below = h.get_by_label(&tile_name(4, &snap.shots[4])).rect();
    let start = now(&h) + 1.0;
    point(&mut h, over, start);
    let mut time = start;
    while time < start + 1.0 {
        time += 0.05;
        frame_at(&mut h, time);
    }
    let at = egui::pos2(below.center().x, below.top() + 18.0);
    let events = [Event::PointerMoved(at), button(at, true)];
    h.input_mut().events.extend(events);
    frame_at(&mut h, time + 0.016);
    release_at(&mut h, at, time + 0.06);
    // Twice more, a fifth of a second apart: each follows a click that
    // did not count.
    press_at(&mut h, at, time + 0.22);
    release_at(&mut h, at, time + 0.26);
    press_at(&mut h, at, time + 0.42);
    release_at(&mut h, at, time + 0.46);
    assert_eq!(sent(&mut h), []);
    // The notice is as new as the last of them: it still shows when
    // the second one's would have gone.
    let shown = NOTICE_FOR.as_secs_f64();
    frame_at(&mut h, time + 0.36 + shown);
    assert!(said(&h));
    // After a look, the tile takes its click.
    click_at(&mut h, at, time + 0.46 + shown + 1.0);
    assert_eq!(sent(&mut h), [staged(&snap.shots[4])]);
}
