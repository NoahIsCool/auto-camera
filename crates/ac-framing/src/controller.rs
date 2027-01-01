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
//!   a [`Spring`](crate::spring::Spring). Zoom works in log space so zooming
//!   in and out by the same ratio feels equally fast.
//! * **Following.** A spring alone trails whoever walks, by two thirds of
//!   a second of their walk, and loses whoever walks faster than it may
//!   pan. So a centre that moves also carries its subject's pace, read
//!   off the ideal crops of the frames so far, and the spring answers
//!   only to what is left; see below.
//! * **Starts.** A spring starts as hard as its goal is far. Every axis is
//!   therefore held to what it may pick up
//!   ([`FramerConfig::max_pan_accel`], [`FramerConfig::max_zoom_accel`]):
//!   a camera leaves its rest, goes after a box that was seated anew and
//!   catches up with a walker evenly; see below.
//! * **Loss.** When no observation arrives, the shot keeps its framing
//!   instead of drifting: a centre at rest stays, one on its way to where
//!   the subject was last seen goes there, and one that carried their pace
//!   glides to a stop along their way (a twentieth of the crop on from a
//!   walk, a quarter from the fastest pace carried) and stays.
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
//! # Following
//!
//! The rules live with the axis (the `axis` module's docs, "Following",
//! and the `pace` module's for how the pace is read). In short:
//!
//! * The pace is believed slowly and let go of quickly, and a box that a
//!   detector re-seats within one frame is a new place to go to, not a
//!   sprint to keep up with. A source slower than the program is read as
//!   the walk it shows, and a box that flickers, or creeps and is put
//!   back over and over, as the little it travels.
//! * Only a centre that already moves carries it, so sway inside the dead
//!   zone still gives a static shot; and a centre that has caught up with
//!   someone who walks on does not stop, to start again a moment later.
//! * What is carried is at most [`FramerConfig::max_follow_speed`], and
//!   a centre never travels faster than that and
//!   [`FramerConfig::max_pan_speed`] together. Going its subject's way
//!   that leaves the spring the pan speed of its own to reframe with, on
//!   top of the pace: the specification's peak pan speed (C.4) is read as
//!   that limit, on how fast a shot moves across its subject and not on
//!   how fast it may go with them. (Against their way the one bound is
//!   all there is: a box re-seated far behind a fast walker may cross the
//!   crop faster than the pan speed, while the picture itself slows.)
//!   What is carried changes gradually, and a centre that carries is
//!   slowed before an edge of the picture instead of being stopped by it.
//! * The zoom carries nothing, and with `max_follow_speed` at zero neither
//!   do the centres: every step is then the one a spring alone takes, its
//!   start eased as below.
//!
//! # How hard a camera starts
//!
//! From rest a spring's speed grows by 9.5 crop widths a second, each
//! second, for every crop width its goal is away (at the pan's
//! half-life): a shot whose subject is found half a crop off travels at
//! full speed five frames later. The specification asks for an explicit
//! cap on that (C.4, acceleration). So the step of every axis is held back
//! to what something would travel that picked up
//! [`FramerConfig::max_pan_accel`] (the centres, in crop widths) or
//! [`FramerConfig::max_zoom_accel`] (the zoom) each second from the speed
//! the axis had, and ends no faster than such a start does; the `pickup`
//! module's docs have the rule. What comes of it is a cap on what is
//! seen: from one frame to the next a crop's centre, and its width, pick
//! up no more speed than that, at any frame rate. At the defaults a pan
//! is at its speed cap a sixth of a second after it starts, 0.032 crop
//! widths behind one that started at full speed, and a zoom a third of a
//! second.
//!
//! For a centre that carries its subject's pace the cap is counted in the
//! frame of its goal, which travels at that pace. Coming up to the pace of
//! someone who walks off is not held there (seen from them the camera is
//! only falling behind more slowly); what is held is the speed the camera
//! picks up on top of the pace, to make good the ground it lost or to go
//! after a box that was seated anew under a camera that walks. In the
//! picture such a centre is held too, to 2.5 crop widths a second each
//! second, or to its cap where that is set higher. That is what taking
//! up the fastest pace carried asks (2.55), so no walk is followed worse
//! for a cap set low; and a pace and a leap together, which without it
//! show at the four crop widths a second each second at which a pace is
//! believed and more, are picked up at that.
//!
//! The default of the centres' cap is that same 2.5. For a crop a
//! quarter of a 4K picture wide it is twice what the specification's one
//! accepted measurement reads as (1,200 source pixels a second squared:
//! 1.25 of its widths) and a good quarter of what it rejected (8,759:
//! 9.1); for a crop half the picture wide, four times the one and over
//! half the other. It was chosen over 1.25 on three recorded stages
//! (HANDOFF.md, "How hard a camera starts"). Either eases the hardest
//! starts, which without a cap came to 8.6; but at 1.25 one stage's
//! program changed and whoever walks briskly is framed a little worse,
//! and at 2.5 neither. Someone who walks off at up to 0.8 crop widths a
//! second, or stops dead, is framed as by a camera with no cap, to the
//! last bit. What it costs: someone off at once at the fastest pace
//! carried is 0.006 of the crop further from the middle of their shot at
//! worst; someone who turns on the spot at a run, without a pause, up to
//! 0.09; and someone off at a run has the shot on air a sixtieth of its
//! width further from them, and a close shot that they outrun back a
//! quarter of a second later (the tests of starts and turns here, and
//! the engine's of a runner).
//!
//! Only picking up is capped. Slowing down is left to the spring, whose
//! own stop is gentle; to the pace, which is let go of quickly so that a
//! camera stops where its subject does; and to the brake before an edge
//! of the picture. A cap there would have the camera run past its subject
//! and come back, unless the shot led them (the specification's look
//! room, which is not built). So the evaluation harness's gate on motion
//! (`ac-eval`: 1,200 source pixels a second squared, slowing included) is
//! not met by these cameras: not by their stops, and not by their starts
//! in any crop wider than an eighth of a 4K picture. Nor is there a cap
//! on how fast picking up sets in (jerk). And a wall that closes in
//! moves a centre as far as it must, whatever the centre may pick up.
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
//! rounding in the last bit). This holds for every time step, also one
//! that no clock gives (nothing, less than nothing, longer than a float
//! can work with, no number at all: [`crate::spring`], "Steps and goals
//! that are none"), and for every crop given to `new` or `step`, inside
//! the picture or not. [`mod@crate::compose`] makes only crops with a
//! finite centre and a positive, finite width; of any other, `new` takes
//! what it can place, and `step` takes each centre that is no finite
//! number, and a width that is no positive and finite one, for a frame on
//! which that axis was shown no target. Nor does any of these hold the
//! camera for good: after it the shot goes to its targets as after any
//! other step.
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
//! A shot whose springs and goals stay inside the picture, and that
//! carries nothing, moves exactly as it would without walls. A centre that
//! reaches a wall faster than the wall moves (a long reframe that zooms in
//! toward an edge, someone who walks out of the picture) would slow to the
//! wall's speed in one step, the pan easing off abruptly where it used to
//! show the outside of the picture. A centre that follows is therefore
//! slowed on its way in, so that it arrives on the wall at the wall's
//! speed (`Room::ease` in the `axis` module). What is left is the centre
//! of a camera that carries nothing (`max_follow_speed` at zero), which is
//! stopped as described.

use ac_core::{Extent, Point, Preset, Rect};
use serde::{Deserialize, Serialize};

use crate::axis::{Axis, Caps, Carry, LEAP, PACE_SLEW, Room, WALL_BRAKE, with_a_pace};
use crate::compose::{Composition, SubjectGeometry, compose_subject, height_per_width, max_width};
use crate::person::HeadMemory;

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
    /// The fastest pace of its subject a pan or tilt carries, in crop
    /// widths per second, on top of which it reframes at up to
    /// `max_pan_speed`; see "Following" in the module docs. Zero (or
    /// anything that is no positive number) carries none: the camera then
    /// chases where its subject is, trails whoever walks and never travels
    /// faster than `max_pan_speed`. More than 2 carries no more than 2: a
    /// step of the subject's box faster than that is taken for a leap of
    /// the box, not for travel.
    #[serde(default = "default_max_follow_speed")]
    pub max_follow_speed: f64,
    /// The most a pan or tilt picks up speed, in crop widths per second
    /// each second: a camera at rest is at `max_pan_speed` no sooner than
    /// `max_pan_speed / max_pan_accel` seconds later, and from one frame
    /// to the next its crop is seen to pick up no more. A camera that
    /// carries its subject's pace is held to it in what it picks up on
    /// top of that pace, and in the picture to 2.5 (what taking up the
    /// fastest pace asks) or to this cap where it is more. See "How hard
    /// a camera starts" in the module docs. Slowing down is not capped.
    /// Zero (or anything that is no positive, finite number) is no cap:
    /// the camera starts as hard as its spring does.
    #[serde(default = "default_max_pan_accel")]
    pub max_pan_accel: f64,
    /// The most the zoom picks up speed, in natural-log width per second
    /// each second; as `max_pan_accel` otherwise.
    #[serde(default = "default_max_zoom_accel")]
    pub max_zoom_accel: f64,
}

/// Default [`FramerConfig::head_half_life`], in seconds.
const HEAD_HALF_LIFE: f64 = 5.0;

/// [`HEAD_HALF_LIFE`], for serde.
fn default_head_half_life() -> f64 {
    HEAD_HALF_LIFE
}

/// Default [`FramerConfig::max_follow_speed`], in crop widths per second:
/// on recorded stages a close shot's subject walks at up to that (0.97 at
/// the fastest seen), and a higher cap followed nobody better.
const MAX_FOLLOW_SPEED: f64 = 1.0;

/// [`MAX_FOLLOW_SPEED`], for serde.
fn default_max_follow_speed() -> f64 {
    MAX_FOLLOW_SPEED
}

/// Default [`FramerConfig::max_pan_accel`], in crop widths per second
/// each second: what taking up the fastest pace carried asks, so that
/// nobody who walks is followed worse for it, and twice what the
/// specification's one accepted measurement reads as for a crop a quarter
/// of the picture wide (C.4: about 1,200 source pixels a second squared
/// on a 4K source). A pan is at its speed cap a sixth of a second after
/// it starts. Why not the accepted figure itself is in "How hard a camera
/// starts" in the module docs.
const MAX_PAN_ACCEL: f64 = 2.5;

/// [`MAX_PAN_ACCEL`], for serde.
fn default_max_pan_accel() -> f64 {
    MAX_PAN_ACCEL
}

/// Default [`FramerConfig::max_zoom_accel`], in natural-log width per
/// second each second: the zoom is at its speed cap a third of a second
/// after it starts.
const MAX_ZOOM_ACCEL: f64 = 0.8;

/// [`MAX_ZOOM_ACCEL`], for serde.
fn default_max_zoom_accel() -> f64 {
    MAX_ZOOM_ACCEL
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
            max_follow_speed: MAX_FOLLOW_SPEED,
            max_pan_accel: MAX_PAN_ACCEL,
            max_zoom_accel: MAX_ZOOM_ACCEL,
        }
    }
}

/// Relative band around the zoom ceiling in which a shot's "limited by
/// zoom" verdict keeps its last value; see the module docs.
pub const LIMIT_HYSTERESIS: f64 = 0.05;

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
    /// see "Picture edges" in the module docs. A crop that is none is given
    /// a place all the same: the widest crop for a width that is no
    /// positive number, an edge of the picture for a centre that is no
    /// number.
    pub fn new(
        config: FramerConfig,
        initial: Composition,
        source_aspect: f64,
        output_aspect: f64,
    ) -> Self {
        let widest = max_width(source_aspect, output_aspect);
        // A crop with no width (nothing, less, or no number) has no place
        // in the picture: the framer then starts on the widest crop.
        let width = if initial.width > 0.0 {
            initial.width.min(widest)
        } else {
            widest
        };
        let half_w = width / 2.0;
        let half_h = half_w * height_per_width(source_aspect, output_aspect);
        let across = Room::of_centre(half_w, 0.0);
        let down = Room::of_centre(half_h, 0.0);
        let x = across.nearest(initial.center.x);
        let y = down.nearest(initial.center.y);
        let (pan, zoom) = (config.pan_half_life, config.zoom_half_life);
        Self {
            config,
            source_aspect,
            output_aspect,
            x: Axis::new(x, pan, f64::INFINITY, &across),
            y: Axis::new(y, pan, f64::INFINITY, &down),
            log_w: Axis::new(
                width.ln(),
                zoom,
                config.max_zoom_speed,
                &Room::of_log_width(widest),
            ),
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
        let c = &self.config;
        // Both centres are capped alike, in crop widths.
        let pan = Caps {
            speed: c.max_pan_speed * width,
            pickup: c.max_pan_accel * width,
            with_pace: with_a_pace(c.max_pan_accel) * width,
        };
        let zoom = Caps {
            speed: c.max_zoom_speed,
            pickup: c.max_zoom_accel,
            with_pace: c.max_zoom_accel,
        };
        // Both centres follow by the same rule, in crop widths like the pan
        // cap; the zoom carries nothing.
        let carry = (c.max_follow_speed > 0.0).then_some(Carry {
            most: c.max_follow_speed * width,
            leap: LEAP * width,
            slew: PACE_SLEW * width,
            brake: WALL_BRAKE * width,
        });
        // The zoom first: the width it leaves is the room the centre has.
        self.log_w.step(
            target.map(|t| t.width.ln()),
            (1.0 + c.dead_zone_zoom).ln(),
            zoom,
            None,
            dt,
            &Room::of_log_width(widest),
        );
        let half_w = self.log_w.spring.value.exp() / 2.0;
        let closing = half_w * self.log_w.spring.velocity;
        self.x.step(
            target.map(|t| t.center.x),
            c.dead_zone_x * width,
            pan,
            carry,
            dt,
            &Room::of_centre(half_w, closing),
        );
        self.y.step(
            target.map(|t| t.center.y),
            c.dead_zone_y * height,
            pan,
            carry,
            dt,
            &Room::of_centre(half_w * ratio, closing * ratio),
        );
        self.current()
    }
}

#[cfg(test)]
mod tests;
