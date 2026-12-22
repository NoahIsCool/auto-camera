//! The detector's readings: whether each source that looks for prompts
//! gets detection results, and whether its detector is close to being too
//! slow (see the parent module for the table and the holds).
//!
//! # Theory
//!
//! The slow detector finds subjects; the fast tracker only follows the
//! ones it was given. So when no detection result is applied any more (a
//! pass takes longer than its result stays usable, every pass fails, the
//! detector's process died), the window keeps looking healthy: the people
//! already framed are still followed, and nobody new is ever found. These
//! rules say so, per source, with the reason and what the operator can do
//! about it in the window.
//!
//! The engine measures the wait
//! ([`DiscoveryStats::waiting_since`]): since when the source has wanted
//! results (its detector ready, at least one prompt, the source
//! delivering) and had none applied. A source that wants none is not read
//! at all, so its causes are gone: no prompts, no detector, the source
//! offline, the engine stopped. Nor is a detector's first look waited
//! for: a model answers its first request slowly, so the wait starts when
//! that request has ended (the engine's own request timeout bounds it;
//! see `crate::core`'s pass handling).
//!
//! **Not delivering** reads *bad* once the wait reaches the source's
//! limit: [`DETECTOR_AFTER`], or longer when results are spaced further
//! apart even with a detector that keeps up, which is one request
//! interval plus the oldest a result may be for every source that takes
//! turns on a shared detector. It reads *good* while the wait is below
//! the limit and the newest request ended applied, and *unsure*
//! otherwise (a stale or failed pass before the limit). A detector still
//! preparing (loading its model; a first run compiles it, which takes
//! minutes) is not read until [`PREPARING_AFTER`] of media time, then
//! bad: nothing prepares that long.
//!
//! The sentence gives the reason, the first that applies:
//!
//! 1. the detector's process is down or starting again (the sidecar's
//!    host says so), with why it was lost;
//! 2. the detector is too slow, with the time a look takes: the newest
//!    pass that returned took about as long as a result may be old and
//!    was dropped as stale (or the engine gave up on the one after it), or
//!    the sidecar's host waited longer than that for the newest request it
//!    sent (the answer came late, or not by its deadline);
//! 3. the detector answers with an error, quoted briefly;
//! 4. the detector does not answer;
//! 5. no request has ended since the last applied result (one is running,
//!    or the source waits for its turn).
//!
//! **Slow** is the warning before that: results are still applied, but
//! the newest pass took at least [`SLOW_SHARE`] of the oldest a result may
//! be, so a little more load and they are dropped. It reads good at
//! [`FAST_SHARE`] or below, unsure in between and when the newest request
//! was not timed (it failed or got no answer). It is not read while the
//! source's not-delivering cause reads bad: the alarm replaces its
//! warning.
//!
//! # What to do about a slow detector
//!
//! Both the warning and the too-slow sentences end with what makes a look
//! faster. Fewer prompts always do. But when the detector also looks at
//! magnified tiles of the picture
//! ([`EngineSnapshot::detector_tiles`]: OWLv2 with its tiles on, which is
//! how a studio starts out), a look is about three inferences instead of
//! one, and one switch in Settings turns that off without costing a
//! prompt. The advice then names that switch first, by the exact words
//! the window labels it with ([`LOOK_CLOSER`], which the window draws its
//! checkbox from), and the prompts second. With the tiles off, or with
//! another detector, it names the prompts alone, as there is no such
//! switch to find.
//!
//! Settings restarts the studio, so the window does not open it while the
//! output is live ([`OutputView::live`](crate::OutputView::live)), which
//! is when a slow detector hurts most. Advice that begins with a switch
//! the operator cannot reach sends them to a button that is off in the
//! middle of a show. So while the output is live the order turns around
//! ([`Switch::Later`]): the prompts first, which can be removed at once,
//! and the switch for when the output has been stopped.
//!
//! # Invariants
//!
//! * Pure: the readings are a function of the snapshot alone, with times
//!   compared on the master clock the snapshot carries.
//! * A source with no detector, no prompts or a detector within its
//!   preparation time has no reading, so it can raise nothing.
//! * Per source, at most one of the two causes reads bad in one snapshot.

use std::time::Duration;

use ac_sidecar::{HostState, HostStatus};

use super::rules::{Read, Reading};
use super::{AlarmCause, DETECTOR_AFTER, FAST_SHARE, PREPARING_AFTER, SLOW_SHARE};
use crate::snapshot::{DiscoveryStats, EngineSnapshot, PassOutcome, SourceView};

/// What a detector that delivers nothing means on stage; part of every
/// not-delivering sentence.
const EFFECT: &str =
    "new people and objects are not found (those already framed are still followed)";

/// What the operator can do about a detector that is too slow and has no
/// tiles to turn off.
const FASTER: &str = "Remove prompts you do not need to make it faster.";

/// The label of the Settings switch that turns the detector's tiles off,
/// exactly as the window writes it: the window draws its checkbox from
/// this constant, so the words an alarm gives the operator are the words
/// they find in Settings.
pub const LOOK_CLOSER: &str = "Look closer for small or far-away subjects (slower)";

/// Whether the advice on a slow detector can name the Settings switch
/// that turns its tiles off, and when the operator can reach it; see the
/// module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Switch {
    /// The detector's passes look at no tiles: there is no switch to name.
    Absent,
    /// The tiles are on and Settings can be opened now.
    Now,
    /// The tiles are on, but the output is live, so Settings opens only
    /// once the output has been stopped.
    Later,
}

impl Switch {
    /// What `snap` says about the switch: whether the detector's passes
    /// look at tiles, and whether the output is live.
    fn of(snap: &EngineSnapshot) -> Self {
        match (snap.detector_tiles, snap.running && snap.output.live()) {
            (false, _) => Self::Absent,
            (true, false) => Self::Now,
            (true, true) => Self::Later,
        }
    }
}

/// What the operator can do about a detector that is too slow: the switch
/// that turns its tiles off first and then the prompts, when the switch
/// is there and within reach; the prompts first and the switch for later
/// while the output is live; the prompts alone without a switch.
fn faster(switch: Switch) -> String {
    match switch {
        Switch::Absent => FASTER.to_owned(),
        Switch::Now => format!(
            "To make it faster, first untick \"{LOOK_CLOSER}\" in Settings, then remove \
             prompts you do not need."
        ),
        Switch::Later => format!(
            "To make it faster now, remove prompts you do not need. Once the output is \
             stopped, you can also untick \"{LOOK_CLOSER}\" in Settings."
        ),
    }
}

/// What the operator can do about a detector that does not recover.
const RESTART: &str =
    "If this alarm stays, restart the studio with the Sources button (stop the output first).";

/// Longest technical reason quoted in a sentence, in characters.
const REASON_CHARS: usize = 120;

/// Why a source gets no detection results; see the module docs for the
/// order they are looked for in.
#[derive(Debug, Clone, PartialEq)]
enum Why {
    /// The detector has been preparing for longer than anything prepares.
    Preparing,
    /// The detector's process is down or starting again, and why it was
    /// lost when the host knows.
    Restarting(Option<String>),
    /// A look takes this long (`at_least`: longer than this), more than
    /// its result may be old.
    TooSlow {
        /// The time one look takes.
        per_look: Duration,
        /// The look was still running after `per_look`.
        at_least: bool,
    },
    /// Results come back stale though a look is fast enough (the source
    /// reconnected under them, or they came out of order).
    TooLate,
    /// The detector answers with this error.
    Failing(Option<String>),
    /// The detector gave no answer before the engine gave the request up.
    NotAnswering,
    /// No request has ended since the last applied result, for this long.
    Waiting(Duration),
}

/// Every detector reading of `snap`, source by source, each source's
/// not-delivering cause before its slow one.
pub(super) fn read(snap: &EngineSnapshot) -> Vec<Read> {
    let mut out = Vec::new();
    if !snap.running || snap.queries.is_empty() {
        return out;
    }
    let looking = |s: &&SourceView| s.discovery_enabled;
    // Sources that take turns on one detector process: each waits for the
    // others' passes.
    let turns = if snap.shared_detector {
        let n = snap.sources.iter().filter(looking).filter(|s| s.available);
        u32::try_from(n.count()).unwrap_or(u32::MAX).max(1)
    } else {
        1
    };
    for source in snap.sources.iter().filter(looking) {
        source_readings(snap, source, turns, &mut out);
    }
    out
}

/// The readings of one source that has a detector, which shares it with
/// `turns` sources in all (1 for a detector of its own).
fn source_readings(snap: &EngineSnapshot, source: &SourceView, turns: u32, out: &mut Vec<Read>) {
    let d = &source.discovery;
    let now = snap.media_time;
    let not_delivering = AlarmCause::DetectorNotDelivering(source.id.clone());
    if d.preparing {
        // Preparing begins when the engine starts, at media time zero.
        if now >= PREPARING_AFTER {
            out.push(Read {
                cause: not_delivering,
                reading: Reading::Bad,
                message: sentence(&source.name, &Why::Preparing, Switch::of(snap)),
            });
        }
        return;
    }
    let Some(since) = d.waiting_since else {
        return;
    };
    let limit = wait_limit(d, turns);
    let delivering = if now.saturating_sub(since) >= limit {
        Reading::Bad
    } else if d.last_outcome == Some(PassOutcome::Applied) {
        Reading::Good
    } else {
        Reading::Unsure
    };
    let why = why(d, snap.sidecar.as_ref(), limit);
    out.push(Read {
        cause: not_delivering,
        reading: delivering,
        message: sentence(&source.name, &why, Switch::of(snap)),
    });
    if delivering == Reading::Bad {
        return;
    }
    // Only an applied or stale pass was timed; after a failure or a
    // timeout the latency is an older pass's.
    let timed = matches!(
        d.last_outcome,
        Some(PassOutcome::Applied | PassOutcome::Stale)
    );
    let Some(latency) = d.last_latency.filter(|_| !d.max_result_age.is_zero()) else {
        return;
    };
    let share = latency.as_secs_f64() / d.max_result_age.as_secs_f64();
    let slow = if timed && share >= SLOW_SHARE {
        Reading::Bad
    } else if timed && share <= FAST_SHARE {
        Reading::Good
    } else {
        Reading::Unsure
    };
    out.push(Read {
        cause: AlarmCause::DetectorSlow(source.id.clone()),
        reading: slow,
        message: format!(
            "{}: the detector is slow: {} per look. New people and objects will be found \
             late. {}",
            source.name,
            seconds(latency),
            faster(Switch::of(snap))
        ),
    });
}

/// How long a source may wait for an applied result before its detector
/// is not delivering: [`DETECTOR_AFTER`], or the longest wait a detector
/// that keeps up can leave when that is longer (see the module docs).
fn wait_limit(d: &DiscoveryStats, turns: u32) -> Duration {
    let spaced = d
        .interval
        .saturating_add(d.max_result_age.saturating_mul(turns));
    DETECTOR_AFTER.max(spaced)
}

/// Why a source that has waited `limit` or longer gets no results; see
/// the module docs for the order.
fn why(d: &DiscoveryStats, sidecar: Option<&HostStatus>, limit: Duration) -> Why {
    match sidecar.map(|s| &s.state) {
        Some(HostState::Unavailable { reason, .. }) => {
            let reason = Some(reason.clone()).filter(|r| !r.trim().is_empty());
            return Why::Restarting(reason);
        }
        Some(HostState::Starting) => return Why::Restarting(None),
        Some(HostState::Idle | HostState::Ready | HostState::Stopped) | None => {}
    }
    let max_age = d.max_result_age;
    // A pass the engine timed itself and found too slow.
    let measured = d
        .last_latency
        .filter(|l| l.as_secs_f64() >= max_age.as_secs_f64() * SLOW_SHARE);
    // What the sidecar's host saw of the newest request it sent: it waited
    // longer for the answer than a result may be old. The time is the
    // sidecar's own, from its newest answer (even a late one), when that
    // says so too; else the wait, and the look took longer still.
    let host = sidecar.and_then(|s| {
        let waited = s.last_round_trip.filter(|w| *w > max_age)?;
        let reported = s.last_latency.filter(|l| *l > max_age);
        Some(reported.map_or((waited, true), |l| (l, false)))
    });
    let too_slow = |(per_look, at_least)| Why::TooSlow { per_look, at_least };
    match (d.last_outcome, host) {
        (Some(PassOutcome::Stale), _) => {
            measured.map_or(Why::TooLate, |per_look| too_slow((per_look, false)))
        }
        (Some(PassOutcome::Failed | PassOutcome::TimedOut), Some(host)) => too_slow(host),
        (Some(PassOutcome::Failed), None) => Why::Failing(d.last_error.clone()),
        (Some(PassOutcome::TimedOut), None) => {
            measured.map_or(Why::NotAnswering, |per_look| too_slow((per_look, false)))
        }
        (Some(PassOutcome::Applied) | None, _) => Why::Waiting(limit),
    }
}

/// The operator's sentence for source `name` getting no results because
/// of `why`: what is wrong, what it means on stage, what to do. `switch`
/// says whether the detector's passes also look at tiles, which a
/// detector that is too slow can be told to stop, and when ([`faster`]).
fn sentence(name: &str, why: &Why, switch: Switch) -> String {
    match why {
        Why::Preparing => format!(
            "{name}: the detector is still getting ready after {:.0} minutes, so nobody is \
             found yet. The first start can take a few minutes. {RESTART}",
            PREPARING_AFTER.as_secs_f64() / 60.0
        ),
        Why::Restarting(reason) => format!(
            "{name}: the detector stopped and is starting again, so {EFFECT}. It should be \
             back within a minute. {RESTART}{}",
            quoted(reason.as_deref())
        ),
        Why::TooSlow { per_look, at_least } => format!(
            "{name}: the detector takes {}{} per look, too slow to use its results, so \
             {EFFECT}. {}",
            if *at_least { "more than " } else { "" },
            seconds(*per_look),
            faster(switch)
        ),
        Why::TooLate => format!(
            "{name}: the detector's results come too late to use, so {EFFECT}. {}",
            faster(switch)
        ),
        Why::Failing(error) => format!(
            "{name}: the detector is failing, so {EFFECT}. If it began with a new prompt, \
             remove that prompt. {RESTART}{}",
            quoted(error.as_deref())
        ),
        Why::NotAnswering => {
            format!("{name}: the detector is not answering, so {EFFECT}. {RESTART}")
        }
        Why::Waiting(limit) => format!(
            "{name}: the detector has given no result for over {:.0} s, so {EFFECT}. {RESTART}",
            limit.as_secs_f64()
        ),
    }
}

/// A duration as the operator reads it: "2.4 s".
fn seconds(d: Duration) -> String {
    format!("{:.1} s", d.as_secs_f64())
}

/// A technical reason as the end of a sentence, " Reason: ….", or
/// nothing when there is none.
fn quoted(reason: Option<&str>) -> String {
    match reason.map(brief).filter(|r| !r.is_empty()) {
        Some(reason) => format!(" Reason: {reason}."),
        None => String::new(),
    }
}

/// `text` short enough to quote in a sentence: on one line, each absolute
/// path cut to its last part ([`short_path`]), without a final full stop,
/// and cut to [`REASON_CHARS`] characters with "…" when it is longer.
pub(super) fn brief(text: &str) -> String {
    let words: Vec<String> = text.split_whitespace().map(short_path).collect();
    let line = words.join(" ");
    let line = line.trim_end_matches('.');
    if line.chars().count() <= REASON_CHARS {
        return line.to_owned();
    }
    let mut cut: String = line.chars().take(REASON_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// `word` with the folders of an absolute path in it replaced by "…", so
/// a sentence names the file and not where the operator keeps it:
/// `"/Users/a/models/owl.onnx"` becomes `"…/owl.onnx"`. An absolute path
/// starts the word or follows punctuation (a quote, a bracket, `=`); a
/// relative one, a path with a single folder and a URL are left alone.
pub(super) fn short_path(word: &str) -> String {
    let Some(start) = word.find('/').filter(|_| !word.contains("://")) else {
        return word.to_owned();
    };
    let relative = word[..start]
        .chars()
        .next_back()
        .is_some_and(|c| c.is_alphanumeric() || "._-~".contains(c));
    // The last part keeps whatever closes the word: a quote, a slash.
    let named = word.trim_end_matches(|c: char| !c.is_alphanumeric());
    match named.rfind('/') {
        Some(last) if last > start && !relative => {
            format!("{}…{}", &word[..start], &word[last..])
        }
        _ => word.to_owned(),
    }
}
