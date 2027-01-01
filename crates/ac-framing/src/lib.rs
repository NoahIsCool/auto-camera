//! Smooth virtual-camera framing.
//!
//! The framing pipeline for one shot runs once per output frame:
//!
//! 1. [`compose_subject`] turns the subject's latest box, what that box
//!    covers ([`Extent`]) and the shot's [`Preset`] into an ideal crop: shot
//!    size, headroom, zoom limits and source bounds. An object box is sized
//!    by how much of the frame it fills ([`compose()`], the fill rule); a
//!    whole-person box is cut at a body line measured in head heights from
//!    the crown ([`person`]), on an assumed head when the bottom of the
//!    picture cuts the person and they were never seen whole
//!    ([`person::assumed`]). A crop the zoom ceiling keeps from its size
//!    says so ([`Composition::limited_by_zoom`]).
//! 2. [`ShotFramer`] remembers the person's head height for its shot
//!    ([`HeadMemory`]), so a box truncated by a lectern keeps its scale,
//!    and, apart from it, the assumed head count of a person the bottom of
//!    the picture cuts, so their shots stay steady through gestures; it
//!    decides whether the camera should move at all (a dead zone with
//!    hysteresis, so a subject that sways slightly gets a static shot), then
//!    follows the ideal crop with critically damped [`Spring`]s on centre
//!    and log-width, with explicit caps on their speed and on how fast they
//!    pick it up, the centres carrying the pace of a subject who walks so
//!    that the shot stays composed on them ([`controller`], "Following"),
//!    and keeps the smoothed crop inside the source picture, whose edges
//!    are walls to the springs.
//!
//! Everything here is a pure function of its inputs and `dt`, so it can be
//! tested deterministically and evaluated offline on recorded observations.
//!
//! [`Extent`]: ac_core::Extent
//! [`Preset`]: ac_core::Preset

mod axis;
pub mod compose;
pub mod controller;
mod pace;
pub mod person;
mod pickup;
pub mod spring;

pub use compose::{Composition, SubjectGeometry, compose, compose_subject};
pub use controller::{FramerConfig, ShotFramer};
pub use person::HeadMemory;
pub use spring::Spring;
