//! The places of the multiview's tiles over the last moment, so that a
//! press counts only for the shot the operator can have aimed at.
//!
//! The multiview draws the shots that exist, in the engine's order, as
//! large as they all fit ([`super::layout`]). So its tiles move without
//! the operator's doing: a subject that leaves takes its tiles out of the
//! order and every later tile stands a place earlier, a subject found on
//! an earlier camera moves every later tile on, and a count or a room
//! that changes fits them all anew. From one frame to the next the shot
//! under the pointer, and the shot that a number key means, is then
//! another one.
//!
//! A hand on its way cannot be called back in less than about a quarter
//! of a second, so a press that is made within [`MOMENT`] of such a move
//! was aimed at what stood there before it. Left alone it stages a shot
//! that the operator never chose, and with a double click, or with Space
//! right after it, puts that shot on air.
//!
//! So [`Places`] keeps the layouts of the last moment, and a press counts
//! only for a shot that stood at its place, or carried its number,
//! through the whole moment before it: the shot the operator saw there
//! and the shot the press acts on are then one. A click or a number that
//! does not count does nothing at all, and the window says so
//! ([`MOVED`]): a press that does nothing unexplained looks like a fault.
//!
//! # When a press is made, and when a layout was seen
//!
//! A click is judged by its press ([`Places::button`]): the hand has
//! arrived when the button goes down, where it goes down. egui says of a
//! click when the button is let go, of the tile that it gave the press
//! to, wherever that tile stands by then ([`Places::click`]). What egui
//! takes for a click is its own to say: a press that rests for most of a
//! second, or wanders, is none, here as on any button.
//!
//! egui looks for the widget of every press that a frame brings where
//! the frame's last event left the pointer. A window that stood still
//! while the operator clicked and moved on gives that click to whatever
//! the pointer came to rest on. So each press is aimed at the place
//! where its own button went down ([`Aim`]), and a click that egui
//! reports on a tile which the press was not aimed at does not count.
//!
//! Neither instant is known exactly, so each is taken on its safe side.
//! A frame brings the presses made since the frame before it began, so
//! a press is taken to be as old as that. A frame is on screen some time
//! after it began and before the next one begins, so a layout is taken
//! to be seen from the first frame after the one that drew it. A window
//! that stands still for a while (a busy machine, a studio that
//! restarts) then only lengthens the moment: what was pressed while it
//! showed nothing new counts for nothing new, and no press counts before
//! the window has shown its tiles for a moment.
//!
//! # Clicks that no tile answers
//!
//! A tile that is gone reports no click. The press was made all the
//! same: at a place where a tile stood within the moment before and none
//! stands now, or on a tile whose shot left while the button was down.
//! Such a click did not count either, and it is said and followed as one
//! that a tile refused ([`Places::drawn`]).
//!
//! Nor does a tile report a click that egui gave away. egui reports one
//! click a frame. Of a window that stood still while the operator
//! clicked a tile and then something else, the tile's click is dropped;
//! and a click that such a frame brings whole goes to whatever the
//! pointer came to rest on. A press on a tile whose click went either
//! way did nothing, and is said and followed as the others are. So is
//! one made under the hover text of another tile ([`Over::Hint`]):
//! egui gives it to the hover text, which is to nothing.
//!
//! # Presses that follow one another
//!
//! The second click of a double click follows the first without another
//! look. So it counts, as the cut that a double click is, only if the
//! click before it was this tile's and counted, and a click that follows
//! one which did not count does not count either. Each of a row of them
//! is said and followed like the first: whoever presses again at once,
//! as the window asks, is told again.
//!
//! Which click follows which is asked of the primary button's own
//! releases ([`Places::click`]), for egui counts the clicks that every
//! button makes at one place as one row, whatever took them. By its
//! count a click on a tile's menu and the next one, which finds the tile
//! under the menu that has closed, are a double click on that tile. That
//! click is the second half of a double click on the menu: it does
//! nothing, and nothing is said of it or of what follows it in its
//! row, for nobody waits for them. A press
//! of the wheel and a click are a double click to egui too, where the
//! click is one on its own. And a double click half a second after a
//! click is the third of a triple click to egui, which only stages,
//! where it is the second click of its own row and cuts.
//!
//! A take right after a press that did not count was meant for the shot
//! that the press did not stage. Within a moment of it Space and Enter
//! take nothing either ([`Places::missed_lately`]), or "3, Space" would
//! put on air whatever preview held before. Nor does a click on CUT or
//! AUTO, which is judged by its press as a click on a tile is, and does
//! not count either in a frame whose input holds a click that egui gave
//! away or dropped ([`Places::take_clicked`]): it may be that click,
//! made elsewhere, or the take of a tile that was never staged. A press
//! that counts ends that if it was made after the one that did not: a
//! click whose button was down before a key did not count leaves that
//! key's wait standing, and so does one that a frame lets go of before
//! it presses CUT, though nobody knew of it then.
//!
//! A take that comes while the button is still down on a tile comes
//! before that tile's click, whatever the click will be: it takes what
//! preview holds, as it does when nothing has moved.
//!
//! # What a move is
//!
//! A place is compared where its tile would stand with the multiview
//! scrolled to its top: scrolling is the operator's own, and the eye
//! follows it. Everything else is a move: a tile that moved within the
//! multiview, a multiview that the window moved, and tiles that egui
//! itself pulled back into view because their list had become shorter
//! than it was scrolled ([`Places::drawn`]).
//!
//! So is a change of the room in which the tiles are shown. Where the
//! window takes a strip of it for something else, or gives one back (an
//! alarm that comes up under the list, or goes), a press in that strip
//! was aimed at what the strip showed a moment before: each layout is
//! kept with its room, and a press outside a layout's room was on no
//! tile of it.
//!
//! A click made through the accessibility tree, or with Space or Enter
//! on a tile that has the keyboard's focus, has no place. It names its
//! tile, and a tile is named after its shot, so it always counts
//! ([`Places::named`]).
//!
//! # Invariants
//!
//! * Time is egui's clock in seconds, handed in; nothing here reads a
//!   clock.
//! * The layouts kept are the newest that had been seen for a moment as
//!   the newest frame began and every later one, oldest first: only the
//!   oldest of them can have been seen for that long. No two neighbours
//!   are equal, and only layouts that the newest frame drew for the
//!   first time are not yet seen.
//! * A frame says that it begins ([`Places::begin`]), then tells of its
//!   keys ([`Places::key`]) and buttons ([`Places::button`]) in the
//!   order in which they came, and only then hands in its own layout
//!   ([`Places::drawn`]): a press is held against what the frames
//!   before it drew.
//! * A frame that egui draws in two passes is one frame: its second pass
//!   brings no press and makes no layout seen.

use std::collections::VecDeque;

use ac_core::ShotId;
use eframe::egui::{Pos2, Rect, Vec2};

use super::layout::GAP;

mod press;

use press::{Aim, Press, Release, Told};
pub use press::{Over, primary};

/// How long a press is taken to be aimed at what stood there before a
/// move, in seconds: about the time in which a hand on its way cannot be
/// called back.
pub const MOMENT: f64 = 0.25;

/// What the status bar says of a press that did not count.
pub const MOVED: &str = "the shots had just moved, so that press did nothing: press again";

/// One tile of a layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Where the tile stands with the multiview scrolled to its top.
    pub rect: Rect,
    /// The shot it shows.
    pub shot: ShotId,
}

/// What a click on a tile is to the switcher ([`Places::click`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// Nothing: it does not count.
    Nothing,
    /// The tile's shot goes to preview.
    Stage,
    /// The tile's shot goes to program at once: the second click of a
    /// double click.
    Cut,
}

/// What a frame showed of the multiview.
#[derive(Debug, PartialEq)]
struct Shown {
    /// The part of the window in which its tiles could be pressed.
    room: Rect,
    /// The tiles, in their order.
    tiles: Vec<Place>,
}

impl Shown {
    /// The shot whose tile a press at `at` in the window was on, or
    /// beside ([`Places::nearest`]), while this was shown, with the
    /// multiview `scrolled` that far: none outside its room.
    fn pressed(&self, at: Pos2, scrolled: Vec2) -> Option<&ShotId> {
        let place = self.room.contains(at).then_some(at + scrolled)?;
        Places::nearest(&self.tiles, place)
    }
}

/// The layouts of the multiview over the last moment, and what the
/// presses of the primary button were aimed at; see the module docs.
#[derive(Debug, Default)]
pub struct Places {
    /// The layouts, oldest first, each with the time from which it is
    /// taken to be seen: that of the first frame after the one that drew
    /// it, `None` until that frame comes. See the invariants.
    layouts: VecDeque<(Option<f64>, Shown)>,
    /// When the newest frame that handed in its layout began: the
    /// earliest that a press which the next frame brings can have been
    /// made.
    frame: Option<f64>,
    /// What is added to a point of the window to compare it with a
    /// place: how far the multiview is scrolled where the newest frame
    /// left it.
    scrolled: Vec2,
    /// The press of the primary button that is held; `None` while no
    /// press is held that a frame told of.
    held: Option<Press>,
    /// The press that was let go last: the newest click's.
    last: Option<Release>,
    /// The press that was let go before that one.
    before: Option<Release>,
    /// What the newest frame's input says of the button.
    told: Told,
    /// A press did not count since [`Self::take_missed`] last asked.
    missed: bool,
    /// When the newest press came that did not count, unless a press
    /// has counted that was made after it.
    missed_at: Option<f64>,
    /// How many presses have not counted so far: a press that counts
    /// was made after all of them if it saw as many when it was made.
    misses: u64,
}

impl Places {
    /// The layouts that a press which the next frame brings is held
    /// against: all that are kept, once the oldest of them had been
    /// seen for a moment as the newest frame began (no later one had,
    /// see the invariants). None before that.
    fn since(&self) -> impl Iterator<Item = &Shown> {
        let settled = self.layouts.front().is_some_and(|(seen, _)| {
            seen.zip(self.frame)
                .is_some_and(|(seen, frame)| seen <= frame - MOMENT)
        });
        let kept = if settled { self.layouts.len() } else { 0 };
        self.layouts.iter().take(kept).map(|(_, shown)| shown)
    }

    /// The shot whose tile was the nearest to `at` in `layout`, for a
    /// point on a tile or in the gap beside one, and of two tiles that
    /// are as near the later one's, as egui has it. egui reaches less
    /// far from a tile than a gap is wide, so this can refuse a click
    /// that egui reports or speak of one that it gives to no tile, and
    /// never grant one.
    fn nearest(layout: &[Place], at: Pos2) -> Option<&ShotId> {
        layout
            .iter()
            .rev()
            .map(|place| (place.rect.distance_to_pos(at), &place.shot))
            .filter(|(away, _)| *away <= GAP)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, shot)| shot)
    }

    /// What a press at `at` in the window is aimed at when the next
    /// frame brings it, with something `afloat` over that point or not.
    fn aim(&self, at: Pos2, afloat: bool) -> Aim {
        if afloat {
            return Aim::Afloat;
        }
        let mut stood = self.since().map(|shown| shown.pressed(at, self.scrolled));
        if let Some(Some(first)) = stood.next()
            && stood.all(|later| later == Some(first))
        {
            return Aim::Tile(first.clone());
        }
        let tiled = |(_, shown): &(_, Shown)| shown.pressed(at, self.scrolled).is_some();
        if self.layouts.iter().any(tiled) {
            Aim::Moved
        } else {
            Aim::Beside
        }
    }

    /// Says that the input of a new frame follows. `looked` is where
    /// egui looks for the widget that a press of this frame is given to,
    /// `reach` how far egui lets the pointer wander during a click, and
    /// `clicked` whether egui counts a release of the primary button
    /// that this frame brings as a click.
    pub fn begin(&mut self, looked: Option<Pos2>, reach: f32, clicked: bool) {
        self.told = Told {
            looked,
            reach,
            clicked,
            ..Told::default()
        };
        if let Some(press) = &mut self.held {
            press.fresh = None;
        }
    }

    /// Tells of a press (`pressed`) or a release of the primary button
    /// that the frame at `now` brings, with the pointer at `at` in the
    /// window and `over` that point what the frame before drew there on
    /// a layer of its own: every one, in the order in which they and
    /// the keys came.
    pub fn button(&mut self, now: f64, at: Pos2, over: Over, pressed: bool) {
        if pressed {
            let aim = self.aim(at, over == Over::Afloat);
            // A click of this frame that egui gives away is lost: what
            // is pressed after it follows a press that did nothing.
            let after_miss = self.missed_lately() || self.told.astray;
            self.held = Some(Press {
                aim,
                after_miss,
                fresh: Some(at),
                hint: over == Over::Hint,
                misses: self.misses,
            });
            return;
        }
        // A release of a press that no frame told of was aimed at
        // nothing that is known.
        let press = self.held.take().unwrap_or_default();
        let strays = |(made, looked): (Pos2, Pos2)| made.distance(looked) > self.told.reach;
        // egui gives this click to whatever the pointer came to.
        let away = press.fresh.zip(self.told.looked).is_some_and(strays);
        self.before = self.last.take();
        let mut dropped = false;
        if self.told.let_go
            && let Some(first) = &mut self.before
        {
            // egui reports the last click of a frame alone. The one
            // before it is taken for a first click on its own tile: it
            // counts for the reported one only where the two were aimed
            // at one tile ([`Self::click`]), and is dropped where this
            // one is no tile's.
            first.nth = 1;
            dropped = first.aim.tiles() && !matches!(press.aim, Aim::Tile(_));
        }
        // And a press under a hover text to nothing.
        let swallowed = press.hint && press.aim.tiles();
        self.told.astray |= away || dropped;
        self.told.lost |= dropped || swallowed || (away && press.aim.tiles());
        self.last = Some(Release {
            aim: press.aim,
            at: now,
            nth: 0,
            unsaid: false,
            misses: press.misses,
        });
        self.told.let_go = true;
        self.told.after_miss = press.after_miss;
    }

    /// Whether the newest frame has let go of the primary button so
    /// far: what it brings after that follows the click.
    pub fn let_go(&self) -> bool {
        self.told.let_go
    }

    /// What the click is that egui reports at `now` on the tile of
    /// `shot`, whose release this frame has told of
    /// ([`Self::button`]). `follows` is egui's longest time between
    /// the two clicks of a double click when egui counts this click as
    /// following another, as a second or a third one, and `None` when
    /// it does not.
    ///
    /// The click counts when its press was aimed at that tile; and,
    /// when it follows another click of the primary button (that one's
    /// release came within `follows` of this one's, see the module
    /// docs), only when that click was this tile's too and counted. The
    /// second of such a row is the cut, every other one stages.
    ///
    /// A click that does not count is remembered as missed
    /// ([`Self::take_missed`]), but for the row that follows a click on
    /// something afloat over this tile: that is the rest of a double
    /// click on something else, and nobody waits for it.
    pub fn click(&mut self, now: f64, shot: &ShotId, follows: Option<f64>) -> Click {
        let aimed = |release: &&Release| matches!(&release.aim, Aim::Tile(aim) if aim == shot);
        self.told.answered = true;
        // The place of this click in its row, or else whether the
        // window is to speak of a press that did nothing.
        let judged = match self.last.as_ref().filter(aimed) {
            None => Err(true),
            Some(last) => {
                let near =
                    |first: &&Release| follows.is_some_and(|within| last.at - first.at < within);
                match self.before.as_ref().filter(near) {
                    None => Ok(1),
                    Some(first) if first.aim == Aim::Afloat || first.unsaid => Err(false),
                    Some(first) if !aimed(&first) || first.nth == 0 => Err(true),
                    Some(first) => Ok(first.nth + 1),
                }
            }
        };
        let newest = self.misses;
        match (judged, &mut self.last) {
            (Ok(nth), Some(last)) => {
                last.nth = nth;
                // A press that counts ends the wait, unless one that
                // was made after it did not count.
                if last.misses == newest {
                    self.missed_at = None;
                }
                if nth == 2 { Click::Cut } else { Click::Stage }
            }
            (Err(false), Some(last)) => {
                last.unsaid = true;
                Click::Nothing
            }
            _ => {
                self.refuse(now);
                Click::Nothing
            }
        }
    }

    /// Notes a click that named its tile and had no place (see the
    /// module docs): it counts, as every press that counts ends the
    /// wait that one which did not has set ([`Self::missed_lately`]).
    pub fn named(&mut self) {
        self.missed_at = None;
    }

    /// Whether the number key of the tile at `index` (from 0), which
    /// the frame at `now` brings, counts for `shot`, the shot that
    /// carries that number now (`None` when no tile does): only when
    /// the same shot carried it through the whole moment before. A key
    /// whose number meant another shot in that time, or none, or means
    /// none any more, is remembered as missed ([`Self::take_missed`]);
    /// one that no layout kept has given a shot is nothing.
    pub fn key(&mut self, now: f64, index: usize, shot: Option<&ShotId>) -> bool {
        let counts = shot.is_some() && {
            let mut carried = self
                .since()
                .map(|shown| shown.tiles.get(index).map(|place| &place.shot));
            carried.next().is_some_and(|first| first == shot) && carried.all(|later| later == shot)
        };
        let meant = shot.is_some() || self.layouts.iter().any(|(_, was)| was.tiles.len() > index);
        if counts {
            self.missed_at = None;
        } else if meant {
            self.miss(now);
        }
        counts
    }

    /// Remembers that a press at `now` did not count.
    fn miss(&mut self, now: f64) {
        self.missed = true;
        self.missed_at = Some(now);
        self.misses += 1;
    }

    /// Remembers that the click which the frame at `now` let go of did
    /// not count, as the frame is drawn. A press that is held by then
    /// was made after that release, by the same frame: it follows a
    /// press that did nothing, though nobody knew so when it was made.
    fn refuse(&mut self, now: f64) {
        self.miss(now);
        if let Some(press) = &mut self.held {
            press.after_miss = true;
            press.misses = self.misses;
        }
    }

    /// Whether a press did not count within the moment before the
    /// earliest that a take which this frame brings can have been made,
    /// and none that was made after it has counted: the take was meant
    /// for the shot that the press did not stage (see the module docs).
    pub fn missed_lately(&self) -> bool {
        self.missed_at
            .is_some_and(|missed| self.frame.is_none_or(|frame| frame - missed < MOMENT))
    }

    /// Whether a take by a click that the frame at `now` reports, on
    /// CUT, AUTO or Accept, counts. It does not when the click's button
    /// went down within a moment of a press that did not count, or the
    /// click comes within one ([`Self::missed_lately`]), as one does
    /// that no button made: it was meant for the shot that the press did
    /// not stage. Nor when this frame's input holds a click that egui gave
    /// away or dropped (see the module docs): this one may be that
    /// click, made elsewhere, or follow a click that was to stage a
    /// tile and did not, and nothing has said so yet
    /// ([`Self::take_missed`]).
    pub fn take_clicked(&mut self, now: f64) -> bool {
        if self.told.astray {
            self.miss(now);
            return false;
        }
        !(self.told.after_miss || self.missed_lately())
    }

    /// Notes the `layout` that the frame at `now` drew, in the order of
    /// its tiles, in the `room` of the window where a tile can be
    /// pressed, with the multiview `scrolled` that far, of which egui
    /// will have taken `pulled` back by the next frame because the list
    /// is shorter than that: the tiles will stand that much lower
    /// without the operator's doing. The frame has told of its presses
    /// by then (see the invariants).
    ///
    /// A click that this frame's input brought and that no tile of
    /// `layout` can answer did not count (see the module docs): one
    /// made where a tile had just moved away or gone, or on a tile
    /// whose shot has left since. Nor did a press among the tiles whose
    /// click egui gave away or dropped, unless a tile answered.
    pub fn drawn(
        &mut self,
        now: f64,
        room: Rect,
        scrolled: Vec2,
        pulled: Vec2,
        layout: Vec<Place>,
    ) {
        if self.told.let_go && self.told.clicked && !self.told.answered {
            let unanswered = match self.last.as_ref().map(|last| &last.aim) {
                Some(Aim::Moved) => true,
                Some(Aim::Tile(shot)) => !layout.iter().any(|place| place.shot == *shot),
                Some(Aim::Beside | Aim::Afloat) | None => false,
            };
            if unanswered || self.told.lost {
                self.refuse(now);
            }
        }
        // What an earlier frame drew has been on screen by now. A second
        // pass of one frame is not a later frame.
        if self.frame.is_some_and(|frame| frame < now) {
            for (seen, _) in &mut self.layouts {
                seen.get_or_insert(now);
            }
        }
        let shown = Shown {
            room,
            tiles: layout,
        };
        if self
            .layouts
            .back()
            .is_none_or(|(_, newest)| *newest != shown)
        {
            self.layouts.push_back((None, shown));
        }
        // Of the layouts that had been seen for a moment as this frame
        // began, only the newest is held against a later press.
        while self
            .layouts
            .get(1)
            .is_some_and(|(seen, _)| seen.is_some_and(|seen| seen <= now - MOMENT))
        {
            self.layouts.pop_front();
        }
        if pulled != Vec2::ZERO {
            // Every layout kept stays where the screen showed it, so
            // that the next frame's differs from them: a move.
            for (_, shown) in &mut self.layouts {
                for place in &mut shown.tiles {
                    place.rect = place.rect.translate(-pulled);
                }
            }
        }
        self.scrolled = scrolled - pulled;
        self.frame = Some(now);
    }

    /// Whether a press did not count since the last call.
    pub fn take_missed(&mut self) -> bool {
        std::mem::take(&mut self.missed)
    }
}

#[cfg(test)]
mod tests;
