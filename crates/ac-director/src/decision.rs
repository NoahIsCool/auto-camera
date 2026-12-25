//! What the director tells the engine and the operator each tick.
//!
//! A [`DirectorDecision`] has three parts:
//!
//! * `suggestion`: the shot the engine should stage on preview, or `None`.
//! * `take`: in Auto mode only, a request to put a shot on program now.
//! * `reason`: one [`Reason`] for the operator UI, with a [`Display`] text.
//!
//! Invariants upheld by the director: a `take` names the same shot as
//! `suggestion`; there is never a `take` outside Auto mode, during a
//! transition or while the operator's switching pauses auto-takes
//! ([`Reason::Paused`]); in Off mode both are `None` and the reason is
//! [`Reason::Off`]; and `suggestion` is `None` only with [`Reason::Off`] or
//! [`Reason::NoCandidate`].
//!
//! A [`Handover`] is the other thing the director tells the engine: what an
//! operator's manual action did to a director in Auto mode, so the operator
//! can be told.
//!
//! [`Display`]: std::fmt::Display

use std::fmt;
use std::time::Duration;

use ac_core::ShotId;
use serde::{Deserialize, Serialize};

/// How the engine should transition for a take.
///
/// This is a hint: the engine maps it onto its switcher's transitions
/// (`Cut` to a cut, `Mix` to the selected dissolve).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionHint {
    /// Instant change.
    Cut,
    /// Cross-dissolve.
    Mix,
}

/// A request to put a shot on program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakeRequest {
    /// The shot to take. The engine stages it on preview first if it is not
    /// there already (fallback and establishing takes do not wait for it).
    pub shot: ShotId,
    /// Suggested transition.
    pub transition: TransitionHint,
}

/// Why the director decided what it did, for the operator UI.
///
/// Only one reason is reported per tick. In Auto mode a take or a reason
/// for withholding one takes precedence over the suggestion's own reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The director is off.
    Off,
    /// No shot can be suggested: everything is unavailable, too weak, on
    /// program, or a jump cut from program.
    NoCandidate,
    /// Nothing is on program; the suggestion establishes the scene (a wide
    /// when one is eligible). Auto takes it at once.
    NothingOnAir,
    /// Program quality stayed below the fallback threshold; the suggestion is
    /// a wide when one is eligible. Auto takes it at once with a cut.
    Fallback,
    /// The suggestion is the eligible shot whose turn it is; no take is due.
    Best,
    /// The suggestion is kept by hysteresis: `challenger`'s claim leads its
    /// own by the margin but has not held the lead for the hold time yet.
    /// In Auto mode this is also the reason while a take that is due waits
    /// for a challenger of a better tier.
    Holding {
        /// The shot that may replace the suggestion.
        challenger: ShotId,
    },
    /// The suggestion's subject is in doubt (its quality has just fallen
    /// under the fallback threshold, [`crate::doubt`]); it keeps its place
    /// for a moment and nothing is taken meanwhile.
    Doubted {
        /// Time until the shot is no longer suggested if the doubt lasts.
        remaining: Duration,
    },
    /// Auto: program has not reached its minimum dwell.
    MinDwell {
        /// Time until the minimum dwell is reached.
        remaining: Duration,
    },
    /// Auto: a take is due but the suggestion is not on preview yet.
    AwaitingPreview,
    /// Auto: a take is due and staged, and waits for the suggested shot's
    /// camera to settle.
    Settling {
        /// Time until the take goes whether the shot has settled or not.
        remaining: Duration,
    },
    /// Auto: a transition is running, so no take is requested.
    TransitionInProgress,
    /// Auto: the operator's own switching paused auto-takes
    /// ([`Takeover::Pause`](crate::Takeover::Pause)); the suggestion is
    /// still staged as in Suggest mode.
    Paused {
        /// Time until auto-takes resume, unless the operator switches again.
        remaining: Duration,
    },
    /// Auto take: the suggestion beat program by the margin for the hold time.
    Better,
    /// Auto take: program reached its maximum dwell.
    MaxDwell,
}

impl Reason {
    /// A short name for the kind of reason that stays the same from tick
    /// to tick, for logs and traces: the variant's name in snake case.
    /// (The [`fmt::Display`] text is for the operator and counts seconds
    /// down.)
    pub fn kind(&self) -> &'static str {
        match self {
            Reason::Off => "off",
            Reason::NoCandidate => "no_candidate",
            Reason::NothingOnAir => "nothing_on_air",
            Reason::Fallback => "fallback",
            Reason::Best => "best",
            Reason::Holding { .. } => "holding",
            Reason::Doubted { .. } => "doubted",
            Reason::MinDwell { .. } => "min_dwell",
            Reason::AwaitingPreview => "awaiting_preview",
            Reason::Settling { .. } => "settling",
            Reason::TransitionInProgress => "transition_in_progress",
            Reason::Paused { .. } => "paused",
            Reason::Better => "better",
            Reason::MaxDwell => "max_dwell",
        }
    }

    /// The shot this reason is about, for a reason that names one.
    pub fn about(&self) -> Option<&ShotId> {
        match self {
            Reason::Holding { challenger } => Some(challenger),
            _ => None,
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::Off => f.write_str("auto-director off"),
            Reason::NoCandidate => f.write_str("no shot available to suggest"),
            Reason::NothingOnAir => f.write_str("nothing on program: establishing shot"),
            Reason::Fallback => f.write_str("program shot lost: falling back to wide"),
            Reason::Best => f.write_str("next shot in turn"),
            Reason::Holding { challenger } => {
                write!(
                    f,
                    "holding suggestion while {} keeps its lead",
                    challenger.0
                )
            }
            Reason::Doubted { remaining } => write!(
                f,
                "suggested shot's subject in doubt: holding its place ({:.1} s at most)",
                remaining.as_secs_f64()
            ),
            Reason::MinDwell { remaining } => write!(
                f,
                "holding program for minimum dwell ({:.1} s left)",
                remaining.as_secs_f64()
            ),
            Reason::AwaitingPreview => f.write_str("take due: waiting for suggestion on preview"),
            Reason::Settling { remaining } => write!(
                f,
                "take due: waiting for the shot to settle ({:.1} s at most)",
                remaining.as_secs_f64()
            ),
            Reason::TransitionInProgress => f.write_str("transition in progress"),
            Reason::Paused { remaining } => write!(
                f,
                "auto-takes paused while you switch ({:.1} s left)",
                remaining.as_secs_f64()
            ),
            Reason::Better => f.write_str("taking: suggestion beats program"),
            Reason::MaxDwell => f.write_str("taking: program reached maximum dwell"),
        }
    }
}

/// What an operator's manual action did to a director in Auto mode, by its
/// [`Takeover`](crate::Takeover) setting; see
/// [`Director::take_over`](crate::Director::take_over).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handover {
    /// The director dropped from Auto to Suggest mode.
    ToSuggest,
    /// The director's takes are held for this long from the action.
    Paused(Duration),
}

impl fmt::Display for Handover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Handover::ToSuggest => f.write_str("the director dropped to Suggest"),
            Handover::Paused(pause) => write!(
                f,
                "the director's takes are paused for {:.0} s",
                pause.as_secs_f64()
            ),
        }
    }
}

/// The director's output for one tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectorDecision {
    /// Shot to stage on preview.
    pub suggestion: Option<ShotId>,
    /// Shot to put on program now (Auto mode only).
    pub take: Option<TakeRequest>,
    /// Explanation for the operator.
    pub reason: Reason,
}

impl DirectorDecision {
    /// The decision of a director that is off: nothing at all.
    pub fn off() -> Self {
        Self {
            suggestion: None,
            take: None,
            reason: Reason::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_decision_is_empty() {
        let d = DirectorDecision::off();
        assert!(d.suggestion.is_none() && d.take.is_none());
        assert_eq!(d.reason, Reason::Off);
    }

    #[test]
    fn reasons_render_operator_text() {
        let holding = Reason::Holding {
            challenger: ShotId("drums".into()),
        };
        assert!(holding.to_string().contains("drums"));
        let dwell = Reason::MinDwell {
            remaining: Duration::from_millis(1500),
        };
        assert!(dwell.to_string().contains("1.5 s"));
        let paused = Reason::Paused {
            remaining: Duration::from_millis(7200),
        };
        assert!(paused.to_string().contains("7.2 s left"), "{paused}");
        let settling = Reason::Settling {
            remaining: Duration::from_millis(400),
        };
        assert!(settling.to_string().contains("0.4 s at most"), "{settling}");
        let doubted = Reason::Doubted {
            remaining: Duration::from_millis(300),
        };
        assert!(doubted.to_string().contains("in doubt"), "{doubted}");
        assert!(doubted.to_string().contains("0.3 s at most"), "{doubted}");
        for r in [
            Reason::Off,
            Reason::NoCandidate,
            Reason::NothingOnAir,
            Reason::Fallback,
            Reason::Best,
            Reason::AwaitingPreview,
            Reason::TransitionInProgress,
            Reason::Better,
            Reason::MaxDwell,
        ] {
            assert!(!r.to_string().is_empty());
        }
    }

    #[test]
    fn every_reason_has_a_kind_named_after_its_variant() {
        let shot = ShotId("cam/1/medium".into());
        let remaining = Duration::from_millis(300);
        let all = [
            Reason::Off,
            Reason::NoCandidate,
            Reason::NothingOnAir,
            Reason::Fallback,
            Reason::Best,
            Reason::Holding {
                challenger: shot.clone(),
            },
            Reason::Doubted { remaining },
            Reason::MinDwell { remaining },
            Reason::AwaitingPreview,
            Reason::Settling { remaining },
            Reason::TransitionInProgress,
            Reason::Paused { remaining },
            Reason::Better,
            Reason::MaxDwell,
        ];
        let mut kinds = std::collections::HashSet::new();
        for reason in &all {
            // The variant's name as `Debug` prints it, in snake case.
            let debug = format!("{reason:?}");
            let mut snake = String::new();
            for c in debug.chars().take_while(char::is_ascii_alphanumeric) {
                if c.is_ascii_uppercase() && !snake.is_empty() {
                    snake.push('_');
                }
                snake.push(c.to_ascii_lowercase());
            }
            assert_eq!(reason.kind(), snake);
            assert!(kinds.insert(reason.kind()), "{snake} is the kind of two");
            // Only a reason that names a shot is about one.
            let names = matches!(reason, Reason::Holding { .. });
            assert_eq!(reason.about(), names.then_some(&shot), "{snake}");
        }
        // The time left is no part of the kind.
        let later = Reason::MinDwell {
            remaining: Duration::from_secs(2),
        };
        assert_eq!(later.kind(), "min_dwell");
    }

    #[test]
    fn handovers_render_operator_text() {
        assert_eq!(
            Handover::ToSuggest.to_string(),
            "the director dropped to Suggest"
        );
        assert_eq!(
            Handover::Paused(Duration::from_secs(10)).to_string(),
            "the director's takes are paused for 10 s"
        );
    }
}
