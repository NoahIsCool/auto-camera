//! The counts a comparison goes through, and what a change in each of
//! them means.
//!
//! # Three kinds of count
//!
//! Every count of a [`Tally`], and the ticks of a trace, is a [`Metric`],
//! named as the report's JSON names it, and of one [`Kind`]:
//!
//! * **Input** ([`Kind::Input`]): the ticks, the looks placed and not,
//!   the things and the boxes left out. These are properties of the
//!   trace's length and of the log, not of what the build did with them.
//!   Two reports that differ in one did not count the same footage.
//! * **Fault** ([`Kind::Fault`]): what an operator would call wrong, and
//!   what can only be right when there is less of it: things nobody
//!   covers, subjects too many, subjects on nothing (in looks, episodes
//!   and the longest), new numbers, wrong jumps, subjects lost, late
//!   retirements, and doubts about a subject that is there.
//! * **Information** ([`Kind::Information`]): what explains the faults
//!   and has no direction of its own. A correction is a jump that put a
//!   subject back, so a build that corrects more is not worse; a
//!   recovery is good after a loss and impossible without one; subjects
//!   are created and retired when people come and go; a subject whose
//!   thing bears another prompt's name as well is where it should be.
//!   `chains` is here too, though it follows from the log alone: it is
//!   the denominator of the new numbers, and the looks and things beside
//!   it already say when the log is another one.
//!
//! # Invariants
//!
//! * [`Metric::ALL`] lists every metric once: the inputs, then the
//!   faults, then the information. Every field of a [`Tally`] is the
//!   metric of its name, and [`Metric::Ticks`] is the one metric that is
//!   not a tally's.

use std::fmt;

use super::Tally;

/// What a compared count is; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A property of the input: a difference means other footage.
    Input,
    /// A count of faults: more is worse.
    Fault,
    /// A count that explains others: more is neither better nor worse.
    Information,
}

/// A count that [`compare()`](super::compare()) compares, named as in
/// the report's JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Metric {
    /// Records of the trace (a source's, or all); not in a query's row.
    Ticks,
    /// [`Tally::looks`].
    Looks,
    /// [`Tally::looks_unplaced`].
    LooksUnplaced,
    /// [`Tally::things`].
    Things,
    /// [`Tally::boxes_ignored`].
    BoxesIgnored,
    /// [`Tally::uncovered`].
    Uncovered,
    /// [`Tally::doubled`].
    Doubled,
    /// [`Tally::on_nothing`].
    OnNothing,
    /// [`Tally::on_nothing_episodes`].
    OnNothingEpisodes,
    /// [`Tally::on_nothing_longest`].
    OnNothingLongest,
    /// [`Tally::new_numbers`].
    NewNumbers,
    /// [`Tally::wrong_jumps`].
    WrongJumps,
    /// [`Tally::lost`].
    Lost,
    /// [`Tally::retired_late`].
    RetiredLate,
    /// [`Tally::unsure_on_a_thing`].
    UnsureOnAThing,
    /// [`Tally::chains`].
    Chains,
    /// [`Tally::without_own_prompt`].
    WithoutOwnPrompt,
    /// [`Tally::created`].
    Created,
    /// [`Tally::retired`].
    Retired,
    /// [`Tally::recovered`].
    Recovered,
    /// [`Tally::jumps`].
    Jumps,
    /// [`Tally::corrections`].
    Corrections,
    /// [`Tally::tracked`].
    Tracked,
    /// [`Tally::unsure`].
    Unsure,
}

impl Metric {
    /// Every metric, in the order they are compared: the inputs, the
    /// faults, the information.
    pub const ALL: [Metric; 24] = [
        Metric::Ticks,
        Metric::Looks,
        Metric::LooksUnplaced,
        Metric::Things,
        Metric::BoxesIgnored,
        Metric::Uncovered,
        Metric::Doubled,
        Metric::OnNothing,
        Metric::OnNothingEpisodes,
        Metric::OnNothingLongest,
        Metric::NewNumbers,
        Metric::WrongJumps,
        Metric::Lost,
        Metric::RetiredLate,
        Metric::UnsureOnAThing,
        Metric::Chains,
        Metric::WithoutOwnPrompt,
        Metric::Created,
        Metric::Retired,
        Metric::Recovered,
        Metric::Jumps,
        Metric::Corrections,
        Metric::Tracked,
        Metric::Unsure,
    ];

    /// The metric's name: its field in the report's JSON.
    pub fn name(self) -> &'static str {
        match self {
            Metric::Ticks => "ticks",
            Metric::Looks => "looks",
            Metric::LooksUnplaced => "looks_unplaced",
            Metric::Things => "things",
            Metric::BoxesIgnored => "boxes_ignored",
            Metric::Uncovered => "uncovered",
            Metric::Doubled => "doubled",
            Metric::OnNothing => "on_nothing",
            Metric::OnNothingEpisodes => "on_nothing_episodes",
            Metric::OnNothingLongest => "on_nothing_longest",
            Metric::NewNumbers => "new_numbers",
            Metric::WrongJumps => "wrong_jumps",
            Metric::Lost => "lost",
            Metric::RetiredLate => "retired_late",
            Metric::UnsureOnAThing => "unsure_on_a_thing",
            Metric::Chains => "chains",
            Metric::WithoutOwnPrompt => "without_own_prompt",
            Metric::Created => "created",
            Metric::Retired => "retired",
            Metric::Recovered => "recovered",
            Metric::Jumps => "jumps",
            Metric::Corrections => "corrections",
            Metric::Tracked => "tracked",
            Metric::Unsure => "unsure",
        }
    }

    /// The metric named `name`, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// Whether the metric counts input, faults or information.
    pub fn kind(self) -> Kind {
        match self {
            Metric::Ticks
            | Metric::Looks
            | Metric::LooksUnplaced
            | Metric::Things
            | Metric::BoxesIgnored => Kind::Input,
            Metric::Uncovered
            | Metric::Doubled
            | Metric::OnNothing
            | Metric::OnNothingEpisodes
            | Metric::OnNothingLongest
            | Metric::NewNumbers
            | Metric::WrongJumps
            | Metric::Lost
            | Metric::RetiredLate
            | Metric::UnsureOnAThing => Kind::Fault,
            Metric::Chains
            | Metric::WithoutOwnPrompt
            | Metric::Created
            | Metric::Retired
            | Metric::Recovered
            | Metric::Jumps
            | Metric::Corrections
            | Metric::Tracked
            | Metric::Unsure => Kind::Information,
        }
    }

    /// Whether the metric is counted from the fast tracker's confidence,
    /// which not every trace carries.
    pub fn of_certainty(self) -> bool {
        matches!(
            self,
            Metric::Tracked | Metric::Unsure | Metric::UnsureOnAThing
        )
    }

    /// The metric's value in `tally`; `None` for [`Metric::Ticks`], which
    /// is not a tally's.
    pub(super) fn of(self, tally: &Tally) -> Option<u64> {
        Some(match self {
            Metric::Ticks => return None,
            Metric::Looks => tally.looks,
            Metric::LooksUnplaced => tally.looks_unplaced,
            Metric::Things => tally.things,
            Metric::BoxesIgnored => tally.boxes_ignored,
            Metric::Uncovered => tally.uncovered,
            Metric::Doubled => tally.doubled,
            Metric::OnNothing => tally.on_nothing,
            Metric::OnNothingEpisodes => tally.on_nothing_episodes,
            Metric::OnNothingLongest => tally.on_nothing_longest,
            Metric::NewNumbers => tally.new_numbers,
            Metric::WrongJumps => tally.wrong_jumps,
            Metric::Lost => tally.lost,
            Metric::RetiredLate => tally.retired_late,
            Metric::UnsureOnAThing => tally.unsure_on_a_thing,
            Metric::Chains => tally.chains,
            Metric::WithoutOwnPrompt => tally.without_own_prompt,
            Metric::Created => tally.created,
            Metric::Retired => tally.retired,
            Metric::Recovered => tally.recovered,
            Metric::Jumps => tally.jumps,
            Metric::Corrections => tally.corrections,
            Metric::Tracked => tally.tracked,
            Metric::Unsure => tally.unsure,
        })
    }
}

impl fmt::Display for Metric {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
