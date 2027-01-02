//! What a press counts for, on layouts handed in by hand: no window, and
//! time as the tests give it.
//!
//! The frames here are a thirty-second of a second apart unless a test
//! says when they are, so a moment is eight of them, and every time is
//! a number that a float holds exactly. A layout that frame `n` draws
//! for the first time is seen from frame `n + 1`, and a press that frame
//! `m` brings is as old as frame `m - 1`: it counts for that layout from
//! frame `n + 10` on.

use super::*;
use eframe::egui::{Event, Modifiers, PointerButton, pos2, vec2};

/// The width of a tile in these layouts.
const WIDE: f32 = 100.0;
/// The height of a tile in these layouts.
const HIGH: f32 = 80.0;
/// How many frames make a moment.
const FRAMES: u32 = 8;
/// The longest that the two clicks of a double click are apart in these
/// tests: twelve frames. (egui's own is three tenths of a second, which
/// no float holds exactly.)
const DOUBLE: f64 = 0.375;
/// How far the pointer may wander during a click in these tests, as egui
/// has it.
const REACH: f32 = 6.0;

/// The part of the window in which the layouts of these tests are shown:
/// room for three rows of tiles.
fn view() -> Rect {
    Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 300.0))
}

/// A point of the window beside the multiview: a button.
fn beside() -> Pos2 {
    pos2(500.0, 500.0)
}

/// The shot called `name`.
fn shot(name: &str) -> ShotId {
    ShotId(name.into())
}

/// A row of tiles from the left of the window, a gap apart, one for each
/// of `names` in their order.
fn row(names: &[&str]) -> Vec<Place> {
    names
        .iter()
        .enumerate()
        .map(|(i, name)| Place {
            rect: Rect::from_min_size(pos2(i as f32 * (WIDE + GAP), 0.0), vec2(WIDE, HIGH)),
            shot: shot(name),
        })
        .collect()
}

/// The middle of the tile at `index` of a [`row`].
fn middle(index: usize) -> Pos2 {
    pos2(index as f32 * (WIDE + GAP) + WIDE / 2.0, HIGH / 2.0)
}

/// When frame `n` begins.
fn time(n: u32) -> f64 {
    f64::from(n) / 32.0
}

/// Places, and the frames that a test has drawn into them.
#[derive(Debug, Default)]
struct Window {
    /// The places.
    places: Places,
    /// The number of the next frame.
    next: u32,
    /// The input of the next frame has begun.
    begun: bool,
    /// The room in which the next frames show their tiles, where it is
    /// not [`view`].
    room: Option<Rect>,
}

impl Window {
    /// A window that has shown `names` for long: frames 0 to 20.
    fn shown(names: &[&str]) -> Self {
        let mut window = Self::default();
        window.draw(20, names);
        window
    }

    /// Draws every frame up to and with frame `last`, each with `names`
    /// in a [`row`] and nothing scrolled.
    fn draw(&mut self, last: u32, names: &[&str]) {
        while self.next <= last {
            self.layout(row(names));
        }
    }

    /// Draws the next frame with `layout`, nothing scrolled.
    fn layout(&mut self, layout: Vec<Place>) {
        self.scrolled(Vec2::ZERO, Vec2::ZERO, layout);
    }

    /// Draws the next frame with `layout`, the multiview `scrolled` and
    /// `pulled` back that far. A frame whose input the test has not
    /// begun brought nothing.
    fn scrolled(&mut self, scrolled: Vec2, pulled: Vec2, layout: Vec<Place>) {
        if !std::mem::take(&mut self.begun) {
            self.places.begin(None, REACH, false);
        }
        let room = self.room.unwrap_or_else(view);
        self.places
            .drawn(time(self.next), room, scrolled, pulled, layout);
        self.next += 1;
    }

    /// The input of the next frame begins: egui looks for the widget of
    /// its presses at `looked`, and counts a release that it brings as
    /// a click (`clicked`).
    fn input(&mut self, looked: Pos2, clicked: bool) {
        self.places.begin(Some(looked), REACH, clicked);
        self.begun = true;
    }

    /// The input of the next frame begins, with a release that is a
    /// click to egui if it brings one.
    fn begin(&mut self, looked: Pos2) {
        self.input(looked, true);
    }

    /// The frame whose input has begun brings a press (`true`) or a
    /// release of the primary button at `at`, with nothing afloat there.
    fn button(&mut self, at: Pos2, pressed: bool) {
        self.over(at, Over::Nothing, pressed);
    }

    /// The same with `over` the place what lies there on a layer of
    /// its own.
    fn over(&mut self, at: Pos2, over: Over, pressed: bool) {
        self.places.button(time(self.next), at, over, pressed);
    }

    /// The input of the next frame is these presses (`true`) and
    /// releases of the primary button, all with the pointer at `at`.
    fn buttons(&mut self, at: Pos2, buttons: &[bool]) {
        self.begin(at);
        for pressed in buttons {
            self.button(at, *pressed);
        }
    }

    /// The input of the next frame is a whole click at `at` on something
    /// that floats over the tiles there.
    fn afloat(&mut self, at: Pos2) {
        self.begin(at);
        for pressed in [true, false] {
            self.over(at, Over::Afloat, pressed);
        }
    }

    /// Whether a click on CUT that egui reports with the next frame
    /// takes.
    fn take(&mut self) -> bool {
        self.places.take_clicked(time(self.next))
    }

    /// What the click is that egui reports with the next frame on the
    /// tile of `name`, as one that `follows` another or not.
    fn reported(&mut self, name: &str, follows: bool) -> Click {
        let now = time(self.next);
        self.places
            .click(now, &shot(name), follows.then_some(DOUBLE))
    }

    /// The next frame brings a press at `at`.
    fn press(&mut self, at: Pos2) {
        self.buttons(at, &[true]);
    }

    /// The next frame brings the release of the press that is held,
    /// with the pointer anywhere, and egui reports the click on the tile
    /// of `name`, as one that `follows` another or not: what it is.
    fn release(&mut self, name: &str, follows: bool) -> Click {
        self.buttons(beside(), &[false]);
        self.reported(name, follows)
    }

    /// The next frame brings a whole click at `at`, which egui reports
    /// on the tile of `name` as a click on its own: whether it counts,
    /// as a staging.
    fn click(&mut self, at: Pos2, name: &str) -> bool {
        self.press(at);
        self.release(name, false) == Click::Stage
    }

    /// The same for a click that egui counts as following another:
    /// what it is.
    fn second(&mut self, at: Pos2, name: &str) -> Click {
        self.press(at);
        self.release(name, true)
    }

    /// The next frame brings the number key of the tile at `index`, which
    /// `name` carries now: whether it counts.
    fn key(&mut self, index: usize, name: Option<&str>) -> bool {
        let shot = name.map(shot);
        self.places.key(time(self.next), index, shot.as_ref())
    }

    /// Whether a press did not count since the test last asked.
    fn missed(&mut self) -> bool {
        self.places.take_missed()
    }
}

#[test]
fn a_press_counts_for_the_shot_that_has_stood_at_its_place() {
    let mut window = Window::shown(&["a", "b", "c"]);
    for (index, name) in ["a", "b", "c"].into_iter().enumerate() {
        assert!(window.click(middle(index), name));
        assert!(window.key(index, Some(name)));
    }
    assert!(!window.missed());
    // Not for a shot that egui found there and no layout had there.
    assert!(!window.click(middle(0), "b"));
    assert!(window.missed());
    assert!(!window.missed(), "said once");
    assert!(!window.key(0, Some("b")));
    assert!(window.missed());
}

#[test]
fn a_moment_is_a_quarter_of_a_second_between_the_two_frames_that_bound_it() {
    assert_eq!(time(FRAMES) - time(0), MOMENT);
    let mut window = Window::shown(&["a", "b"]);
    // "a" leaves on frame 21: "b" stands first and carries its number.
    // Frame 22 has shown that, and a press that frame 30 brings is as
    // old as frame 29: seven frames after it, not yet a moment.
    window.draw(21 + FRAMES, &["b"]);
    assert_eq!(window.next, 30);
    assert!(!window.click(middle(0), "b"));
    assert!(!window.key(0, Some("b")));
    assert!(window.missed());
    // One frame on it is a moment.
    window.draw(30, &["b"]);
    assert!(window.click(middle(0), "b"));
    assert!(window.key(0, Some("b")));
    assert!(!window.missed());
}

#[test]
fn no_press_counts_before_the_tiles_have_been_seen_for_a_moment() {
    let mut window = Window::default();
    assert!(!window.click(middle(0), "a"), "nothing drawn yet");
    assert!(!window.key(0, Some("a")));
    assert!(window.missed());
    // The window opens on frame 0, and frame 1 has shown its tiles.
    window.draw(FRAMES, &["a", "b"]);
    assert!(!window.click(middle(0), "a"));
    assert!(!window.key(1, Some("b")));
    assert!(window.missed());
    window.draw(FRAMES + 1, &["a", "b"]);
    assert!(window.click(middle(0), "a"));
    assert!(window.key(1, Some("b")));
}

#[test]
fn a_window_that_stood_still_only_lengthens_the_moment() {
    // The frame that first draws a move takes three seconds, as one
    // that restarts a studio does: its time is that of its beginning,
    // and the press that the next frame brings was made while the
    // window still showed what it showed before.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(21, &["b"]);
    let after = time(21) + 3.0;
    window
        .places
        .drawn(after, view(), Vec2::ZERO, Vec2::ZERO, row(&["b"]));
    assert!(!window.click(middle(0), "b"));
    // The layout is seen from that frame, and a press counts for it
    // that is as old as a frame a moment later.
    let frame = 1.0 / 32.0;
    window.places.drawn(
        after + MOMENT - frame,
        view(),
        Vec2::ZERO,
        Vec2::ZERO,
        row(&["b"]),
    );
    assert!(!window.click(middle(0), "b"));
    window
        .places
        .drawn(after + MOMENT, view(), Vec2::ZERO, Vec2::ZERO, row(&["b"]));
    assert!(window.click(middle(0), "b"));

    // A move is drawn and seen, and then the window stands still for
    // half a second. The press that the next frame brings may be as
    // old as the frame before the standstill, a frame after the move.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(22, &["b"]);
    assert!(!window.click(middle(0), "b"));
    let after = time(22) + 0.5;
    window
        .places
        .drawn(after, view(), Vec2::ZERO, Vec2::ZERO, row(&["b"]));
    // And the one after that is as old as the frame that ended it.
    assert!(window.click(middle(0), "b"));
}

#[test]
fn a_second_pass_of_a_frame_is_not_a_later_frame() {
    let mut window = Window::shown(&["a", "b"]);
    // Frame 21 is drawn twice, and so is every frame after it: the
    // layout is still seen from frame 22, not from the second pass of
    // frame 21.
    for frame in 21..=21 + FRAMES {
        for _pass in 0..2 {
            window
                .places
                .drawn(time(frame), view(), Vec2::ZERO, Vec2::ZERO, row(&["b"]));
        }
    }
    window.next = 30;
    assert!(!window.click(middle(0), "b"));
    window.draw(30, &["b"]);
    assert!(window.click(middle(0), "b"));
}

#[test]
fn a_shot_must_have_stood_there_through_the_whole_moment() {
    let mut window = Window::shown(&["a", "b"]);
    // "b" stands first for two frames and then "a" is back.
    window.draw(22, &["b"]);
    window.draw(25, &["a", "b"]);
    // A moment before and now it is "a" there, and between the two it
    // was not.
    assert!(!window.click(middle(0), "a"));
    assert!(!window.key(0, Some("a")));
    // Not until the layout with "b" first is older than a moment: it
    // was last drawn on frame 22, so frame 23 is the first that shows
    // "a" again, and the moment runs from there.
    window.draw(23 + FRAMES, &["a", "b"]);
    assert!(!window.click(middle(0), "a"));
    window.draw(24 + FRAMES, &["a", "b"]);
    assert!(window.click(middle(0), "a"));
    assert!(window.key(0, Some("a")));
}

#[test]
fn moves_that_follow_one_another_are_each_given_their_moment() {
    let mut window = Window::shown(&["a", "b", "c", "d"]);
    window.draw(23, &["b", "c", "d"]);
    // A moment after the first move, on frame 21, and not after the
    // second, on frame 24.
    window.draw(21 + FRAMES + 1, &["c", "d"]);
    assert!(!window.click(middle(0), "c"));
    assert!(!window.click(middle(1), "d"));
    assert!(window.missed());
    // A moment after the second, its layout is all there is to hold a
    // press against.
    window.draw(24 + FRAMES, &["c", "d"]);
    assert!(!window.click(middle(0), "c"));
    window.draw(24 + FRAMES + 1, &["c", "d"]);
    assert!(window.click(middle(0), "c"));
    assert!(window.click(middle(1), "d"));
    assert_eq!(window.places.layouts.len(), 1);
}

#[test]
fn a_tile_that_was_fitted_anew_and_is_still_under_the_pointer_counts() {
    let mut window = Window::shown(&["a", "b"]);
    // Half as large, from the same corner: the middle of the old "a"
    // is the corner of the new, and the old "b" is nowhere near.
    let smaller: Vec<Place> = row(&["a", "b"])
        .into_iter()
        .map(|place| Place {
            rect: Rect::from_min_size(
                (place.rect.min.to_vec2() * 0.5).to_pos2(),
                place.rect.size() * 0.5,
            ),
            shot: place.shot,
        })
        .collect();
    window.layout(smaller.clone());
    window.layout(smaller);
    let at = pos2(WIDE / 2.0 - 1.0, HIGH / 2.0 - 1.0);
    assert!(window.click(at, "a"));
    // Where the old "a" was and the new "b" is, the click is "a"'s no
    // more, and not yet "b"'s.
    let at = pos2(WIDE / 2.0 + GAP / 2.0 + 10.0, HIGH / 4.0);
    assert!(!window.click(at, "b"));
    assert!(!window.click(at, "a"));
}

#[test]
fn a_press_in_a_gap_is_the_nearest_tiles() {
    let mut window = Window::shown(&["a", "b"]);
    // egui gives a press just off a tile to that tile.
    let off_a = pos2(WIDE + 1.0, HIGH / 2.0);
    let off_b = pos2(WIDE + GAP - 1.0, HIGH / 2.0);
    assert!(window.click(off_a, "a"));
    assert!(window.click(off_b, "b"));
    assert!(!window.click(off_a, "b"));
    // Halfway between two tiles it gives it to the later one.
    let between = pos2(WIDE + GAP / 2.0, HIGH / 2.0);
    assert!(window.click(between, "b"));
    assert!(!window.click(between, "a"));
    // Further from every tile than a gap is wide, nothing stood there.
    let far = pos2(0.0, HIGH + GAP + 1.0);
    assert!(!window.click(far, "a"));
    let near = pos2(0.0, HIGH + GAP);
    assert!(window.click(near, "a"));
}

#[test]
fn a_click_is_judged_when_its_button_goes_down() {
    // "a" leaves on frame 21, and a press a few frames later is held
    // until long after: it was aimed at "a" all the same.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(24, &["b"]);
    window.press(middle(0));
    window.draw(60, &["b"]);
    assert_eq!(window.release("b", false), Click::Nothing);
    assert!(window.missed());
    // A press on "b" where it has stood for long, which leaves that
    // place while the button is down: egui reports the click on the
    // tile that was pressed, and it was aimed at that tile.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(1));
    window.draw(23, &["b"]);
    assert_eq!(window.release("b", false), Click::Stage);
    assert!(!window.missed());
    // The pointer has gone elsewhere by the time the button is let go:
    // the press is where it was.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(1));
    window.buttons(middle(0), &[false]);
    assert_eq!(window.reported("b", false), Click::Stage);
}

#[test]
fn a_release_of_a_press_that_no_frame_told_of_counts_for_nothing() {
    let mut window = Window::shown(&["a", "b"]);
    assert_eq!(window.release("a", false), Click::Nothing);
    assert!(window.missed());
    // Nor does a press beside the tiles that egui gives to one.
    window.buttons(beside(), &[true, false]);
    assert_eq!(window.reported("a", false), Click::Nothing);
    assert!(window.missed());
    // A press that was let go is not the press of a later release.
    assert!(window.click(middle(0), "a"));
    assert_eq!(window.release("a", false), Click::Nothing);
    assert!(window.missed());
}

#[test]
fn a_double_click_cuts_only_the_shot_that_both_its_clicks_were_on() {
    let mut window = Window::shown(&["a", "b"]);
    let at = middle(0);
    assert!(window.click(at, "a"));
    assert_eq!(window.second(at, "a"), Click::Cut);
    assert!(!window.missed());
    // "a" leaves between the two clicks of the next one, and the second
    // comes a moment after "b" was seen there: on its own it would be
    // a click on "b", and it follows one that was aimed at "a".
    window.draw(40, &["a", "b"]);
    assert!(window.click(at, "a"));
    window.draw(41 + FRAMES + 1, &["b"]);
    assert_eq!(window.second(at, "b"), Click::Nothing);
    assert!(window.missed());
    // A third that follows those two does not count either. It is
    // said as they were, and a take right after it takes nothing: the
    // operator pressed again, as the window asked.
    window.draw(41 + 2 * FRAMES + 2, &["b"]);
    assert!(!window.places.missed_lately());
    assert_eq!(window.second(at, "b"), Click::Nothing);
    assert!(window.missed());
    assert!(window.places.missed_lately());
    // A click on its own is the operator's choice again, and the first
    // of the next double click.
    assert!(window.click(at, "b"));
    assert_eq!(window.second(at, "b"), Click::Cut);

    // A click on "b" long ago is not the first click of a double click
    // that was aimed at "c". The tile of "c" goes while its button is
    // down, so egui reports no click of that press, "b" comes under the
    // pointer, and egui counts the click a moment later as the second.
    let mut window = Window::shown(&["c", "b"]);
    assert!(window.click(middle(1), "b"));
    window.draw(40, &["c", "b"]);
    window.press(at);
    window.draw(41, &["b"]);
    window.buttons(at, &[false]);
    window.draw(41 + FRAMES + 1, &["b"]);
    assert!(window.missed(), "the click that no tile answered");
    assert_eq!(window.second(at, "b"), Click::Nothing);
    assert!(window.missed());
}

#[test]
fn a_click_follows_the_primary_buttons_own_click_before_it() {
    let at = middle(0);
    // A click on a menu that lies over "a" closes the menu, and the next
    // one finds the tile under it: egui counts the two as a double
    // click on the tile. It is the second half of a double click on the
    // menu: nothing, and nothing that anyone waits for.
    let mut window = Window::shown(&["a", "b"]);
    window.afloat(at);
    assert_eq!(window.second(at, "a"), Click::Nothing);
    assert!(!window.missed());
    assert!(!window.places.missed_lately());
    // Nor is a third one anything, and on its own the next click is
    // the tile's.
    assert_eq!(window.second(at, "a"), Click::Nothing);
    assert!(!window.missed());
    assert!(window.click(at, "a"));
    // After a click at the tile's place that egui gave to no tile,
    // whatever it was, the next one is nothing either, and that is
    // said: the first was aimed at the tile.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(at, &[true, false]);
    assert_eq!(window.second(at, "a"), Click::Nothing);
    assert!(window.missed());
    // Not after a click on something afloat where the tiles had just
    // moved: that one was aimed at no tile that stood there.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(22, &["b"]);
    window.afloat(at);
    assert_eq!(window.second(at, "b"), Click::Nothing);
    assert!(window.missed());

    // A press of the wheel and a click: egui counts the click as a
    // second one, and the primary button's own last release is twelve
    // frames old. It is a click on its own.
    let mut window = Window::shown(&["a", "b"]);
    assert!(window.click(at, "a"));
    window.draw(32, &["a", "b"]);
    assert_eq!(window.second(at, "a"), Click::Stage);
    // Eleven frames after it, it is the second of a double click.
    window.draw(43, &["a", "b"]);
    assert_eq!(window.second(at, "a"), Click::Cut);

    // A click, and a double click half a second after it: to egui the
    // last of the three is the third of a triple click. It is the
    // second click on this tile in its row, so it cuts,
    let mut window = Window::shown(&["a", "b"]);
    assert!(window.click(at, "a"));
    window.draw(36, &["a", "b"]);
    assert!(window.click(at, "a"));
    assert_eq!(window.second(at, "a"), Click::Cut);
    // and the clicks that follow it stage, as the third of a triple
    // click does.
    assert_eq!(window.second(at, "a"), Click::Stage);
    assert_eq!(window.second(at, "a"), Click::Stage);
    assert!(!window.missed());
}

#[test]
fn a_double_click_that_one_frame_brings_whole_is_a_double_click() {
    // A window that stood still for a fifth of a second: both clicks
    // come with one frame, and egui reports one click, a double one.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(middle(1), &[true, false, true, false]);
    assert_eq!(window.reported("b", true), Click::Cut);
    assert!(!window.missed());
    // Nothing of that frame was given away or dropped: a take that it
    // clicks besides, as the accessibility tree can, counts.
    assert!(window.take());
    // The same with the first press on an earlier frame.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(1));
    window.draw(21, &["a", "b"]);
    window.buttons(middle(1), &[false, true, false]);
    assert_eq!(window.reported("b", true), Click::Cut);
    // Not when the first of the two was aimed at another shot.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(0));
    window.draw(21, &["a", "b"]);
    window.buttons(middle(1), &[false, true, false]);
    assert_eq!(window.reported("b", true), Click::Nothing);
    assert!(window.missed());
    // Two clicks of one frame that egui does not count as one row (they
    // were too far apart) are the last one, on its own.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(middle(1), &[true, false, true, false]);
    assert_eq!(window.reported("b", false), Click::Stage);
    // A frame's first click is taken for a tile's only by the click
    // that the same frame brings after it: the next frame's click
    // follows one that was no tile's.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(middle(1), &[true, false, true, false]);
    window.draw(21, &["a", "b"]);
    assert_eq!(window.second(middle(1), "b"), Click::Nothing);
    assert!(window.missed());
}

#[test]
fn scrolling_is_not_a_move() {
    let mut window = Window::default();
    // Two rows, the second a row's height under the first.
    let below = |name: &str| Place {
        rect: Rect::from_min_size(pos2(0.0, HIGH + GAP), vec2(WIDE, HIGH)),
        shot: shot(name),
    };
    let layout = vec![row(&["a"]).remove(0), below("b")];
    for _frame in 0..=20 {
        window.layout(layout.clone());
    }
    // Scrolled a row down, "b" is under a pointer that was over "a",
    // and the layout is the same one.
    let row_down = vec2(0.0, HIGH + GAP);
    window.scrolled(row_down, Vec2::ZERO, layout.clone());
    assert_eq!(window.places.layouts.len(), 1);
    assert!(window.click(middle(0), "b"));
    assert!(!window.click(middle(0), "a"));
    // The frame that scrolls is the one that egui looked for the
    // press's tile on: a press that the same frame brings is held
    // against the tiles as they stood before it.
    let mut window = Window::default();
    for _frame in 0..=20 {
        window.layout(layout.clone());
    }
    window.press(middle(0));
    window.scrolled(row_down, Vec2::ZERO, layout);
    assert_eq!(window.release("a", false), Click::Stage);
}

#[test]
fn tiles_that_egui_pulls_back_into_view_have_moved() {
    // Three rows, scrolled so that the second is at the top of the
    // view, and the pointer on it.
    let down = |index: usize, name: &str| Place {
        rect: Rect::from_min_size(pos2(0.0, index as f32 * (HIGH + GAP)), vec2(WIDE, HIGH)),
        shot: shot(name),
    };
    let three = vec![down(0, "a"), down(1, "b"), down(2, "c")];
    let two = vec![down(0, "a"), down(1, "b")];
    let row_down = vec2(0.0, HIGH + GAP);
    let mut window = Window::default();
    for _frame in 0..=20 {
        window.scrolled(row_down, Vec2::ZERO, three.clone());
    }
    assert!(window.click(middle(0), "b"));
    // "c" leaves on frame 21. Its row is gone and the list is shorter
    // than it is scrolled: this frame still draws "b" at the top, and
    // egui takes the scroll back, so that frame 22 draws "a" there.
    window.scrolled(row_down, row_down, two.clone());
    assert!(window.click(middle(0), "b"), "frame 21 drew b there");
    window.scrolled(Vec2::ZERO, Vec2::ZERO, two.clone());
    assert!(!window.click(middle(0), "a"), "pulled under the pointer");
    assert!(window.missed());
    // The tile that stood under it, "a", is off the top by as much.
    let over = middle(0) - row_down;
    assert!(!window.click(over, "a"));
    // A moment after frame 22 was seen, "a" is the operator's choice.
    while window.next < 23 + FRAMES {
        window.scrolled(Vec2::ZERO, Vec2::ZERO, two.clone());
    }
    assert!(!window.click(middle(0), "a"));
    window.scrolled(Vec2::ZERO, Vec2::ZERO, two);
    assert!(window.click(middle(0), "a"));
}

#[test]
fn a_number_counts_for_the_shot_that_carried_it_through_the_moment() {
    let mut window = Window::shown(&["a", "b", "c"]);
    assert!(window.key(2, Some("c")));
    assert!(!window.missed());
    // "a" leaves, and the frame that will first draw that has a key.
    assert!(!window.key(1, Some("c")), "2 was b");
    assert!(window.missed());
    assert!(window.key(0, Some("a")), "nothing drawn says otherwise");
    assert!(!window.missed());
    window.draw(21 + FRAMES, &["b", "c"]);
    assert!(!window.key(0, Some("b")), "1 was a");
    assert!(!window.key(1, Some("c")));
    window.draw(30, &["b", "c"]);
    assert!(window.key(0, Some("b")));
    assert!(window.key(1, Some("c")));
    assert!(window.missed());
    // A number that no tile carried a moment ago means nothing yet,
    window.draw(39, &["b", "c"]);
    window.draw(40 + FRAMES, &["b", "c", "d"]);
    assert!(!window.key(2, Some("d")));
    assert!(window.missed());
    window.draw(41 + FRAMES, &["b", "c", "d"]);
    assert!(window.key(2, Some("d")));
    // and one whose tile has just gone means nothing any more: the
    // press was for that tile.
    window.draw(59, &["b", "c", "d"]);
    window.draw(60, &["b", "c"]);
    assert!(!window.key(2, None));
    assert!(window.missed());
    // A number that no layout kept has given a tile, and that carries
    // none now, is no press at all.
    assert!(!window.key(7, None));
    window.draw(61 + FRAMES, &["b", "c"]);
    assert!(!window.key(2, None));
    assert!(!window.missed());
    // With no tile at all, every number is such a one.
    let mut empty = Window::default();
    assert!(!empty.key(0, None));
    empty.draw(20, &[]);
    assert!(!empty.key(0, None));
    assert!(!empty.missed());
}

#[test]
fn a_take_within_a_moment_of_a_press_that_did_not_count_is_that_presss() {
    let mut window = Window::shown(&["a", "b"]);
    assert!(!window.places.missed_lately());
    // A press that counts is followed by its take at once.
    assert!(window.key(1, Some("b")));
    assert!(!window.places.missed_lately());
    // One that does not count takes the takes of its moment with it:
    // those of its own frame, and of every frame that brings what may
    // be less than a moment younger. Frame 22 brings the press.
    window.draw(21, &["b"]);
    assert!(!window.key(0, Some("b")));
    assert!(window.places.missed_lately(), "the same frame");
    window.draw(21 + FRAMES, &["b"]);
    assert!(window.places.missed_lately(), "as old as frame 29");
    window.draw(22 + FRAMES, &["b"]);
    assert!(!window.places.missed_lately(), "as old as frame 30");
    // A click that did not count does the same,
    let mut window = Window::shown(&["a", "b"]);
    assert!(!window.click(middle(0), "b"));
    assert!(window.places.missed_lately());
    // and asking whether something was missed does not end that.
    assert!(window.missed());
    assert!(window.places.missed_lately());
    // A press that counts does: its take is its own.
    assert!(window.key(1, Some("b")));
    assert!(!window.places.missed_lately());
    assert!(!window.click(middle(0), "b"));
    assert!(window.click(middle(1), "b"));
    assert!(!window.places.missed_lately());
    assert!(!window.click(middle(0), "b"));
    window.places.named();
    assert!(!window.places.missed_lately());
    // A number that is no press at all ends nothing.
    assert!(!window.click(middle(0), "b"));
    assert!(!window.key(7, None));
    assert!(window.places.missed_lately());
    // Before any frame was drawn a press that did not count is as new
    // as can be.
    let mut unseen = Window::default();
    assert!(!unseen.key(0, Some("a")));
    assert!(unseen.places.missed_lately());
}

#[test]
fn a_click_on_a_button_is_judged_when_its_button_goes_down() {
    let button = beside();
    let mut window = Window::shown(&["a", "b"]);
    // Frame 22 brings a number that does not count, and frame 24 the
    // press of a button, which rests until frame 33.
    window.draw(21, &["b"]);
    assert!(!window.key(0, Some("b")));
    window.draw(23, &["b"]);
    window.press(button);
    window.draw(22 + FRAMES + 2, &["b"]);
    assert!(!window.places.missed_lately(), "a take by key is its own");
    window.buttons(button, &[]);
    assert!(window.take(), "and so is another click");
    // Its click was on its way with the number.
    window.buttons(button, &[false]);
    assert!(!window.take());
    // That is said of the frame that lets the button go, and of no
    // later one: a click that no button makes has no press.
    window.layout(row(&["b"]));
    window.buttons(button, &[]);
    assert!(window.take());
    // A click whose button goes down a moment after the number is its
    // own, whatever came before it,
    window.buttons(button, &[true, false]);
    assert!(window.take());
    // and so is one whose press no frame told of.
    window.buttons(button, &[false]);
    assert!(window.take());
    assert!(window.missed(), "the number, and nothing since");
    assert!(!window.missed());

    // Within the moment of a press that did not count, a click is held
    // whenever its button went down: before that press, or never.
    let mut window = Window::shown(&["a", "b", "c"]);
    window.press(button);
    window.draw(21, &["a", "c"]);
    assert!(!window.key(1, Some("c")));
    window.buttons(button, &[false]);
    assert!(!window.take());
    window.layout(row(&["a", "c"]));
    window.buttons(button, &[]);
    assert!(!window.take());
    // A press that counts ends that for the clicks after it, and not
    // for one whose button was down by then.
    window.press(button);
    assert!(window.key(0, Some("a")));
    assert!(window.take());
    window.buttons(button, &[false]);
    assert!(!window.take());
    window.buttons(button, &[true, false]);
    assert!(window.take());

    // In the order in which one frame brings them: a press that follows
    // a number which did not count was on its way with it, and one
    // that the number follows was not.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(21, &["b"]);
    window.begin(button);
    assert!(!window.key(0, Some("b")));
    window.button(button, true);
    window.draw(22 + FRAMES + 2, &["b"]);
    window.buttons(button, &[false]);
    assert!(!window.take());
    let mut window = Window::shown(&["a", "b"]);
    window.draw(21, &["b"]);
    window.begin(button);
    window.button(button, true);
    assert!(!window.key(0, Some("b")));
    window.draw(22 + FRAMES + 2, &["b"]);
    window.buttons(button, &[false]);
    assert!(window.take());
}

#[test]
fn each_press_is_aimed_where_its_own_button_went_down() {
    // A window that stood still while "a" was double clicked and the
    // pointer went on to "b": egui looks for the widget of both presses
    // where the pointer is now, and reports a double click on "b".
    let mut window = Window::shown(&["a", "b"]);
    window.begin(middle(1));
    for pressed in [true, false, true, false] {
        window.button(middle(0), pressed);
    }
    assert_eq!(window.reported("b", true), Click::Nothing);
    assert!(window.missed());
    // On the tile that both were made on, it is the double click that
    // it was.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(middle(1));
    for pressed in [true, false, true, false] {
        window.button(middle(0), pressed);
    }
    assert_eq!(window.reported("a", true), Click::Cut);
    // A click on each of two tiles in one frame: the last one is the
    // click that egui reports, a click on its own,
    let mut window = Window::shown(&["a", "b"]);
    window.begin(middle(1));
    for at in [middle(0), middle(0), middle(1), middle(1)] {
        let pressed = window.places.held.is_none();
        window.button(at, pressed);
    }
    assert_eq!(window.reported("b", false), Click::Stage);
    assert!(!window.missed());
    // and were the two a row to egui, its first was on another tile.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(middle(1));
    for at in [middle(0), middle(0), middle(1), middle(1)] {
        let pressed = window.places.held.is_none();
        window.button(at, pressed);
    }
    assert_eq!(window.reported("b", true), Click::Nothing);
    assert!(window.missed());
    // A few points are enough: a press just off "a" with the pointer
    // just off "b" as the frame ends is a press on "a".
    let off_a = pos2(WIDE + 1.0, HIGH / 2.0);
    let off_b = pos2(WIDE + GAP - 1.0, HIGH / 2.0);
    let mut window = Window::shown(&["a", "b"]);
    window.begin(off_b);
    window.button(off_a, true);
    window.button(off_a, false);
    assert_eq!(window.reported("b", false), Click::Nothing);
    assert!(window.missed());
    let mut window = Window::shown(&["a", "b"]);
    window.begin(off_b);
    window.button(off_a, true);
    window.button(off_a, false);
    assert_eq!(window.reported("a", false), Click::Stage);
}

#[test]
fn a_click_that_no_tile_answers_did_not_count() {
    // "b" leaves while the button is down on it: egui forgets the press
    // and reports no click. The frame that lets the button go says so,
    // once it knows what it draws.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(1));
    window.draw(21, &["a", "b"]);
    window.draw(23, &["a"]);
    window.buttons(middle(1), &[false]);
    assert!(!window.missed());
    window.draw(24, &["a"]);
    assert!(window.missed());
    assert!(window.places.missed_lately());
    // It is said once: the next frame lets nothing go.
    window.buttons(middle(1), &[]);
    window.draw(25, &["a"]);
    assert!(!window.missed());
    // The same when "b" leaves on the very frame that brings the press,
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(1));
    window.draw(21, &["a"]);
    window.buttons(middle(1), &[false]);
    window.draw(22, &["a"]);
    assert!(window.missed());
    // or that brings the whole click.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(middle(1), &[true, false]);
    window.draw(21, &["a"]);
    assert!(window.missed());
    // Not while "b" is still there: egui gave that click to something
    // else, or the tile will speak for itself.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(middle(1), &[true, false]);
    window.draw(21, &["a", "b"]);
    assert!(!window.missed());
    // Not for a press that egui does not count as a click: it was held
    // for long, or dragged.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(1));
    window.draw(21, &["a"]);
    window.input(middle(1), false);
    window.button(middle(1), false);
    window.draw(22, &["a"]);
    assert!(!window.missed());
    // A second pass of the frame says nothing again.
    let mut window = Window::shown(&["a", "b"]);
    window.buttons(middle(1), &[true, false]);
    window.draw(21, &["a"]);
    assert!(window.missed());
    window.places.begin(Some(middle(1)), REACH, false);
    window
        .places
        .drawn(time(21), view(), Vec2::ZERO, Vec2::ZERO, row(&["a"]));
    assert!(!window.missed());

    // "b" left on frame 21, and a click where it stood comes with frame
    // 23: no tile is there to refuse it. It was meant for "b".
    let mut window = Window::shown(&["a", "b"]);
    window.draw(22, &["a"]);
    window.buttons(middle(1), &[true, false]);
    window.draw(23, &["a"]);
    assert!(window.missed());
    // Until that place has been seen empty for a moment: frame 22
    // showed it so, and frame 30 brings what is as old as frame 29.
    window.draw(29, &["a"]);
    window.buttons(middle(1), &[true, false]);
    window.draw(30, &["a"]);
    assert!(window.missed());
    window.buttons(middle(1), &[true, false]);
    window.draw(31, &["a"]);
    assert!(!window.missed());

    // A tile that came within the moment and went again: "c" stood on
    // frames 21 and 22 alone. A press where it stood was made among the
    // tiles all the same.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(22, &["a", "b", "c"]);
    window.draw(23, &["a", "b"]);
    window.buttons(middle(2), &[true, false]);
    window.draw(24, &["a", "b"]);
    assert!(window.missed());
}

#[test]
fn a_press_counts_only_on_the_tiles_themselves() {
    // On something that floats over "a": were egui to report its click
    // on the tile, it was not made on the tile.
    let mut window = Window::shown(&["a", "b"]);
    window.afloat(middle(0));
    assert_eq!(window.reported("a", false), Click::Nothing);
    assert!(window.missed());
    // And when "a" then leaves, that click was not one that "a" did not
    // answer.
    let mut window = Window::shown(&["a", "b"]);
    window.afloat(middle(0));
    window.draw(21, &["b"]);
    assert!(!window.missed());

    // The multiview a hundred points down the window, and scrolled a
    // row down: the row of "a" is out of sight above its room, where
    // the window shows a button.
    let down = |index: usize, name: &str| Place {
        rect: Rect::from_min_size(
            pos2(0.0, 100.0 + index as f32 * (HIGH + GAP)),
            vec2(WIDE, HIGH),
        ),
        shot: shot(name),
    };
    let room = Rect::from_min_size(pos2(0.0, 100.0), vec2(1000.0, 100.0));
    let row_down = vec2(0.0, HIGH + GAP);
    let mut places = Places::default();
    for frame in 0..=20 {
        let layout = vec![down(0, "a"), down(1, "b"), down(2, "c")];
        places.drawn(time(frame), room, row_down, Vec2::ZERO, layout);
    }
    // In the room "b" is at the top.
    let in_room = pos2(WIDE / 2.0, 100.0 + HIGH / 2.0);
    places.begin(Some(in_room), REACH, true);
    places.button(time(21), in_room, Over::Nothing, true);
    places.button(time(21), in_room, Over::Nothing, false);
    assert_eq!(places.click(time(21), &shot("b"), None), Click::Stage);
    // A row higher is where "a" would be, and the button is.
    let button = in_room - row_down;
    places.begin(Some(button), REACH, true);
    places.button(time(21), button, Over::Nothing, true);
    places.button(time(21), button, Over::Nothing, false);
    assert_eq!(places.click(time(21), &shot("a"), None), Click::Nothing);
    assert!(places.take_missed());
    // "a" leaves as the button is clicked: that click was the button's.
    places.begin(Some(button), REACH, true);
    places.button(time(21), button, Over::Nothing, true);
    places.button(time(21), button, Over::Nothing, false);
    let layout = vec![down(0, "b"), down(1, "c")];
    places.drawn(time(21), room, row_down, Vec2::ZERO, layout);
    assert!(!places.take_missed());
    // The edge of the room is in it.
    let mut window = Window::shown(&["a", "b"]);
    assert!(window.click(pos2(0.0, 0.0), "a"));
    assert!(!window.click(pos2(0.0, -0.5), "a"));
}

#[test]
fn a_room_that_has_just_changed_is_a_move() {
    // On frame 21 the window takes the lower half of the tiles for
    // something else (an alarm that comes up under the list). The tiles
    // stand where they stood, their lower halves out of the room.
    let low = pos2(WIDE / 2.0, HIGH - 10.0);
    let high = pos2(WIDE / 2.0, 10.0);
    let half = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, HIGH / 2.0));
    let mut window = Window::shown(&["a", "b"]);
    window.room = Some(half);
    window.draw(22, &["a", "b"]);
    // A press in the strip that went was aimed at "a", and no tile is
    // there to answer for it: egui gives it to what took the strip.
    window.buttons(low, &[true, false]);
    window.draw(23, &["a", "b"]);
    assert!(window.missed());
    // Where "a" still shows it counts at once, as its number does.
    assert!(window.click(high, "a"));
    assert!(window.key(0, Some("a")));
    // Frame 22 saw the smaller room, and frame 31 brings what is as old
    // as frame 30: a moment after it, a press in the strip is one
    // beside the tiles.
    window.draw(29, &["a", "b"]);
    assert!(!window.missed());
    window.buttons(low, &[true, false]);
    window.draw(30, &["a", "b"]);
    assert!(window.missed());
    window.buttons(low, &[true, false]);
    window.draw(31, &["a", "b"]);
    assert!(!window.missed());

    // The strip comes back on frame 32, with the lower half of "a" in
    // it. A press there was aimed at what the strip showed before, and
    // egui reports it on "a".
    window.room = None;
    window.draw(33, &["a", "b"]);
    assert!(!window.click(low, "a"));
    assert!(window.missed());
    // Frame 33 saw it so: a moment later the press is "a"'s.
    window.draw(40, &["a", "b"]);
    assert!(!window.click(low, "a"));
    window.draw(41, &["a", "b"]);
    assert!(window.click(low, "a"));
}

#[test]
fn a_click_that_egui_gives_to_another_button_takes_nothing() {
    let cut = beside();
    // A window that stood still while "a" was clicked and the pointer
    // went on to CUT: egui reports that click on CUT.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut);
    window.button(middle(0), true);
    window.button(middle(0), false);
    assert!(!window.missed());
    assert!(!window.take());
    assert!(window.missed(), "and the window says so");
    // The same when CUT itself is clicked after it in that frame,
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut);
    for at in [middle(0), middle(0), cut, cut] {
        let pressed = window.places.held.is_none();
        window.button(at, pressed);
    }
    assert!(!window.take());
    // or pressed in that frame and let go later: the click on "a" was
    // lost, and this one follows it.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut);
    for at in [middle(0), middle(0), cut] {
        let pressed = window.places.held.is_none();
        window.button(at, pressed);
    }
    assert!(!window.take());
    window.draw(21 + FRAMES + 2, &["a", "b"]);
    assert!(!window.places.missed_lately());
    window.buttons(cut, &[false]);
    assert!(!window.take());
    // So does one that is pressed after a click on something beside
    // the tiles which egui gives to CUT: no tile was to be staged, and
    // still the click before it did nothing.
    let mut window = Window::shown(&["a", "b"]);
    let far = cut + vec2(100.0, 0.0);
    window.begin(cut);
    for at in [far, far, cut] {
        let pressed = window.places.held.is_none();
        window.button(at, pressed);
    }
    assert!(!window.take());
    assert!(window.missed());
    window.draw(21 + FRAMES + 2, &["a", "b"]);
    assert!(!window.places.missed_lately());
    window.buttons(cut, &[false]);
    assert!(!window.take());
    assert!(!window.missed(), "which the window said when it happened");
    // A pointer that stays within reach of where the button went down
    // has not gone on,
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut + vec2(REACH, 0.0));
    window.button(cut, true);
    window.button(cut, false);
    assert!(window.take());
    assert!(!window.missed());
    // and a step further it has.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut + vec2(REACH + 0.5, 0.0));
    window.button(cut, true);
    window.button(cut, false);
    assert!(!window.take());
    // A press that an earlier frame brought was given its widget then,
    // wherever the pointer is when it is let go.
    let mut window = Window::shown(&["a", "b"]);
    window.press(cut);
    window.draw(21, &["a", "b"]);
    window.buttons(middle(0), &[false]);
    assert!(window.take());
    // What a frame's input said of a click beside the tiles does not
    // outlast the frame.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut);
    window.button(far, true);
    window.button(far, false);
    window.draw(21, &["a", "b"]);
    assert!(!window.missed());
    window.buttons(cut, &[]);
    assert!(window.take());
}

#[test]
fn a_click_on_a_tile_that_egui_gives_away_or_drops_did_not_count() {
    let cut = beside();
    // The button went down on "a" a frame ago. The window stood still
    // while it was let go and CUT was clicked: egui reports the last
    // click of a frame alone, on CUT, and drops the one on "a".
    let overtaken = || {
        let mut window = Window::shown(&["a", "b"]);
        window.press(middle(0));
        window.draw(21, &["a", "b"]);
        window.begin(cut);
        window.button(middle(0), false);
        window.button(cut, true);
        window.button(cut, false);
        window
    };
    let mut window = overtaken();
    assert!(!window.missed());
    assert!(!window.take(), "the take was meant for a");
    assert!(window.missed(), "and the window says so");
    // Whatever egui gave the last click to, the press on "a" did
    // nothing: it is said when the frame is drawn, and holds the next
    // take for its moment.
    let mut window = overtaken();
    window.draw(22, &["a", "b"]);
    assert!(window.missed());
    assert!(window.places.missed_lately());
    window.draw(22 + FRAMES, &["a", "b"]);
    assert!(!window.places.missed_lately());
    // What went missing with that frame does not go missing again with
    // the next click: one on CUT takes, and nothing is said.
    window.buttons(cut, &[true, false]);
    assert!(window.take());
    window.draw(23 + FRAMES, &["a", "b"]);
    assert!(!window.missed());
    // Where the last click found no widget, egui reports the one on
    // "a" after all: it is refused, and said once.
    let mut window = overtaken();
    assert_eq!(window.reported("a", false), Click::Nothing);
    window.draw(22, &["a", "b"]);
    assert!(window.missed());
    assert!(!window.missed());
    // A press that is made after it in that frame follows it.
    let mut window = overtaken();
    window.button(cut, true);
    window.draw(22 + FRAMES + 2, &["a", "b"]);
    window.missed();
    assert!(!window.places.missed_lately());
    window.buttons(cut, &[false]);
    assert!(!window.take());
    // A click where a tile had just moved away is one among the tiles.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(22, &["b"]);
    window.press(middle(1));
    window.draw(23, &["b"]);
    window.begin(cut);
    window.button(middle(1), false);
    window.button(cut, true);
    window.button(cut, false);
    assert!(!window.take());
    // Not a click beside the tiles: two clicks on CUT in one frame are
    // CUT's own,
    let mut window = Window::shown(&["a", "b"]);
    window.press(cut);
    window.draw(21, &["a", "b"]);
    window.buttons(cut, &[false, true, false]);
    assert!(window.take());
    window.draw(22, &["a", "b"]);
    assert!(!window.missed());
    // and two clicks on one tile are its double click.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(0));
    window.draw(21, &["a", "b"]);
    window.buttons(middle(0), &[false, true, false]);
    assert_eq!(window.reported("a", true), Click::Cut);
    window.draw(22, &["a", "b"]);
    assert!(!window.missed());
    // A click on a tile and then one on another: the last is the click
    // that egui reports, and its tile answers for it.
    let mut window = Window::shown(&["a", "b"]);
    window.press(middle(0));
    window.draw(21, &["a", "b"]);
    window.begin(middle(1));
    window.button(middle(0), false);
    window.button(middle(1), true);
    window.button(middle(1), false);
    assert_eq!(window.reported("b", false), Click::Stage);
    window.draw(22, &["a", "b"]);
    assert!(!window.missed());

    // A window that stood still while "a" was clicked and the pointer
    // went on to where nothing is, or to a button that is none of the
    // switcher's: no tile reports that click.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(cut);
    window.button(middle(0), true);
    window.button(middle(0), false);
    window.draw(21, &["a", "b"]);
    assert!(window.missed());
    // The pointer went on and is still on "a": the tile answers.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(middle(0) + vec2(20.0, 10.0));
    window.button(middle(0), true);
    window.button(middle(0), false);
    assert_eq!(window.reported("a", false), Click::Stage);
    window.draw(21, &["a", "b"]);
    assert!(!window.missed());
    // A press that wandered is no click to egui, and none is lost.
    let mut window = Window::shown(&["a", "b"]);
    window.input(cut, false);
    window.button(middle(0), true);
    window.button(middle(0), false);
    window.draw(21, &["a", "b"]);
    assert!(!window.missed());
}

#[test]
fn a_frame_says_whether_it_has_let_go_of_the_button() {
    let mut window = Window::shown(&["a", "b"]);
    window.begin(middle(0));
    assert!(!window.places.let_go());
    window.button(middle(0), true);
    assert!(!window.places.let_go());
    window.button(middle(0), false);
    assert!(window.places.let_go());
    window.button(middle(0), true);
    assert!(window.places.let_go());
    window.begin(middle(0));
    assert!(!window.places.let_go());
}

#[test]
fn the_primary_buttons_presses_and_releases_are_told_with_their_places() {
    let button = |x: f32, button: PointerButton, pressed: bool| Event::PointerButton {
        pos: pos2(x, 2.0),
        button,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let events = [
        Event::PointerMoved(pos2(1.0, 2.0)),
        button(1.0, PointerButton::Primary, true),
        button(2.0, PointerButton::Secondary, true),
        button(3.0, PointerButton::Primary, false),
        button(4.0, PointerButton::Secondary, false),
        button(5.0, PointerButton::Middle, true),
        button(6.0, PointerButton::Primary, true),
    ];
    let told: Vec<_> = events.iter().filter_map(primary).collect();
    let expected = [
        (pos2(1.0, 2.0), true),
        (pos2(3.0, 2.0), false),
        (pos2(6.0, 2.0), true),
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_press_that_counts_ends_the_wait_only_of_presses_made_before_it() {
    // "b" leaves, and frame 22 brings a press on "a", which kept its
    // place, and then the number that "b" carried: the number does not
    // count, and it is the later press of the two.
    let mut window = Window::shown(&["a", "b", "c"]);
    window.draw(21, &["a", "c"]);
    window.press(middle(0));
    assert!(!window.key(1, Some("c")));
    assert_eq!(window.release("a", false), Click::Stage);
    assert!(window.places.missed_lately(), "the number's wait stands");
    // A click whose button goes down after the number ends that wait.
    assert!(window.click(middle(0), "a"));
    assert!(!window.places.missed_lately());
    // So does a click whose button went down after a click that did
    // not count, in the frame that let go of that one: nobody knew of
    // it when the button went down.
    let mut window = Window::shown(&["a", "b", "c"]);
    window.draw(21, &["a", "c"]);
    window.press(middle(1));
    window.draw(22, &["a", "c"]);
    window.begin(middle(0));
    window.button(middle(1), false);
    window.button(middle(0), true);
    assert_eq!(window.reported("c", false), Click::Nothing);
    window.draw(23, &["a", "c"]);
    assert!(window.places.missed_lately());
    assert_eq!(window.release("a", false), Click::Stage);
    assert!(!window.places.missed_lately());
}

#[test]
fn what_a_frame_presses_after_a_click_that_did_not_count_follows_that_click() {
    let button = beside();
    // "a" leaves and "b" stands in its place. Frame 22 brings a press
    // there, and frame 23 its release and then the press of a button,
    // before anyone knows what the click was: the tile of "b" answers
    // for it as that frame is drawn, and it does not count.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(21, &["b"]);
    window.press(middle(0));
    window.draw(22, &["b"]);
    window.begin(button);
    window.button(middle(0), false);
    window.button(button, true);
    assert_eq!(window.reported("b", false), Click::Nothing);
    // The button is let go long after that click, and was pressed
    // right after it.
    window.draw(24 + FRAMES, &["b"]);
    assert!(!window.places.missed_lately());
    window.buttons(button, &[false]);
    assert!(!window.take());

    // The same for a click that no tile answers: "b" leaves and nothing
    // stands in its place.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(21, &["a"]);
    window.press(middle(1));
    window.draw(22, &["a"]);
    window.begin(button);
    window.button(middle(1), false);
    window.button(button, true);
    window.draw(24 + FRAMES, &["a"]);
    assert!(window.missed());
    assert!(!window.places.missed_lately());
    window.buttons(button, &[false]);
    assert!(!window.take());

    // A button that a later frame presses is its own by then.
    let mut window = Window::shown(&["a", "b"]);
    window.draw(21, &["a"]);
    window.press(middle(1));
    window.draw(22, &["a"]);
    window.buttons(middle(1), &[false]);
    window.draw(24 + FRAMES, &["a"]);
    assert!(window.missed());
    window.press(button);
    window.draw(25 + FRAMES, &["a"]);
    window.buttons(button, &[false]);
    assert!(window.take());
}

#[test]
fn a_press_under_a_hover_text_did_nothing_unless_a_tile_answers() {
    let at = middle(1);
    // The hover text of "a" lies over "b" where the button goes down:
    // egui gives that press to nothing, and the click with it.
    let mut window = Window::shown(&["a", "b"]);
    window.begin(at);
    window.over(at, Over::Hint, true);
    window.button(at, false);
    window.draw(21, &["a", "b"]);
    assert!(window.missed());
    assert!(window.places.missed_lately());
    // A tile that answers for such a click has its click.
    window.draw(22 + FRAMES, &["a", "b"]);
    window.begin(at);
    window.over(at, Over::Hint, true);
    window.button(at, false);
    assert_eq!(window.reported("b", false), Click::Stage);
    window.draw(23 + FRAMES, &["a", "b"]);
    assert!(!window.missed());
    // Under a hover text beside the tiles nothing was aimed at a tile,
    window.begin(beside());
    window.over(beside(), Over::Hint, true);
    window.button(beside(), false);
    window.draw(24 + FRAMES, &["a", "b"]);
    assert!(!window.missed());
    // and a press that is no click to egui is none here either.
    window.input(at, false);
    window.over(at, Over::Hint, true);
    window.button(at, false);
    window.draw(25 + FRAMES, &["a", "b"]);
    assert!(!window.missed());
    // The release of such a press on a later frame is judged the same.
    window.begin(at);
    window.over(at, Over::Hint, true);
    window.draw(26 + FRAMES, &["a", "b"]);
    window.buttons(at, &[false]);
    window.draw(27 + FRAMES, &["a", "b"]);
    assert!(window.missed());
}
