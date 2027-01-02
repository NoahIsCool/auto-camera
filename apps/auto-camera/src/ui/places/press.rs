//! What is kept of the presses of the primary button: what each was
//! aimed at, and what one frame's input says of them.
//!
//! A press is judged once, when it is made ([`Aim`]): by then the hand
//! has arrived, and nothing that the window draws later changes what
//! the operator meant. It is kept while the button is down ([`Press`])
//! and after it is let go ([`Release`]), for the click that egui reports
//! and for the one that follows it.
//!
//! egui reports one click a frame, on one widget, which it looks for
//! where the frame's last event left the pointer. [`Told`] sums up what
//! a frame's input says of the button as it is told, so that a click
//! which egui gives to something that was not pressed, or drops, is
//! known for what it is. The rules themselves are [`super::Places`]'s.
//!
//! # Invariants
//!
//! * An [`Aim`] is what its press was judged to be when it was made, and
//!   is never judged again.
//! * A [`Told`] is of one frame: every frame's input starts a new one.

use ac_core::ShotId;
use eframe::egui::{Event, PointerButton, Pos2};

/// Where the primary button went down (`true`) or was let go, if that
/// is what `event` says: what [`super::Places::button`] is told of.
pub fn primary(event: &Event) -> Option<(Pos2, bool)> {
    match event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            ..
        } => Some((*pos, *pressed)),
        _ => None,
    }
}

/// What lay over the place of a press on a layer of its own, as the
/// frame before drew it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// Nothing: the window's own panels.
    Nothing,
    /// A hover text. Nobody aims at one, and egui gives a press under
    /// one to nothing.
    Hint,
    /// Something that takes a press for itself: a menu, a question, a
    /// form.
    Afloat,
}

/// What a press of the primary button was aimed at.
#[derive(Debug, Default, PartialEq)]
pub(super) enum Aim {
    /// Nothing of the multiview's: it was made beside the tiles.
    #[default]
    Beside,
    /// Something that floated over the tiles: a menu, a question, a
    /// form.
    Afloat,
    /// A place among the tiles where no shot stood through the whole
    /// moment before: the tile that was meant has moved or gone.
    Moved,
    /// The tile of this shot, which stood there through that moment.
    Tile(ShotId),
}

impl Aim {
    /// Whether the press was made among the tiles: on one, or where one
    /// had just been.
    pub(super) fn tiles(&self) -> bool {
        matches!(self, Self::Tile(_) | Self::Moved)
    }
}

/// A press of the primary button, as it was judged when it was made.
#[derive(Debug, Default)]
pub(super) struct Press {
    /// What it was aimed at.
    pub(super) aim: Aim,
    /// It was made within a moment of a press that did not count.
    pub(super) after_miss: bool,
    /// Where it was made in the window, for as long as the frame that
    /// brought it is the newest.
    pub(super) fresh: Option<Pos2>,
    /// A hover text lay over its place ([`Over::Hint`]).
    pub(super) hint: bool,
    /// How many presses had not counted when it was made
    /// ([`super::Places::misses`]).
    pub(super) misses: u64,
}

/// A press of the primary button that has been let go.
#[derive(Debug)]
pub(super) struct Release {
    /// What its press was aimed at.
    pub(super) aim: Aim,
    /// When the frame began that brought the release, as egui times it.
    pub(super) at: f64,
    /// Its click was the tile's of `aim`, and counted as this many clicks
    /// on it one after the other; 0 for a click that was no tile's or
    /// did not count.
    pub(super) nth: u32,
    /// Its click did not count and nothing was said of it: it followed
    /// a click on something afloat ([`super::Places::click`]).
    pub(super) unsaid: bool,
    /// How many presses had not counted when its press was made.
    pub(super) misses: u64,
}

/// What the newest frame's input says of the primary button
/// ([`super::Places::begin`], [`super::Places::button`]).
#[derive(Debug, Default)]
pub(super) struct Told {
    /// Where egui looks for the widget of the presses that the frame
    /// brings: where its last event left the pointer.
    pub(super) looked: Option<Pos2>,
    /// How far the pointer may wander during a click, by egui's count,
    /// in points.
    pub(super) reach: f32,
    /// egui counts a release that the frame brings as a click.
    pub(super) clicked: bool,
    /// The frame has let go of the button.
    pub(super) let_go: bool,
    /// The press that it let go last was made within a moment of a press
    /// that did not count.
    pub(super) after_miss: bool,
    /// It let go of a press whose click egui does not give to what was
    /// pressed: one that it had brought itself, made further than
    /// `reach` from `looked`, which egui gives to the widget that the
    /// pointer came to; or one among the tiles that a later click of
    /// this frame on something else overtakes, which egui drops.
    pub(super) astray: bool,
    /// Such a press was made among the tiles ([`Aim::tiles`]), or it let
    /// go of one made there under a hover text: unless a tile answers
    /// for a click, a press on a tile did nothing.
    pub(super) lost: bool,
    /// A tile has answered for the click that egui reports with the
    /// frame ([`super::Places::click`]).
    pub(super) answered: bool,
}
