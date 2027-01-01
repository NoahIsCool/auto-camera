//! What the ffmpeg at hand can do, found by asking it.
//!
//! The command line of an encode ([`crate::args`]) is one text for every
//! ffmpeg from 6.0 on, and ffmpeg's command line is less steady than its
//! libraries: a release adds an option, and a later one refuses the same
//! option in the place where it used to stand. An option ffmpeg refuses is
//! no warning. ffmpeg ends before it has opened anything, and the show has
//! no output at all. So every part of the command line that some ffmpeg
//! does not take is asked for before the encode starts, and left out where
//! it is not there ([`Abilities`]).
//!
//! # The questions
//!
//! * **Which encoders it was built with** ([`encoder_listing`]): what
//!   `ffmpeg -encoders` prints. The one question without a safe no:
//!   without the list no encoder can be chosen, so an ffmpeg that does
//!   not answer it fails the start, in words, instead of costing a
//!   feature.
//! * **Which H.264 encoder works** ([`encoder_works`]): a three-frame
//!   encode of a test picture. The list of encoders ffmpeg was built with
//!   cannot say, because a hardware encoder is listed on a machine whose
//!   hardware refuses it.
//! * **Mux statistics** (`-stats_mux_pre`, ffmpeg 6.0 and newer), from
//!   which the stream's bitrate is measured ([`mux_stats_supported`]):
//!   whether `ffmpeg -h long` lists the option. It exists or it does not,
//!   and the listing says which.
//! * **Queue lengths before an input** (`-thread_queue_size`,
//!   [`input_queues_supported`]): a one-frame run of a test picture with
//!   the option before its input. The listing cannot say, because it names
//!   the option in every version; what changed is where it may stand. Up
//!   to 6.1 it set the length of the queue between an input's thread and
//!   the rest of ffmpeg. From 7.0 to 9.0 ffmpeg still took it before an
//!   input and did nothing with it: its inputs feed queues of a fixed
//!   length there (eight packets and eight frames; two of each by 9.1).
//!   9.1 keeps the option for outputs and refuses it before an input
//!   ("cannot be applied to input url"). The run asks the one thing that
//!   matters, in the words of the encode's own command line: does this
//!   ffmpeg start with the option there?
//!
//! # No clear yes is a no
//!
//! An ffmpeg that is missing or does not start, a test run or a help
//! listing that hangs (stopped after [`PROBE_TIMEOUT`]), a test run that
//! fails for a reason of its own (a build without the `lavfi` test
//! pictures), a listing that cannot be read: each is a no. (The list of
//! encoders is the exception named above: there is no start without it.)
//! A part left out is a command line every ffmpeg takes, so a wrong no
//! costs the feature (no measured bitrate, ffmpeg's own queue lengths,
//! the software encoder) and never the output. A wrong yes would cost the
//! output, and none of the questions can give one: a yes is ffmpeg having
//! done the thing.
//!
//! The test runs read and write nothing of the show's: their picture is
//! made inside ffmpeg and their output is discarded (`-f null`).
//!
//! Every question is put through [`ac_proc`], which starts ffmpeg while
//! no other program of the app is being started and takes ffmpeg's exit
//! as its end. `Command::output` waited for the end of ffmpeg's pipe
//! instead, with no limit, and on a Mac a program started in the same
//! instant can inherit that pipe. That is most likely what kept an output
//! "starting" once for as long as its session lasted: the session's own
//! `caffeinate` was started in that instant. A question whose ffmpeg does
//! not get its turn to start within ten seconds ([`ac_proc::TURN`]),
//! because the system has not finished the start of another program, is
//! unanswered like one that hangs.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use ac_proc::RunError;

use crate::config::EncoderChoice;

/// Longest a question to ffmpeg may take before it counts as unanswered.
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// The parts of an encode's command line that only some ffmpeg takes; see
/// the module docs. The default has none of them: the command line every
/// ffmpeg takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Abilities {
    /// ffmpeg can write per-packet mux statistics (`-stats_mux_pre`).
    pub mux_stats: bool,
    /// ffmpeg takes a queue length before an input (`-thread_queue_size`).
    pub input_queues: bool,
}

/// True when `ffmpeg` can write per-packet mux statistics
/// (`-stats_mux_pre`, ffmpeg 6.0 and newer), from which the stream's
/// bitrate is measured: its `-h long` listing names the option.
pub fn mux_stats_supported(ffmpeg: &Path) -> bool {
    listing_within(ffmpeg, &["-hide_banner", "-h", "long"], PROBE_TIMEOUT)
        .is_ok_and(|help| lists_option(&help, "-stats_mux_pre"))
}

/// The encoders `ffmpeg` was built with, as `ffmpeg -encoders` lists
/// them, or why there is no list: an ffmpeg that cannot be started, or
/// one that has not answered within [`PROBE_TIMEOUT`]. See the module
/// docs for why this question has no "no".
pub(crate) fn encoder_listing(ffmpeg: &Path) -> Result<String, RunError> {
    listing_within(ffmpeg, &["-hide_banner", "-encoders"], PROBE_TIMEOUT)
}

/// What `ffmpeg args` prints on its standard output, asked for at most
/// `limit` ([`ac_proc::run`]: an ffmpeg that has printed its list and
/// exited has answered, whoever still holds its output open).
fn listing_within(ffmpeg: &Path, args: &[&str], limit: Duration) -> Result<String, RunError> {
    let mut ask = Command::new(ffmpeg);
    ask.args(args);
    Ok(ac_proc::run(&mut ask, limit)?.stdout_text())
}

/// True when an ffmpeg help listing has a line for `option`, such as
/// `-stats_mux_pre      write packets stats before muxing` (ffmpeg 6) or
/// `-stats_mux_pre[:<stream_spec>]  write packets stats before muxing`
/// (7.0 and newer, which append what the option can be specified for).
fn lists_option(help: &str, option: &str) -> bool {
    help.lines()
        .filter_map(|line| line.split_whitespace().next())
        .any(|name| name.split('[').next() == Some(option))
}

/// True when `ffmpeg` starts with `-thread_queue_size` before an input,
/// which ffmpeg 9.1 and newer refuse: a one-frame run of a test picture
/// with the option there succeeds. It takes a few hundredths of a second;
/// see the module docs for why the listing is not asked instead.
pub fn input_queues_supported(ffmpeg: &Path) -> bool {
    let mut probe = Command::new(ffmpeg);
    probe
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-thread_queue_size", "4"])
        .args(["-f", "lavfi", "-i", "color=c=gray:s=16x16:r=1"])
        .args(["-frames:v", "1", "-f", "null", "-"]);
    succeeds(probe)
}

/// True when `ffmpeg` can encode a few frames of a small test picture with
/// `choice`, using the same realtime option as a real session. It takes a
/// fraction of a second; a hung probe is killed after ten seconds.
pub fn encoder_works(ffmpeg: &Path, choice: EncoderChoice) -> bool {
    let mut probe = Command::new(ffmpeg);
    probe
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-f", "lavfi", "-i", "color=c=gray:s=256x144:r=30"])
        .args(["-frames:v", "3", "-c:v", choice.ffmpeg_name()]);
    if choice == EncoderChoice::VideoToolbox {
        probe.args(["-realtime", "1"]);
    }
    probe.args(["-f", "null", "-"]);
    succeeds(probe)
}

/// True when `probe`, a test run of ffmpeg, ends successfully within
/// [`PROBE_TIMEOUT`]; see [`succeeds_within`].
fn succeeds(probe: Command) -> bool {
    succeeds_within(probe, PROBE_TIMEOUT)
}

/// True when `probe` ends successfully within `limit`. It runs with
/// nothing to read and nowhere to write; one that cannot be started has
/// failed, and one that is still running at the limit is killed and
/// reaped ([`ac_proc::status`]), so no test run outlives the question.
fn succeeds_within(mut probe: Command, limit: Duration) -> bool {
    probe
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    ac_proc::status(&mut probe, limit).is_ok_and(|exit| exit.success())
}

#[cfg(test)]
mod tests;
