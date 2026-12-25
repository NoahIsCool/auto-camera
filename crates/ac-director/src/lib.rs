//! Auto-director: proposes the next shot for preview and, when allowed, takes.
//!
//! The operator stays the preview/program authority. The director watches the
//! shot catalog and, once per tick, proposes the shot that should go on air
//! next. In [`DirectorMode::Suggest`] the engine stages that proposal on
//! preview and the operator decides; in [`DirectorMode::Auto`] (opt-in, for
//! unattended use) the director also says when to take it.
//!
//! # Theory
//!
//! The rules follow professional videographers' practice (Rui et al.) and
//! the GAZED shot-selection energy, reduced to a greedy online decision:
//!
//! * **Turns** ([`turn`]): every shot waits its turn. A shot's claim is the
//!   time it has been off program times a weight, and the largest claim is
//!   suggested. The weight is the shot's quality (does the picture show its
//!   subject?) times a ratio for each level its prompt's priority stands
//!   above the lowest, and less for a wide. So shots of one priority go
//!   round in order, the person who walks and the guitar on its stand
//!   alike; a higher priority comes round more often, by the same ratio
//!   however many shots there are; and no shot is left out.
//! * **Hysteresis**: the proposal changes only when another shot's claim
//!   leads its own by a margin δ for a hold time, so near-equal shots do not
//!   flap.
//! * **Doubt** ([`doubt`]): a shot whose quality drops is taken at its
//!   word only when the drop has lasted half a second, the time a shot on
//!   program is given before the fallback. Until then it counts as it was,
//!   so a tracker that blinks costs a shot neither its place nor its turn;
//!   only, nothing is taken on a tick the proposal is in doubt.
//! * **Better** ([`candidate`]): a [`score`] says how good a picture a shot
//!   is (quality, less for a wide, less for a shot only just on air). When
//!   the proposal's leads program's by δ for the hold time, the director
//!   does not wait for the maximum dwell.
//! * **Dwell**: no ordinary take before a minimum dwell; a take is forced at a
//!   maximum dwell (shorter for wides).
//! * **Yielding**: a take that is due does not go to a proposal that a
//!   shot of a better tier leads and is about to replace: it waits for
//!   that shot, one hold time at most. A cut to the wide that a subject
//!   shot would end a moment later is one cut too many.
//! * **Settling**: a take whose shot is still travelling to its subject
//!   waits for the camera, half a second at most. How settled a camera is
//!   times the cut and never chooses the shot.
//! * **Jump cuts**: never propose a shot of the same source whose crop
//!   overlaps program's with IoU above 0.4.
//! * **Fallback**: when program quality stays low for 0.5 s, propose a wide
//!   at once, and in Auto mode take it at once.
//! * **The operator decides**: a skipped suggestion is left out for a while,
//!   and the operator's own switching in Auto mode drops the director to
//!   Suggest, pauses its takes, or (if so set) changes nothing
//!   ([`Takeover`], [`Director::take_over`]).
//!
//! # Invariants
//!
//! * The suggestion is never the program shot, never unavailable, never a
//!   jump cut from program, never a shot skipped within its window, and
//!   below the fallback quality only while its doubt is younger than
//!   `fallback_after`.
//! * There is no take outside Auto mode, and never during a transition or
//!   while the operator's switching pauses auto-takes.
//! * A due take is held back for its camera by at most `settle_wait`, and
//!   for a shot of a better tier that leads its suggestion by at most
//!   `hold`. Neither wait changes a suggestion.
//! * When a suggestion is chosen afresh, no eligible shot has a larger
//!   claim than it; and every shot of positive weight that stays eligible
//!   is suggested in the end.
//! * A doubt younger than `fallback_after` changes no choice of
//!   suggestion; a shot is never taken on a tick it is in doubt.
//! * Off mode outputs nothing and keeps no state.
//! * Everything is deterministic: time enters only as the tick's `now`.
//!
//! See [`director`] for the step-by-step procedure.

pub mod candidate;
pub mod config;
pub mod decision;
pub mod director;
pub mod doubt;
pub mod turn;

pub use candidate::{
    CandidateKind, ScoreWeights, ShotCandidate, base_score, is_jump_cut, recency, score,
};
pub use config::{ConfigError, ContentProfile, DirectorConfig, DirectorMode, Dwell, Takeover};
pub use decision::{DirectorDecision, Handover, Reason, TakeRequest, TransitionHint};
pub use director::{Director, DirectorInput};
