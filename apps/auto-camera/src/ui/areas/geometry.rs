//! The arithmetic of the form that marks areas to ignore: between places
//! on the drawn picture, in points, and rectangles of the picture, in
//! fractions of its width and height.
//!
//! # Theory
//!
//! The engine's coordinates are fractions of a source's picture, and the
//! form gives that picture a rectangle of the window of its own shape.
//! So a place in the window is a place on the picture by one division
//! ([`at`]), whatever shape the camera's picture has, and a rectangle of
//! the picture is drawn by one multiplication ([`placed`]): an area, a
//! subject's box, and the part of the picture that the wide shot's
//! thumbnail shows, which is not all of it for a camera of another shape
//! than the program's ([`whole`]).
//!
//! What the operator drags is rounded to a thousandth of the picture
//! ([`dragged`]): a pixel or two of a 1080p picture, far finer than a
//! hand on a picture 640 points wide, and it keeps the numbers the
//! studio file is written with short. An area drawn around a subject
//! ([`around`]) is rounded outward, so that rounding never uncovers a
//! part of the box it was drawn for.
//!
//! The form has to fit the window, and a window's height is what runs
//! out. Of that height the form's frame takes [`FRAME`], its words and
//! buttons take what they take (`around`, which the form measures as it
//! draws), and the rest is shared by the picture and the list of areas:
//! the list keeps room for two rows ([`LIST_LEAST`]) and scrolls beyond
//! what it gets, and the picture takes the rest up to [`TALLEST`]
//! ([`tallest`], [`list_room`]). A picture under [`SHORTEST`] could not
//! be aimed at, so it stops there, and the app's smallest window has
//! room for that (the shell's tests).
//!
//! # Invariants
//!
//! * [`at`] gives fractions from zero to one: a place outside the
//!   picture counts as the nearest place on its edge.
//! * [`dragged`] gives a rectangle wholly inside the picture, at least
//!   [`SMALLEST`] a side, or none; the order of its two places does not
//!   matter.
//! * [`around`] gives a rectangle inside the picture that covers the
//!   part of the box that is inside it, or none; never a rectangle
//!   without a width or a height.
//! * [`tallest`] is from [`SHORTEST`] to [`TALLEST`], and [`list_room`]
//!   at least [`LIST_LEAST`]; where the window has the room, a picture as
//!   tall as [`tallest`] allows, a list as tall as [`list_room`] allows,
//!   `around` and [`FRAME`] together are no taller than the window.
//! * Nothing here reads a clock, a file or the engine.

use ac_core::Rect;
use eframe::egui::{self, Pos2, Vec2, pos2, vec2};

use super::WIDTH;

/// The tallest the picture is drawn, in points, where the window has
/// room for it.
pub const TALLEST: f32 = 400.0;
/// The tallest the picture is drawn in a window too low for more, in
/// points: lower than this a drag is hard to aim.
pub const SHORTEST: f32 = 150.0;
/// The least height the list of areas has to itself, in points: two of
/// its rows.
pub const LIST_LEAST: f32 = 56.0;
/// The height a window loses to the form's frame and to a little air
/// above and below it, in points.
pub const FRAME: f32 = 28.0;
/// What the form needs beside its picture and its list before a frame has
/// measured it, in points: more than its most (a choice of camera and
/// every note). A form's first frame is laid out with it, so that frame
/// fits its window too.
pub const AROUND_AT_MOST: f32 = 330.0;
/// The shortest side of a dragged area, as a fraction of the picture: a
/// shorter drag was a click or a slip, and a detector's boxes are larger.
pub const SMALLEST: f64 = 0.02;
/// How far an area drawn around a subject reaches past its box on each
/// side, as a fraction of the box's size there: room for a tracker's box
/// that moves to stay inside by the four fifths the engine asks for.
pub const MARGIN: f64 = 0.1;

/// How far past a thousandth of the picture, in thousandths, a number
/// may lie and still count as that thousandth when an edge is rounded
/// outward: the arithmetic's last bits, a millionth of a thousandth at
/// most here.
const ROUNDING: f64 = 1e-6;

/// The tallest the picture may be drawn in a window `window` points high
/// whose form needs `around` points beside its picture and its list (see
/// the module docs).
pub fn tallest(window: f32, around: f32) -> f32 {
    (window - FRAME - around - LIST_LEAST).clamp(SHORTEST, TALLEST)
}

/// The most height the list of areas may take under a picture `picture`
/// points high, in that window.
pub fn list_room(window: f32, around: f32, picture: f32) -> f32 {
    (window - FRAME - around - picture).max(LIST_LEAST)
}

/// The size the picture of a source `width` by `height` pixels is drawn
/// at where it may be `tallest` points high: as wide as the form, or as
/// tall as `tallest` for a picture taller than that allows; 16 by 9 for
/// a source that has said no size yet.
pub fn picture_size((width, height): (u32, u32), tallest: f32) -> Vec2 {
    let aspect = if width == 0 || height == 0 {
        16.0 / 9.0
    } else {
        width as f32 / height as f32
    };
    if WIDTH / aspect <= tallest {
        vec2(WIDTH, WIDTH / aspect)
    } else {
        vec2(tallest * aspect, tallest)
    }
}

/// Whether a wide shot whose crop is `crop` shows the whole of its
/// source's picture, to a thousandth of it.
pub fn whole(crop: &Rect) -> bool {
    crop.w > 0.999 && crop.h > 0.999
}

/// Where `pos` is on `picture`, as fractions of its width and height, and
/// on its edge for a place outside it.
pub fn at(pos: Pos2, picture: egui::Rect) -> (f64, f64) {
    let along = |v: f32, low: f32, size: f32| {
        if size > 0.0 {
            f64::from(((v - low) / size).clamp(0.0, 1.0))
        } else {
            0.0
        }
    };
    (
        along(pos.x, picture.left(), picture.width()),
        along(pos.y, picture.top(), picture.height()),
    )
}

/// The place on `picture` of the point `(x, y)` given as fractions of it.
pub fn on((x, y): (f64, f64), picture: egui::Rect) -> Pos2 {
    pos2(
        picture.left() + picture.width() * x as f32,
        picture.top() + picture.height() * y as f32,
    )
}

/// `value` rounded to a thousandth.
fn thousandth(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

/// The area a drag between `a` and `b` marks (each a place on the picture
/// as fractions of it, in any order): the rectangle between them with
/// its numbers rounded to a thousandth, or none when it is shorter than
/// [`SMALLEST`] on a side.
pub fn dragged(a: (f64, f64), b: (f64, f64)) -> Option<Rect> {
    let edge = |p: f64, q: f64| {
        let low = thousandth(p.min(q).clamp(0.0, 1.0));
        let high = thousandth(p.max(q).clamp(0.0, 1.0));
        (low, thousandth(high - low))
    };
    let ((x, w), (y, h)) = (edge(a.0, b.0), edge(a.1, b.1));
    (w >= SMALLEST && h >= SMALLEST).then(|| Rect::new(x, y, w, h))
}

/// The area that takes out a subject whose box is `bbox`: the box and
/// [`MARGIN`] of its size more on every side, cut to the picture, its
/// edges rounded outward to a thousandth. None for a box that is no box
/// or lies outside the picture.
pub fn around(bbox: &Rect) -> Option<Rect> {
    if ![bbox.x, bbox.y, bbox.w, bbox.h]
        .iter()
        .all(|v| v.is_finite())
        || bbox.w <= 0.0
        || bbox.h <= 0.0
    {
        return None;
    }
    let grown = Rect::new(
        bbox.x - MARGIN * bbox.w,
        bbox.y - MARGIN * bbox.h,
        bbox.w * (1.0 + 2.0 * MARGIN),
        bbox.h * (1.0 + 2.0 * MARGIN),
    );
    let cut = grown.intersection(&Rect::FULL)?;
    // Outward, but not for the last bits of a sum: 0.3 less 0.02 is a
    // hair under 0.28, and 0.28 is what is meant.
    let low = |v: f64| ((v * 1000.0 + ROUNDING).floor() / 1000.0).clamp(0.0, 1.0);
    let high = |v: f64| ((v * 1000.0 - ROUNDING).ceil() / 1000.0).clamp(0.0, 1.0);
    let (x, y) = (low(cut.x), low(cut.y));
    let (w, h) = (
        thousandth(high(cut.right()) - x),
        thousandth(high(cut.bottom()) - y),
    );
    (w > 0.0 && h > 0.0).then(|| Rect::new(x, y, w, h))
}

/// Where the rectangle `r`, in fractions of the picture, lies on
/// `picture`.
pub fn placed(r: &Rect, picture: egui::Rect) -> egui::Rect {
    egui::Rect::from_two_pos(
        on((r.x, r.y), picture),
        on((r.right(), r.bottom()), picture),
    )
}
