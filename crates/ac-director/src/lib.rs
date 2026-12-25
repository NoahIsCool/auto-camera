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
//! * **Score** every candidate with [`score`]: weighted quality (does the
//!   picture show its subject?), plus a bonus for each level its prompt's
//!   priority stands above the lowest, minus a recency penalty for a shot
//!   that was on air lately. With one priority everywhere the bonus is zero
//!   for every shot.
//! * **Turns**: shots that score alike take turns, the one longest off air
//!   first ([`waited_longer`]). Most shots on a stage do score alike (each
//!   shows its subject), so this, not the size of a score, is what shares
//!   the air among them, the person who walks and the guitar on its stand
//!   alike.
//! * **Hysteresis**: the proposal changes only when a challenger leads it by a
//!   margin δ for a hold time, so near-equal shots do not flap.
//! * **Dwell**: no ordinary take before a minimum dwell; a take is forced at a
//!   maximum dwell (shorter for wides).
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
//! * The suggestion is never the program shot, never unavailable, never below
//!   the fallback quality, never a jump cut from program, never a shot
//!   skipped within its window.
//! * There is no take outside Auto mode, and never during a transition or
//!   while the operator's switching pauses auto-takes.
//! * A due take is held back for its camera by at most `settle_wait`, and
//!   the wait changes no suggestion.
//! * Among the eligible shots of the best score, none that has waited
//!   longer off air than the suggested one is passed over when a
//!   suggestion is chosen afresh.
//! * Off mode outputs nothing and keeps no state.
//! * Everything is deterministic: time enters only as the tick's `now`.
//!
//! See [`director`] for the step-by-step procedure.

pub mod candidate;
pub mod config;
pub mod decision;
pub mod director;

pub use candidate::{
    CandidateKind, ScoreWeights, ShotCandidate, base_score, is_jump_cut, recency, score,
    waited_longer,
};
pub use config::{ConfigError, ContentProfile, DirectorConfig, DirectorMode, Dwell, Takeover};
pub use decision::{DirectorDecision, Handover, Reason, TakeRequest, TransitionHint};
pub use director::{Director, DirectorInput};
