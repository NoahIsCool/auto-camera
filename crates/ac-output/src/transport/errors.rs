//! The error lines of an encode: the newest one, and the ones ffmpeg ended
//! on.
//!
//! # The newest line
//!
//! [`ErrorLog`] keeps the newest error line, and apart from it the newest
//! one that was not the stream's. A reconnection of the stream drops the
//! stream's error, so a stream that recovered shows no error and an older
//! error of something else shows again.
//!
//! # What ffmpeg ended on
//!
//! An ffmpeg that cannot go on rarely says why in its last line. It names
//! the cause first and then what came of it, each line more general than
//! the one before. ffmpeg 9.1, given an option it no longer takes before
//! an input, ends on these three:
//!
//! ```text
//! [error] Option thread_queue_size (...) cannot be applied to input url pipe:0 -- ...
//! [error] Error parsing options for input file pipe:0.
//! [fatal] Error opening input files: Invalid argument
//! ```
//!
//! So the log also keeps *bursts*: the error lines that came within
//! [`BURST`] of a burst's first one. A line later than that begins a new
//! burst and the old one is forgotten, so an error from earlier in a show
//! is never told as part of what ffmpeg wrote minutes later. A burst is
//! read whole when it is short, and else as its first lines, a mark for
//! the lines left out ([`LEFT_OUT`]), and its last line. The first lines
//! are kept before the last ones because the cause stands first.
//!
//! The stream's lines have a burst of their own. A stream that fails ends
//! no ffmpeg (its fifo opens it again; see [`crate::args`]), but while it
//! is down it logs with every attempt, seconds apart, and the lines of an
//! attempt that came just before would stand in front of the cause of an
//! end. So what ffmpeg ended on is its other lines, and the stream's only
//! when there are no others. While ffmpeg runs, [`ErrorLog::burst`] gives
//! the burst that the newest line belongs to.
//!
//! An ffmpeg that is killed, or that crashes, writes nothing as it ends.
//! The newest burst is then from earlier in the show, no reason for the
//! end, or it is the failure of a pipe, which says only that ffmpeg went.
//! So the log is told when ffmpeg was seen to have exited
//! ([`ErrorLog::end`]), and from then on a burst counts only if its newest
//! line came no more than [`EXIT_LAG`] before that, and a pipe's failure
//! never: with nothing left the caller says how ffmpeg ended, which it
//! knows from the exit. One thing does not age: a cause in the operator's
//! words says why the encode cannot go on, however long ffmpeg then takes
//! to end. The newest line stays what it was throughout.
//!
//! # When the lines are all there
//!
//! ffmpeg's exit and the end of its error output are seen by different
//! threads, and the exit can be seen first: what ffmpeg wrote as it ended
//! is then still on its way. The reader of the error output says when it
//! has read it to its end ([`ErrorLog::close`]). Until then what ffmpeg
//! ended on may still grow, and whoever reports the exit waits for that
//! ([`ErrorLog::is_whole`]).
//!
//! # Invariants
//!
//! - A line equal to the one before it in its burst is no new line:
//!   ffmpeg repeats itself, and a cause is recorded again for every error
//!   line after it.
//! - A pipe's failure is a symptom of ffmpeg ending, and ffmpeg's own line
//!   says why. It is recorded only while no error is known, and the first
//!   other line that is not the stream's takes its place in the burst,
//!   whichever thread was first. So a burst that has a pipe's failure has
//!   nothing else.
//! - A cause in the operator's words stands alone: it takes the place of
//!   the lines ffmpeg wrote before it in the burst.
//! - A reconnection forgets the stream's burst, and no other line.
//! - Every line is cut to [`MAX_ERROR_CHARS`], and a burst holds at most
//!   [`BURST_LINES`]: one more drops a line from its middle, never its
//!   first lines or its newest.
//! - Time enters as an argument. The log reads no clock, a reading earlier
//!   than the one it is compared with counts as the same moment, and of
//!   several times given for ffmpeg's exit the earliest counts.

use std::time::{Duration, Instant};

use crate::args::{RTMP_IO_TIMEOUT_SECONDS, RTMP_RECOVERY_WAIT_SECONDS};

/// How long after its first line a burst takes further lines. ffmpeg
/// writes what it ends on within milliseconds, unless closing its outputs
/// holds it up between two lines: a stream whose ingest does not answer
/// is closed only once the attempt under way has timed out
/// ([`RTMP_IO_TIMEOUT_SECONDS`]) and the packets queued behind it are
/// dropped, which ffmpeg does within the wait between two attempts
/// ([`RTMP_RECOVERY_WAIT_SECONDS`]). This is those two and three seconds
/// more.
pub const BURST: Duration =
    Duration::from_secs((RTMP_IO_TIMEOUT_SECONDS + RTMP_RECOVERY_WAIT_SECONDS + 3) as u64);

/// Longest time from a burst's newest line to ffmpeg's exit for the burst
/// to be what ffmpeg ended on: three times [`BURST`], so that an ffmpeg
/// which is held up for as long as a burst allows, and then says nothing
/// more, is still reported with what it said.
pub const EXIT_LAG: Duration = Duration::from_secs(3 * BURST.as_secs());

/// Most lines a burst holds.
pub const BURST_LINES: usize = 16;

/// Lines of a long burst that are given before the mark.
const HEAD: usize = 2;

/// Stands in [`ErrorLog::burst`] for the lines of a long burst that are
/// left out.
pub const LEFT_OUT: &str = "…";

/// Longest error line kept, in characters.
pub const MAX_ERROR_CHARS: usize = 512;

/// What a recorded line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An error line of ffmpeg's that an object of the stream logged.
    Stream,
    /// Any other error line of ffmpeg's, or an error of this crate's own.
    Other,
    /// A pipe to ffmpeg failed: a symptom of ffmpeg ending.
    Pipe,
    /// Why the encode cannot go on, in the operator's words.
    Cause,
}

/// One line of a burst.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    /// The line, cut to [`MAX_ERROR_CHARS`].
    text: String,
    /// What it is.
    kind: Kind,
}

/// Error lines that came in one go; see the module docs.
#[derive(Debug, Default)]
struct Burst {
    /// When the burst began; `None` while it is empty.
    began: Option<Instant>,
    /// When its newest line came, a repeated one included; `None` while
    /// it is empty.
    last: Option<Instant>,
    /// Its lines, oldest first.
    lines: Vec<Line>,
}

impl Burst {
    /// Takes `line`, read at `at`: as one more line of this burst, or as
    /// the first of a new one when it comes later than [`BURST`] after
    /// the burst's first or is a cause in the operator's words.
    fn take(&mut self, line: Line, at: Instant) {
        if line.kind != Kind::Pipe {
            // ffmpeg's own line takes the place of a symptom.
            self.lines.retain(|l| l.kind != Kind::Pipe);
        }
        let late = self
            .began
            .is_none_or(|began| at.saturating_duration_since(began) > BURST);
        if late || line.kind == Kind::Cause || self.lines.is_empty() {
            self.lines.clear();
            self.began = Some(at);
        }
        self.last = Some(at);
        if self.lines.last().is_some_and(|l| l.text == line.text) {
            return;
        }
        if self.lines.len() >= BURST_LINES {
            self.lines.remove(HEAD);
        }
        self.lines.push(line);
    }

    /// The burst as it is to be read, oldest line first: every line of a
    /// burst of three or fewer, and of a longer one the first two,
    /// [`LEFT_OUT`] and the last.
    fn read(&self) -> Vec<String> {
        let text = |line: &Line| line.text.clone();
        if self.lines.len() <= HEAD + 1 {
            return self.lines.iter().map(text).collect();
        }
        let mut read: Vec<String> = self.lines[..HEAD].iter().map(text).collect();
        read.push(LEFT_OUT.to_owned());
        read.extend(self.lines.last().map(text));
        read
    }

    /// What the burst tells of an ffmpeg that was seen gone at `ended`:
    /// nothing when it is a pipe's failure, and nothing when its newest
    /// line came more than [`EXIT_LAG`] before that, unless it is a cause
    /// in the operator's words.
    fn ended_on(&self, ended: Instant) -> Vec<String> {
        let has = |kind| self.lines.iter().any(|line| line.kind == kind);
        let old = self
            .last
            .is_some_and(|last| ended.saturating_duration_since(last) > EXIT_LAG);
        if has(Kind::Pipe) || (old && !has(Kind::Cause)) {
            return Vec::new();
        }
        self.read()
    }
}

/// The newest error lines; see the module docs.
#[derive(Debug, Default)]
pub struct ErrorLog {
    /// The newest error line.
    newest: Option<String>,
    /// `newest` was the stream's.
    newest_is_stream: bool,
    /// The newest error line that was not the stream's.
    other: Option<String>,
    /// The newest burst of the lines that were not the stream's.
    own: Burst,
    /// The newest burst of the stream's lines.
    stream: Burst,
    /// When ffmpeg was seen to have exited; `None` while it runs.
    ended: Option<Instant>,
    /// ffmpeg's error output was read to its end.
    whole: bool,
    /// A cause in the operator's words was recorded. Never unset: a line
    /// that takes its place in what is read does not undo what it said.
    caused: bool,
}

impl ErrorLog {
    /// Records `msg`, read at `at`, as the newest error. A pipe's failure
    /// is recorded only while no error is known.
    pub fn record(&mut self, msg: &str, kind: Kind, at: Instant) {
        if kind == Kind::Pipe && self.newest.is_some() {
            return;
        }
        let text: String = msg.chars().take(MAX_ERROR_CHARS).collect();
        self.caused |= kind == Kind::Cause;
        let stream = kind == Kind::Stream;
        if !stream {
            self.other = Some(text.clone());
        }
        self.newest = Some(text.clone());
        self.newest_is_stream = stream;
        let burst = if stream {
            &mut self.stream
        } else {
            &mut self.own
        };
        burst.take(Line { text, kind }, at);
    }

    /// The stream reconnected: its error is dropped if it was the newest,
    /// so that the newest other error (if any) shows again, and its burst
    /// is forgotten.
    pub fn clear_stream(&mut self) {
        if self.newest_is_stream {
            self.newest = self.other.clone();
            self.newest_is_stream = false;
        }
        self.stream = Burst::default();
    }

    /// ffmpeg was seen at `at` to have exited. Of several such times the
    /// earliest counts: each is from the exit or later.
    pub fn end(&mut self, at: Instant) {
        self.ended = Some(self.ended.map_or(at, |ended| ended.min(at)));
    }

    /// ffmpeg's error output was read to its end at `at`: ffmpeg has
    /// exited ([`ErrorLog::end`]), and no line of its own can follow.
    pub fn close(&mut self, at: Instant) {
        self.end(at);
        self.whole = true;
    }

    /// True once ffmpeg's error output was read to its end
    /// ([`ErrorLog::close`]): what ffmpeg ended on is then all there.
    pub fn is_whole(&self) -> bool {
        self.whole
    }

    /// True once a cause in the operator's words was recorded
    /// ([`Kind::Cause`]), whatever was recorded after it.
    pub fn has_cause(&self) -> bool {
        self.caused
    }

    /// True once the log was told of ffmpeg's exit, for the tests of who
    /// tells it.
    #[cfg(test)]
    pub fn has_ended(&self) -> bool {
        self.ended.is_some()
    }

    /// The newest error line.
    pub fn newest(&self) -> Option<String> {
        self.newest.clone()
    }

    /// While ffmpeg runs, the burst that the newest line belongs to, as
    /// it is to be read: oldest line first, every line of a burst of
    /// three or fewer, and of a longer one the first two, [`LEFT_OUT`]
    /// and the last. Empty when no line is known and when a reconnection
    /// left none.
    ///
    /// Once ffmpeg has exited, what it ended on: the newest burst of the
    /// lines that were not the stream's, or the stream's when that one
    /// has nothing to tell. A burst has nothing to tell when its newest
    /// line came more than [`EXIT_LAG`] before the exit (unless it is a
    /// cause in the operator's words) and when it is a pipe's failure.
    pub fn burst(&self) -> Vec<String> {
        let Some(ended) = self.ended else {
            let newest = if self.newest_is_stream {
                &self.stream
            } else {
                &self.own
            };
            return newest.read();
        };
        let own = self.own.ended_on(ended);
        if own.is_empty() {
            self.stream.ended_on(ended)
        } else {
            own
        }
    }
}

#[cfg(test)]
mod tests;
