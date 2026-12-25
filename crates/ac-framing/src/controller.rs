//! Per-shot framing controller.
//!
//! Each shot owns a [`ShotFramer`] that turns a stream of ideal crops into a
//! smooth crop path. [`ShotFramer::aim`] makes the ideal crop for a frame
//! from the subject's box and extent ([`compose_subject`]), and
//! [`ShotFramer::step`] follows it:
//!
//! * **Head memory.** The framer owns its shot's [`HeadMemory`] and is its
//!   only writer: every person box passed to `aim` is folded in (untruncated
//!   boxes are averaged, plainly while the memory is young and with
//!   [`FramerConfig::head_half_life`] once it is old; a truncated box can
//!   only raise it, toward what the box shows). An untruncated box is framed
//!   on its own proportions, so Full is always the whole box; the memory
//!   sizes only truncated boxes, so a person whose legs go behind a lectern
//!   keeps their zoom instead of falling back to the fill rule (see
//!   [`crate::person`]). In a slot of its own the memory averages, the same
//!   way, how many head heights a box cut by the bottom of the picture is
//!   assumed to show ([`crate::person::assumed`]): a speaker never seen
//!   whole is framed down from the crown on that bounded guess, steady
//!   through gestures, a walk to the side of the picture and a crown at its
//!   top. The guess never becomes a remembered head, and a remembered head
//!   sizes a box before the guess does. The memory lives and dies with the
//!   shot.
//! * **Dead zone with hysteresis.** The camera starts moving only when the
//!   ideal centre leaves an engage band (a fraction of the current crop size)
//!   and stops once the error is below a quarter of that band. Small sway gives
//!   a static shot, and the camera does not twitch at the band's edge.
//! * **Springs.** Centre x, centre y and log-width each follow their goal with
//!   a [`Spring`]. Zoom works in log space so zooming in and out by the same
//!   ratio feels equally fast.
//! * **Loss.** When no observation arrives, the shot holds its last framing
//!   instead of drifting.
//! * **Picture edges.** The crop always lies inside the source picture; see
//!   below.
//! * **Zoom honesty.** [`ShotFramer::current`] says whether the shot is held
//!   back by its zoom ceiling ([`Composition::limited_by_zoom`]), held while
//!   the subject is unobserved. The verdict has hysteresis: it turns on when
//!   a target needs [`LIMIT_HYSTERESIS`] (5%) more zoom than the ceiling
//!   allows ([`Composition::zoom_fit`] below 0.95) and off when a target
//!   fits with 5% to spare (above 1.05); in between it keeps its last value.
//!   Box jitter from the tracker's scale search (±5% steps) or a new
//!   detection near the ceiling therefore does not flip the "(limited)"
//!   label on and off. A new framer starts from its initial crop's exact
//!   verdict.
//!
//! # Picture edges
//!
//! Every ideal crop lies inside the source picture
//! ([`mod@crate::compose`]), but the three springs travel separately, each
//! with its own dead zone, half-life and speed cap, so left alone they carry
//! the crop over an edge:
//!
//! * A crop that hugs an edge and widens zooms without panning whenever the
//!   new width leaves the zoom dead zone and the new centre stays inside the
//!   pan dead zone (a subject at the edge growing 7% to 16%). The crop then
//!   hangs up to 7% of its width outside for as long as the subject stays.
//! * A shot that zooms in on a subject at an edge pans faster than it
//!   zooms, so its centre is where the tight crop belongs while the crop is
//!   still wide: over a quarter of its width is outside on the way from the
//!   whole picture to a crop a quarter as wide at the edge.
//! * After a stall (one step of more than 1.5 s) the speed-capped zoom
//!   spring overshoots its goal, by up to 5%, so a shot widening to the
//!   widest crop is, for a while, wider than the picture.
//!
//! Outside the picture the compositor has only edge pixels to repeat, on
//! air. So the edges of the picture are walls (`Room`). On every step the
//! zoom moves first and is held to the widest crop the picture allows; then
//! each centre moves and is held at least half the crop away from both of
//! its edges. A crop is moved back inside, never resized: its width is the
//! zoom spring's and its height follows from the width
//! ([`Composition::rect`]), so size and aspect ratio stay intact. Only a
//! crop wider than the picture holds is narrowed, to the widest crop: no
//! shift could bring it inside.
//!
//! **Invariant.** After [`ShotFramer::new`] and after every
//! [`ShotFramer::step`], the rectangle of [`ShotFramer::current`] for the
//! framer's own aspect ratios lies inside the source picture (to within
//! rounding in the last bit). This holds for every finite time step and
//! every crop with a finite centre and a positive, finite width given to
//! `new` or `step`, inside the picture or not; [`mod@crate::compose`] makes
//! no other kind.
//!
//! The walls act on the springs, not on a copy of the crop handed out. A
//! crop clamped only on its way out would leave its springs outside the
//! picture, and a pan back inside would first cross that hidden distance
//! while the picture stood still. Nor may a wall disturb the spring it
//! stops, or the shot would stutter along the edge:
//!
//! * A spring put back at a wall takes the wall's position and, if it was
//!   travelling into the wall, the wall's speed. The walls of a centre move
//!   while the zoom changes the size of the crop, at `half * d(ln w)/dt`,
//!   where `half` is half the crop's width or height. So a spring carries no
//!   speed into a wall: it rides a wall that pushes it in (a zoom out at the
//!   edge) or gives way (a zoom in toward the edge) at the wall's own speed,
//!   and when its goal moves back inside it leaves at once, from the speed
//!   the picture shows, like a shot at rest anywhere else.
//! * The goal is left alone. A spring whose goal lies behind a wall keeps
//!   pressing on it and is put back every step, so it is exactly on the wall
//!   while the wall stands, and follows the wall the moment it gives way.
//! * An axis a wall keeps from its goal has arrived at the nearest place the
//!   wall allows: it comes to rest there, so small sway stays inside the
//!   dead zone instead of being followed.
//!
//! A shot whose springs and goals stay inside the picture moves exactly as
//! it would without walls. What is left: a centre that reaches a wall
//! faster than the wall moves (a long reframe that zooms in toward an edge)
//! slows to the wall's speed in one step, so the pan eases off abruptly
//! where it used to show the outside of the picture.

use ac_core::{Extent, Point, Preset, Rect};
use serde::{Deserialize, Serialize};

use crate::compose::{Composition, SubjectGeometry, compose_subject, height_per_width, max_width};
use crate::person::HeadMemory;
use crate::spring::Spring;

/// Tuning for a [`ShotFramer`].
///
/// Defaults follow the rebuild specification's framing ranges.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FramerConfig {
    /// Half-life of pan and tilt, in seconds.
    pub pan_half_life: f64,
    /// Half-life of zoom, in seconds.
    pub zoom_half_life: f64,
    /// Peak pan/tilt speed in crop widths per second.
    pub max_pan_speed: f64,
    /// Peak zoom speed in natural-log width per second.
    pub max_zoom_speed: f64,
    /// Horizontal engage band as a fraction of crop width.
    pub dead_zone_x: f64,
    /// Vertical engage band as a fraction of crop height.
    pub dead_zone_y: f64,
    /// Zoom engage band as a fraction of crop width.
    pub dead_zone_zoom: f64,
    /// Half-life of a shot's remembered head height, in seconds. Long, so
    /// box jitter, raised hands and an instrument above the head barely move
    /// the scale (an inferred default; tune on footage). It rules once the
    /// memory holds more than `head_half_life / ln 2` seconds of untruncated
    /// boxes; a younger memory is their plain average ([`crate::person`]).
    #[serde(default = "default_head_half_life")]
    pub head_half_life: f64,
}

/// Default [`FramerConfig::head_half_life`], in seconds.
const HEAD_HALF_LIFE: f64 = 5.0;

/// [`HEAD_HALF_LIFE`], for serde.
fn default_head_half_life() -> f64 {
    HEAD_HALF_LIFE
}

impl Default for FramerConfig {
    fn default() -> Self {
        Self {
            pan_half_life: 0.45,
            zoom_half_life: 0.8,
            max_pan_speed: 0.4,
            max_zoom_speed: 0.25,
            dead_zone_x: 0.08,
            dead_zone_y: 0.05,
            dead_zone_zoom: 0.07,
            head_half_life: HEAD_HALF_LIFE,
        }
    }
}

/// Fraction of the engage band below which a moving axis comes to rest.
const RELEASE_RATIO: f64 = 0.25;

/// Relative band around the zoom ceiling in which a shot's "limited by
/// zoom" verdict keeps its last value; see the module docs.
pub const LIMIT_HYSTERESIS: f64 = 0.05;

/// The stretch of one axis the source picture leaves the crop, with a wall
/// at either end; see "Picture edges" in the module docs.
#[derive(Debug, Clone, Copy)]
struct Room {
    /// The lowest value allowed.
    lo: f64,
    /// The highest value allowed; never below `lo`.
    hi: f64,
    /// Speed at which both walls close in on the middle of the room, in
    /// units per second: positive while the crop grows, negative while it
    /// shrinks, zero for walls that stand.
    closing: f64,
}

impl Room {
    /// The room of the log-width: nothing wider than `widest`, the widest
    /// crop the picture holds. There is no wall on the narrow side: how far
    /// a shot may zoom in is the target's business ([`mod@crate::compose`]).
    fn of_log_width(widest: f64) -> Self {
        Self {
            lo: f64::NEG_INFINITY,
            hi: widest.ln(),
            closing: 0.0,
        }
    }

    /// The room of the centre of a crop that reaches `half` of the picture
    /// to either side of it, while `half` grows by `closing` per second. A
    /// crop as large as the picture has one place to be, the middle.
    fn of_centre(half: f64, closing: f64) -> Self {
        let half = half.min(0.5);
        Self {
            lo: half,
            hi: 1.0 - half,
            closing,
        }
    }

    /// The value in the room nearest to `value`.
    fn nearest(&self, value: f64) -> f64 {
        value.max(self.lo).min(self.hi)
    }

    /// Puts `spring` back in the room if it left: at the wall it crossed,
    /// travelling into that wall no faster than the wall itself moves.
    fn confine(&self, spring: &mut Spring) {
        if spring.value < self.lo {
            spring.value = self.lo;
            spring.velocity = spring.velocity.max(self.closing);
        } else if spring.value > self.hi {
            spring.value = self.hi;
            spring.velocity = spring.velocity.min(-self.closing);
        }
    }
}

/// One axis with dead-zone hysteresis.
#[derive(Debug, Clone, Copy)]
struct Axis {
    /// The critically damped spring that moves the value.
    spring: Spring,
    /// Where the spring is heading; it follows the target only while moving.
    goal: f64,
    /// The target left the dead band and the axis is travelling to it.
    moving: bool,
}

impl Axis {
    /// An axis at rest at `value`.
    fn new(value: f64, half_life: f64, max_speed: f64) -> Self {
        Self {
            spring: Spring::new(value, half_life, max_speed),
            goal: value,
            moving: false,
        }
    }

    /// Updates the goal if the target left the band, steps the spring and
    /// keeps it in `room`. A moving axis comes to rest near its goal, or
    /// near the wall of `room` that keeps it from its goal.
    fn step(&mut self, target: Option<f64>, band: f64, max_speed: f64, dt: f64, room: &Room) {
        if let Some(target) = target {
            let error = (target - self.spring.value).abs();
            if !self.moving && error > band {
                self.moving = true;
            }
            if self.moving {
                self.goal = target;
            }
        }
        self.spring.max_speed = max_speed;
        self.spring.step(self.goal, dt);
        room.confine(&mut self.spring);
        let reachable = room.nearest(self.goal);
        if self.moving && (reachable - self.spring.value).abs() < band * RELEASE_RATIO {
            self.moving = false;
        }
    }
}

/// Smooth framing state of one shot.
#[derive(Debug, Clone)]
pub struct ShotFramer {
    /// Tuning.
    config: FramerConfig,
    /// Width divided by height of the source picture.
    source_aspect: f64,
    /// Width divided by height of the output picture.
    output_aspect: f64,
    /// Horizontal centre of the crop.
    x: Axis,
    /// Vertical centre of the crop.
    y: Axis,
    /// Natural log of the crop width, so zoom moves evenly in scale.
    log_w: Axis,
    /// The shot is held back by its zoom ceiling, with hysteresis; see the
    /// module docs.
    limited_by_zoom: bool,
    /// [`Composition::zoom_fit`] of the newest target.
    zoom_fit: f64,
    /// The shot's remembered head height and assumed head count; written
    /// only by [`Self::aim`].
    head: HeadMemory,
}

impl ShotFramer {
    /// A framer resting at `initial`, moved inside the source picture if it
    /// is not (narrowed to the widest crop the picture holds, then shifted);
    /// see "Picture edges" in the module docs.
    pub fn new(
        config: FramerConfig,
        initial: Composition,
        source_aspect: f64,
        output_aspect: f64,
    ) -> Self {
        let width = initial.width.min(max_width(source_aspect, output_aspect));
        let half_w = width / 2.0;
        let half_h = half_w * height_per_width(source_aspect, output_aspect);
        let x = Room::of_centre(half_w, 0.0).nearest(initial.center.x);
        let y = Room::of_centre(half_h, 0.0).nearest(initial.center.y);
        Self {
            config,
            source_aspect,
            output_aspect,
            x: Axis::new(x, config.pan_half_life, f64::INFINITY),
            y: Axis::new(y, config.pan_half_life, f64::INFINITY),
            log_w: Axis::new(width.ln(), config.zoom_half_life, config.max_zoom_speed),
            limited_by_zoom: initial.limited_by_zoom,
            zoom_fit: initial.zoom_fit,
            head: HeadMemory::new(),
        }
    }

    /// The ideal crop for a subject seen at `bbox` with `extent`, `dt`
    /// seconds after the previous call, under `preset`, for this framer's
    /// aspect ratios.
    ///
    /// A person box first updates the shot's head memory, which then sizes
    /// the shot only if the box looks truncated ([`compose_subject`]): by
    /// the remembered head or, with none, by the assumed head count when
    /// the bottom of the picture cuts the box. Objects never touch the
    /// memory.
    pub fn aim(&mut self, bbox: &Rect, extent: Extent, preset: &Preset, dt: f64) -> Composition {
        let (remembered_head, assumed_heads) = match extent {
            Extent::Person => {
                let half_life = self.config.head_half_life;
                let head = self.head.observe(bbox, self.source_aspect, half_life, dt);
                (head, self.head.assumed_heads())
            }
            Extent::Object => (None, None),
        };
        let subject = SubjectGeometry {
            bbox: *bbox,
            extent,
            remembered_head,
            assumed_heads,
        };
        compose_subject(&subject, preset, self.source_aspect, self.output_aspect)
    }

    /// The shot's remembered head height, as a fraction of the source
    /// height, once a person box could be measured.
    pub fn head_height(&self) -> Option<f64> {
        self.head.get()
    }

    /// How many head heights the shot's boxes cut by the bottom of the
    /// picture are assumed to show, once one that can be guessed was seen
    /// ([`HeadMemory::assumed_heads`]).
    pub fn assumed_heads(&self) -> Option<f64> {
        self.head.assumed_heads()
    }

    /// How far past its crop the framer lets the ideal crop reach before it
    /// moves: per side, as a fraction of the crop's width and of its
    /// height.
    ///
    /// A centre rests while the ideal centre is inside its dead zone, and
    /// the zoom while the ideal width is inside its own, so on a framer at
    /// rest no edge of the ideal crop is further outside the crop than
    /// `dead_zone_x + dead_zone_zoom / 2` of its width or `dead_zone_y +
    /// dead_zone_zoom / 2` of its height (half the zoom's band falls on
    /// either side). An axis that has just come to rest is within a
    /// quarter of its dead zone, and one held back by an edge of the
    /// picture has the ideal crop inside the picture, so inside the crop,
    /// on that side: the bound has no exception. The engine counts a shot
    /// whose ideal crop is within this margin as showing all it is meant
    /// to: its camera is where its framer means it to be. Negative and NaN
    /// dead zones count as none.
    pub fn slack(&self) -> (f64, f64) {
        let c = &self.config;
        let zoom = c.dead_zone_zoom.max(0.0) / 2.0;
        (c.dead_zone_x.max(0.0) + zoom, c.dead_zone_y.max(0.0) + zoom)
    }

    /// The current crop; inside the source picture (see "Picture edges" in
    /// the module docs).
    pub fn current(&self) -> Composition {
        Composition {
            center: Point {
                x: self.x.spring.value,
                y: self.y.spring.value,
            },
            width: self.log_w.spring.value.exp(),
            limited_by_zoom: self.limited_by_zoom,
            zoom_fit: self.zoom_fit,
        }
    }

    /// Advances by `dt` seconds. `target` is the ideal crop for this frame, or
    /// `None` when the subject was not observed. The crop returned lies
    /// inside the source picture, like every [`current`](Self::current) one.
    pub fn step(&mut self, target: Option<Composition>, dt: f64) -> Composition {
        if let Some(t) = target {
            self.zoom_fit = t.zoom_fit;
            if t.zoom_fit < 1.0 - LIMIT_HYSTERESIS {
                self.limited_by_zoom = true;
            } else if t.zoom_fit > 1.0 + LIMIT_HYSTERESIS {
                self.limited_by_zoom = false;
            }
        }
        let ratio = height_per_width(self.source_aspect, self.output_aspect);
        let widest = max_width(self.source_aspect, self.output_aspect);
        let width = self.current().width;
        let height = width * ratio;
        let pan_speed = self.config.max_pan_speed * width;
        let c = &self.config;
        // The zoom first: the width it leaves is the room the centre has.
        self.log_w.step(
            target.map(|t| t.width.ln()),
            (1.0 + c.dead_zone_zoom).ln(),
            c.max_zoom_speed,
            dt,
            &Room::of_log_width(widest),
        );
        let half_w = self.log_w.spring.value.exp() / 2.0;
        let closing = half_w * self.log_w.spring.velocity;
        self.x.step(
            target.map(|t| t.center.x),
            c.dead_zone_x * width,
            pan_speed,
            dt,
            &Room::of_centre(half_w, closing),
        );
        self.y.step(
            target.map(|t| t.center.y),
            c.dead_zone_y * height,
            pan_speed,
            dt,
            &Room::of_centre(half_w * ratio, closing * ratio),
        );
        self.current()
    }
}

#[cfg(test)]
mod tests;
