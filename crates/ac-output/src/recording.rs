//! The recording's fate, read from ffmpeg's log.
//!
//! # What ffmpeg says
//!
//! The MP4 slave of the tee has no connection to lose and nothing to
//! retry: it writes to a file until a write fails. With a stream beside it
//! the tee then gives the recording up for the rest of the encode and goes
//! on with the stream (see [`crate::args`]), and says so in one line:
//!
//! ```text
//! [tee @ 0x…] [error] Slave muxer #0 failed: No space left on device, continuing with 1/2 slaves.
//! ```
//!
//! [`failure`] reads that line for the recording's slave and returns the
//! reason in the operator's words ([`plain_reason`]). The line comes when
//! the file cannot be opened, when its header cannot be written, and in
//! the middle of a recording at the first write that fails: ffmpeg's file
//! protocol writes in 256 KiB pieces, so that is within a second of the
//! disk filling up at a program's bitrate.
//!
//! # What it cannot say
//!
//! * A recording that is the only destination: its failure ends the tee
//!   (`All tee outputs failed.`) and ffmpeg with it, so the session fails
//!   as a whole and there is nothing to go on without.
//! * A disk that stops answering without an error (a drive that hangs):
//!   ffmpeg waits in the write, and the engine sees the encoder fall
//!   behind and drop frames instead.
//! * A file removed or renamed while it is written: the writes go on into
//!   the open file.
//!
//! Like the stream monitor, this module is pure: a log line in, a reason
//! out. The stderr reader keeps the first reason for the encoder's handle.

use crate::logline::LogLine;
use crate::stream::failed_slave;

/// The reason given when the tee's line names none.
const NO_REASON: &str = "ffmpeg gave no reason";

/// Why the tee gave up tee slave `slave`, in the operator's words, when
/// `line` is the tee's notice of that; `None` for every other line.
pub fn failure(line: &LogLine, slave: usize) -> Option<String> {
    if line.context != Some("tee") || failed_slave(line.message) != Some(slave) {
        return None;
    }
    Some(match tee_reason(line.message) {
        Some(why) => plain_reason(why),
        None => NO_REASON.to_owned(),
    })
}

/// The `<why>` of `Slave muxer #<k> failed: <why>, continuing with …`.
fn tee_reason(message: &str) -> Option<&str> {
    let (_, rest) = message.split_once(" failed: ")?;
    let why = match rest.rsplit_once(", continuing with") {
        Some((why, _)) => why,
        None => rest,
    };
    Some(why.trim()).filter(|w| !w.is_empty())
}

/// An operating-system error text, as ffmpeg prints it on macOS or Linux,
/// in words for someone who runs a show: the disk is full rather than `No
/// space left on device`. A text this does not know is kept as it is.
pub fn plain_reason(why: &str) -> String {
    let plain = match why.trim() {
        "No space left on device" => "the disk is full",
        "Disk quota exceeded" | "Disc quota exceeded" => "the disk quota is used up",
        "File too large" => "the file reached the largest size this disk allows",
        "Input/output error" => "the disk reported a write error",
        "Device not configured" | "No such device or address" | "No such device" => {
            "the drive is no longer connected"
        }
        "Read-only file system" => "the disk is read-only",
        "Permission denied" | "Operation not permitted" => "the folder does not allow writing",
        "No such file or directory" => "the recording's folder is missing",
        other => other,
    };
    plain.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reason `text`, a whole stderr line, gives for slave 0.
    fn reason(text: &str) -> Option<String> {
        failure(&LogLine::parse(text), 0)
    }

    #[test]
    fn the_tees_notice_gives_the_reason_in_plain_words() {
        // As ffmpeg 6.1 logs a full disk, a file at the size limit and a
        // folder that is gone when the file is opened.
        assert_eq!(
            reason(
                "[tee @ 0x5606302e1ac0] [error] Slave muxer #0 failed: \
                 No space left on device, continuing with 1/2 slaves."
            )
            .as_deref(),
            Some("the disk is full")
        );
        assert_eq!(
            reason(
                "[tee @ 0x5606302e1ac0] [error] Slave muxer #0 failed: \
                 File too large, continuing with 1/2 slaves."
            )
            .as_deref(),
            Some("the file reached the largest size this disk allows")
        );
        assert_eq!(
            reason(
                "[tee @ 0x5635d4a99ac0] [error] Slave muxer #0 failed: \
                 No such file or directory, continuing with 1/2 slaves."
            )
            .as_deref(),
            Some("the recording's folder is missing")
        );
    }

    #[test]
    fn an_unknown_reason_is_kept_and_a_missing_one_is_said_to_be_missing() {
        assert_eq!(
            reason("[tee @ 0x1] [error] Slave muxer #0 failed: Stale file handle, continuing with 1/2 slaves.")
                .as_deref(),
            Some("Stale file handle")
        );
        // A reason with a comma of its own keeps it.
        assert_eq!(
            reason("[tee @ 0x1] [error] Slave muxer #0 failed: odd, very odd, continuing with 1/2 slaves.")
                .as_deref(),
            Some("odd, very odd")
        );
        // Another wording after the colon is the reason as a whole.
        assert_eq!(
            reason("[tee @ 0x1] [error] Slave muxer #0 failed: Input/output error").as_deref(),
            Some("the disk reported a write error")
        );
        // The abort form names no reason.
        assert_eq!(
            reason("[tee @ 0x1] [error] Slave muxer #0 failed, aborting.").as_deref(),
            Some(NO_REASON)
        );
        assert_eq!(
            reason("[tee @ 0x1] [error] Slave muxer #0 failed: , continuing with 1/2 slaves.")
                .as_deref(),
            Some(NO_REASON)
        );
    }

    #[test]
    fn only_the_recordings_slave_and_only_the_tee_count() {
        // The stream's slave, another object, another message.
        for text in [
            "[tee @ 0x1] [error] Slave muxer #1 failed: Broken pipe, continuing with 1/2 slaves.",
            "[tee @ 0x1] [error] Slave muxer #10 failed: Broken pipe, continuing with 1/2 slaves.",
            "[fifo @ 0x1] [error] Slave muxer #0 failed: Broken pipe, continuing with 1/2 slaves.",
            "Slave muxer #0 failed: Broken pipe, continuing with 1/2 slaves.",
            "[tee @ 0x1] [error] All tee outputs failed.",
            "[tee @ 0x1] [error] Slave muxer #0 is fine",
            "[tee @ 0x1] [error] Slave '[f=mp4]file:/rec/a.mp4': error writing header: No space left on device",
            "",
        ] {
            assert_eq!(reason(text), None, "{text}");
        }
        let stream = LogLine::parse(
            "[tee @ 0x1] [error] Slave muxer #1 failed: Broken pipe, continuing with 1/2 slaves.",
        );
        assert_eq!(failure(&stream, 1).as_deref(), Some("Broken pipe"));
    }

    #[test]
    fn operating_system_errors_read_the_same_on_macos_and_linux() {
        for (os, plain) in [
            ("Disk quota exceeded", "the disk quota is used up"),
            ("Disc quota exceeded", "the disk quota is used up"),
            ("Device not configured", "the drive is no longer connected"),
            (
                "No such device or address",
                "the drive is no longer connected",
            ),
            ("No such device", "the drive is no longer connected"),
            ("Read-only file system", "the disk is read-only"),
            ("Permission denied", "the folder does not allow writing"),
            (
                "Operation not permitted",
                "the folder does not allow writing",
            ),
            ("  No space left on device ", "the disk is full"),
        ] {
            assert_eq!(plain_reason(os), plain, "{os}");
        }
        assert_eq!(plain_reason("Something new"), "Something new");
        assert_eq!(plain_reason(""), "");
    }
}
