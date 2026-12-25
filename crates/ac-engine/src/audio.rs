//! Program audio pacing.
//!
//! The encoder timestamps audio by sample count and video by frame count, so
//! the program stays in sync exactly when, after `n` video frames at `fps`,
//! about `n · rate / fps` audio sample frames (the *target*) have been
//! pushed. Program audio follows one configured origin (a source's embedded
//! audio, or an audio input; [`crate::program_audio`]), which is paced by
//! the same clock as the video but arrives in 10 ms blocks with some
//! jitter, may stall, catches up in a burst after a stall, and (a device's
//! own sample clock) may drift. An audio input's drift is resampled away
//! before its blocks get here ([`crate::program_audio`]); drift beyond the
//! correction's limit is absorbed below like any shortfall or surplus.
//!
//! # What decides lip sync
//!
//! Video is always the newest picture (latest-frame mailboxes), so it never
//! runs late. Audio is a stream: every sample frame pushed moves the audio
//! timeline on by one, whatever it holds. Write the *lead* as
//! `L = pushed − target` (silence counts as pushed), the *backlog* `B`
//! for audio the source produced but has not delivered yet, and `D` for
//! what a source on time produced from the tick's due time to the moment
//! its audio was taken (zero on a tick on time; see a late tick, below).
//! Relative to the start of the session, audio then plays late by
//!
//! ```text
//! lag = silence inserted − source audio dropped = L + B − D
//! ```
//!
//! because silence pushes everything after it later and dropping source
//! audio pulls it earlier. Once a burst has been delivered (`B = 0`), on a
//! tick on time, the lag *is* the lead. A pacer that only bounds the lead
//! from above, keeping the oldest audio of a burst, leaves the program late
//! by up to that bound for the rest of the show. This pacer drives the lag
//! back to zero instead:
//!
//! * **Gaps.** When the audio at hand (pushed plus drained this tick) is more
//!   than `slack` short of the target (the source stalled or stopped),
//!   silence fills up to the exact target, *before* this tick's blocks
//!   (the gap is in the past), because ffmpeg interleaves by timestamp and
//!   would otherwise hold the video back. The silence is remembered as
//!   owed (but for the credit it gives back, below).
//! * **Resuming.** The first audio after inserted silence is aligned to the
//!   target: a deficit, however small, is filled, so a source that stopped
//!   and restarted fresh does not play up to `slack` early.
//! * **Recovery.** While silence is owed, audio that would put the lead
//!   more than [`RECOVERY_TOLERANCE`] above zero is late: a stall's
//!   backlog arriving, or the silence a drift corrector put in for audio
//!   lost, which came after the pacer had filled the gap itself
//!   ([`crate::program_audio`]). The debt is repaid from the late audio's
//!   oldest frames, cut to the frame: a block is split where the cut ends,
//!   its PTS moved on by the frames cut. How much is cut depends on how
//!   much came:
//!   * Late audio that covers the debt to within half the slack is the
//!     debt's backlog, and exactly the silence owed is cut: from this
//!     tick's audio and, should that hold less, from the audio of the
//!     ticks after it. The lag is zero again, and the lead is back at the
//!     shortfall the source had before the gap (what its blocks have yet
//!     to deliver, and how far behind the target it started), below the
//!     target. Half the slack tells backlog from jitter: silence is only
//!     inserted for a gap beyond the slack, while that shortfall (about a
//!     block, for a source that was running when the output started) and
//!     the most a fresh source's jitter puts it beyond the target (about a
//!     block too) are well within half of it, the slack being several
//!     blocks long.
//!   * Late audio that falls further short is not yet all of it (a backlog
//!     still arriving) or not backlog at all (a source that restarted
//!     fresh, jitter putting it a block beyond the target): it is cut down
//!     to where the newest audio lands on the target, and the rest stays
//!     owed.
//!
//!   Cutting whole blocks would cut more than is owed, by up to the last
//!   block cut, and the block that brings a drift corrector's silence is
//!   longer than the loss it makes up: the audio would play that much
//!   early for good. The tolerance keeps block jitter from being cut. A
//!   debt that sees no backlog for [`RECOVERY_WINDOW`] is forgiven: the
//!   source restarted fresh, and there is nothing late to cut. A source
//!   that started more than about half the slack behind the target is
//!   aligned to the target by a gap and its recovery, as by a resume: the
//!   cut stops there.
//! * **Bursts.** Otherwise, whole blocks that would put the lead above
//!   `max_lead` are dropped, oldest first, so the newest audio is always
//!   kept and no burst can leave audio more than `max_lead` late. Whole
//!   blocks keep the drops rare for a source that runs fast: one block now
//!   and then, not a few frames on every tick.
//! * **A late tick.** The engine runs each tick at its due time on the
//!   clock or as soon after it as it can, and runs the ticks it fell
//!   behind by back to back (up to its lag limit, beyond which it skips
//!   them; [`crate::schedule::TickSchedule`]). The caller says how far
//!   behind its due time a tick's audio was taken (`behind`; the pacer
//!   reads no clock), and a source on time has made that much more than
//!   the tick's share meanwhile: `D` above, a lead that is the engine's,
//!   not the audio's, and that the ticks it catches up with take back, as
//!   they find hardly any audio. So the burst limit is raised by `D` for
//!   that tick: a stall of the engine drops none of the audio that came on
//!   time (and has nothing to give back), and a burst on a late tick is
//!   left within `max_lead` once the engine has caught up, as on a tick on
//!   time. Gaps, recovery and the credit's room (below) are measured
//!   without `D`.
//! * **Credit.** Not everything that lifts the lead past `max_lead` is
//!   late audio. A drift corrector makes up a step in a device's PTS with
//!   silence, and takes that silence out again a few blocks later when
//!   the step was a glitch of the timestamps ([`crate::program_audio`]):
//!   a step that, with the lead it comes on, is more than `max_lead` puts
//!   the lead over the limit for those blocks, and the blocks dropped
//!   then would leave the program that much early once the silence is
//!   gone. So the frames dropped are kept as *credit*, for
//!   [`RECOVERY_WINDOW`] after the latest drop, and given back as
//!   silence, all of it at once and before the tick's blocks, on the
//!   first tick that brings audio, owes no silence, and has room for it
//!   with the lead within half of `max_lead`: the lead is then where it
//!   was before the step. A real burst's audio keeps the lead near the
//!   limit, so its credit is never given back and is forgotten after the
//!   window; the half of the limit left free keeps the silence given back
//!   from tripping the limit again. A stall of the engine is no burst: it
//!   drops nothing (above), so it leaves no credit, and costs no skip and
//!   no gap. The silence may come in one block with the audio after it,
//!   which the limit then drops whole, silence and all; taking the silence
//!   out again can then leave the pacer more than the slack short, and the
//!   silence that fills that gap gives the credit back first, only the rest
//!   of it owed by late audio (so a real stall within the window after a
//!   burst leaves the burst's audio as late as the burst left it, within
//!   `max_lead`). A lead already beyond half the limit before such a step
//!   keeps the loss.
//! * Blocks in another format than the encoder was opened with are dropped.
//!
//! The slack keeps ordinary block jitter from inserting silence and
//! `max_lead` keeps it from dropping audio; both are several blocks and
//! ticks long. The video frame count must include ticks the engine skipped
//! after falling far behind (the encoder repeats a frame for each), or the
//! target falls behind the source's audio by the skipped time.

use std::time::Duration;

use ac_media::AudioBlock;

/// How long owed silence waits for a stall's backlog (after the last
/// silence or the last cut) before it is forgiven, and audio dropped at the
/// lead limit waits to be given back (after the last drop) before it is
/// forgotten.
pub const RECOVERY_WINDOW: Duration = Duration::from_secs(1);

/// How far ahead of video audio may run, while silence is owed, before the
/// late backlog is cut: more than a block of jitter, well inside what
/// viewers notice as lip-sync error.
pub const RECOVERY_TOLERANCE: Duration = Duration::from_millis(20);

/// One item to push to the encoder.
#[derive(Debug, Clone)]
pub enum PacedAudio {
    /// Push this source block: as it came, or with its start cut to repay
    /// owed silence (its PTS moved on by the frames cut).
    Block(AudioBlock),
    /// Push this many sample frames of silence.
    Silence(u64),
}

/// Counters kept by an [`AudioPacer`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioPacerStats {
    /// Sample frames of source audio pushed.
    pub pushed: u64,
    /// Sample frames of silence pushed: gaps filled, and credit given
    /// back.
    pub silence: u64,
    /// Sample frames of source audio dropped: late backlog cut to repay
    /// silence, and bursts beyond the lead limit.
    pub dropped: u64,
    /// Blocks dropped because their format did not match.
    pub mismatched_blocks: u64,
    /// Audio pushed minus the video's share after the latest tick, in
    /// milliseconds: positive while audio runs ahead (and, on a tick the
    /// engine ran late, by its lateness too).
    pub lead_ms: i64,
}

/// Keeps program audio in step with program video; see the module docs.
#[derive(Debug, Clone)]
pub struct AudioPacer {
    /// Encoder sample rate.
    rate: u32,
    /// Encoder channel count.
    channels: u16,
    /// Video frames per second.
    fps: u32,
    /// Largest deficit tolerated before silence is inserted, in sample frames.
    slack: u64,
    /// Largest lead over video, in sample frames.
    max_lead: u64,
    /// [`RECOVERY_WINDOW`] in sample frames.
    recovery: u64,
    /// [`RECOVERY_TOLERANCE`] in sample frames.
    tolerance: u64,
    /// Silence inserted and not yet repaid by cutting late backlog.
    owed: u64,
    /// Target after which the owed silence is forgiven.
    owed_until: u64,
    /// Owed silence still to be cut from the audio to come, all of which
    /// late audio covering the debt is repaying (at most `owed`).
    repaying: u64,
    /// The latest tick inserted silence and had no audio: the next audio
    /// that arrives resumes the stream.
    starved: bool,
    /// Sample frames dropped beyond the lead limit and not yet given back
    /// as silence.
    credit: u64,
    /// Target after which the credit is forgotten.
    credit_until: u64,
    /// Counters.
    stats: AudioPacerStats,
}

impl AudioPacer {
    /// A pacer for `rate` Hz, `channels`-channel audio under `fps` video.
    pub fn new(rate: u32, channels: u16, fps: u32, slack: Duration, max_lead: Duration) -> Self {
        let frames = |d: Duration| frames_in(rate, d);
        Self {
            rate,
            channels,
            fps: fps.max(1),
            slack: frames(slack),
            max_lead: frames(max_lead),
            recovery: frames(RECOVERY_WINDOW),
            tolerance: frames(RECOVERY_TOLERANCE),
            owed: 0,
            owed_until: 0,
            repaying: 0,
            starved: false,
            credit: 0,
            credit_until: 0,
            stats: AudioPacerStats::default(),
        }
    }

    /// The counters.
    pub fn stats(&self) -> AudioPacerStats {
        self.stats
    }

    /// Sample frames that belong with `video_frames` frames of video.
    pub fn target(&self, video_frames: u64) -> u64 {
        let t = u128::from(video_frames) * u128::from(self.rate) / u128::from(self.fps);
        u64::try_from(t).unwrap_or(u64::MAX)
    }

    /// Plans what to push after `video_frames` frames of video (skipped ticks
    /// included), given the source blocks drained this tick (oldest first),
    /// which were taken `behind` after the tick was due on the engine's
    /// clock (zero for a tick on time; see the module docs).
    pub fn plan(
        &mut self,
        video_frames: u64,
        blocks: Vec<AudioBlock>,
        behind: Duration,
    ) -> Vec<PacedAudio> {
        let target = self.target(video_frames);
        if target > self.owed_until {
            (self.owed, self.repaying) = (0, 0);
        }
        if target > self.credit_until {
            self.credit = 0;
        }
        let mut kept = Vec::with_capacity(blocks.len());
        for block in blocks {
            if block.sample_rate != self.rate || block.channels != self.channels {
                self.stats.mismatched_blocks += 1;
            } else if block.frames() > 0 {
                kept.push(block);
            }
        }
        let mut have = self.stats.pushed + self.stats.silence;
        let mut incoming: u64 = kept.iter().map(|b| b.frames() as u64).sum();
        let resuming = self.starved && incoming > 0;
        let tolerated = if resuming { 0 } else { self.slack };
        let mut out = Vec::with_capacity(kept.len() + 1);
        if have + incoming + tolerated < target {
            // Silence for a gap gives back the credit first: only the rest
            // is owed by late audio.
            let gap = target - have - incoming;
            let given = gap.min(self.credit);
            self.credit -= given;
            self.stats.silence += gap;
            self.owed = self.owed.saturating_add(gap - given);
            self.owed_until = target.saturating_add(self.recovery);
            self.repaying = 0;
            self.starved = incoming == 0;
            out.push(PacedAudio::Silence(gap));
        } else {
            if incoming > 0 {
                self.starved = false;
            }
            // Late audio that covers the debt to within half the slack is
            // its backlog: all of the debt is repaid, from the audio to come
            // too if this tick's holds less. Otherwise the cut stops at the
            // target and the rest stays owed.
            let over = (have + incoming).saturating_sub(target);
            let mut repay = self.repaying;
            if self.owed > 0 && over > self.tolerance {
                if self.owed <= over.saturating_add(self.slack / 2) {
                    self.repaying = self.owed;
                    repay = self.owed;
                } else {
                    repay = repay.max(over);
                }
            }
            let n = repay.min(incoming);
            if n > 0 {
                cut_start(&mut kept, n);
                incoming -= n;
                self.stats.dropped += n;
                self.owed -= n;
                self.repaying = self.repaying.saturating_sub(n);
                self.owed_until = target.saturating_add(self.recovery);
            }
            // Credit given back, all at once, where it leaves the lead
            // within half the limit.
            let room = target.saturating_add(self.max_lead / 2);
            if self.credit > 0
                && self.owed == 0
                && incoming > 0
                && have + incoming + self.credit <= room
            {
                out.push(PacedAudio::Silence(self.credit));
                self.stats.silence += self.credit;
                have += self.credit;
                self.credit = 0;
            }
            // Oldest first: the whole blocks a burst beyond the lead limit
            // drops, and how many sample frames remain after dropping them.
            // The limit is raised by what a source on time delivered while
            // the engine ran late, which the ticks it catches up with take
            // back.
            let limit = target
                .saturating_add(self.max_lead)
                .saturating_add(frames_in(self.rate, behind));
            let mut cut = 0;
            while cut < kept.len() && have + incoming > limit {
                let n = kept[cut].frames() as u64;
                (incoming, cut) = (incoming - n, cut + 1);
                self.stats.dropped += n;
                self.credit = self.credit.saturating_add(n);
                self.credit_until = target.saturating_add(self.recovery);
            }
            kept.drain(..cut);
        }
        for block in kept {
            self.stats.pushed += block.frames() as u64;
            out.push(PacedAudio::Block(block));
        }
        let lead = (self.stats.pushed + self.stats.silence) as i128 - i128::from(target);
        self.stats.lead_ms = i64::try_from(lead * 1000 / i128::from(self.rate.max(1))).unwrap_or(0);
        out
    }
}

/// Sample frames in `d` at `rate` Hz, to the nearest frame (saturating).
fn frames_in(rate: u32, d: Duration) -> u64 {
    (d.as_secs_f64() * f64::from(rate)).round() as u64
}

/// Cuts `n` sample frames (at most what `blocks` hold) from the start of
/// `blocks`, oldest first: whole blocks, then the start of the next one.
fn cut_start(blocks: &mut Vec<AudioBlock>, mut n: u64) {
    let mut whole = 0;
    while whole < blocks.len() && blocks[whole].frames() as u64 <= n {
        n -= blocks[whole].frames() as u64;
        whole += 1;
    }
    blocks.drain(..whole);
    if n > 0
        && let Some(first) = blocks.first_mut()
    {
        *first = without_start(first, n);
    }
}

/// `block` without its first `n` sample frames (fewer than it holds): the
/// same source, sequence number and format, its PTS moved on by the frames
/// cut (rounded down to the nanosecond).
pub(crate) fn without_start(block: &AudioBlock, n: u64) -> AudioBlock {
    let skip = samples_in(block, n);
    let nanos = u128::from(n) * 1_000_000_000 / u128::from(block.sample_rate.max(1));
    let by = Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX));
    AudioBlock {
        pts: block.pts.saturating_add(by),
        samples: block.samples[skip..].into(),
        ..block.clone()
    }
}

/// The first `n` sample frames of `block` (all of it, if it holds no
/// more): the same source, sequence number, format and PTS.
pub(crate) fn only_start(block: &AudioBlock, n: u64) -> AudioBlock {
    AudioBlock {
        samples: block.samples[..samples_in(block, n)].into(),
        ..block.clone()
    }
}

/// The samples the first `n` sample frames of `block` take, at most all
/// it holds.
fn samples_in(block: &AudioBlock, n: u64) -> usize {
    usize::try_from(n)
        .unwrap_or(usize::MAX)
        .saturating_mul(usize::from(block.channels))
        .min(block.samples.len())
}

#[cfg(test)]
mod tests;
