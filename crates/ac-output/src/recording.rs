//! The recording's fate, read from ffmpeg's log.
//!
//! # Beside a stream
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
//! # As the only destination
//!
//! There is nothing to go on without: the failure ends the tee (`All tee
//! outputs failed.`) and ffmpeg with it, so the session fails as a whole.
//! The lines ffmpeg ends on then say nothing of the reason (`Error muxing
//! a packet`, or `Nothing was written into output file, because at least
//! one of its streams received no packets.`); it is in an earlier one,
//! either the tee's notice that the file cannot be opened or its header
//! cannot be written, or ffmpeg's own that the muxer refused a packet:
//!
//! ```text
//! [tee @ 0x…] [error] Slave '[f=mp4:…]file:/rec/show.mp4': error writing header: No space left on device
//! [vost#0:0/libx264 @ 0x…] [error] Error submitting a packet to the muxer: No space left on device
//! ```
//!
//! [`fatal`] reads those (worded alike by ffmpeg 6.1 and 7.1) and returns
//! a sentence for the operator. It is only right for an encode whose one
//! destination is the recording: there the muxer is the tee with the
//! recording as its only slave, so every such notice is about the file.
//!
//! The last writes of a recording, as ffmpeg finishes, fail with a notice
//! of their own, which [`fatal`] reads as well:
//!
//! ```text
//! [out#0/tee @ 0x…] [error] Error writing trailer: No space left on device
//! ```
//!
//! Only an ffmpeg that sees that failure says so and exits badly: 9.1
//! does. Beside a stream 9.1 exits well and says it in the tee's line of
//! the section before (`Slave muxer #0 failed: …`), which [`failure`]
//! reads. ffmpeg 6.1 and 7.1 exit well without a word, alone and beside
//! a stream; what they leave is read from the end of the file instead
//! ([`crate::recording_end`]).
//!
//! # What the log cannot say
//!
//! * A disk that stops answering without an error (a drive that hangs):
//!   ffmpeg waits in the write and says nothing. Beside a stream the
//!   recording's fifo takes the program meanwhile, for half a minute (see
//!   [`crate::args`]); after that, and at once in an encode that only
//!   records, ffmpeg as a whole waits, and the engine sees the encoder
//!   fall behind and drop frames.
//! * A file removed or renamed while it is written: the writes go on into
//!   the open file.
//! * With ffmpeg 6.1 and 7.1, that the end of the recording could not be
//!   written (above).
//!
//! Like the stream monitor, this module is pure: a log line in, a reason
//! out. The stderr reader keeps the first reason for the encoder's handle.

use crate::config::redact;
use crate::logline::LogLine;
use crate::stream::failed_slave;

/// The reason given when the tee's line names none.
const NO_REASON: &str = "ffmpeg gave no reason";

/// Why the tee gave up tee slave `slave`, in the operator's words, when
/// `line` is the tee's notice of that; `None` for every other line. A
/// reason this module has words for is given in those. Any other is
/// ffmpeg's own text and is given with the secrets of `url`, the
/// address of the stream beside the recording, hidden: the reason goes
/// to the screen and the log as it is, and only the texts known here
/// are known to hold no key.
pub fn failure(line: &LogLine, slave: usize, url: Option<&str>) -> Option<String> {
    if line.context != Some("tee") || failed_slave(line.message) != Some(slave) {
        return None;
    }
    Some(match tee_reason(line.message) {
        Some(why) => known_reason(why).map_or_else(|| redact(why, url), str::to_owned),
        None => NO_REASON.to_owned(),
    })
}

/// The words between a slave and the reason in the tee's notices that the
/// slave's file cannot be opened, or that its header cannot be written.
const SLAVE_NOTICES: [&str; 2] = ["': error opening:", "': error writing header:"];

/// The words before the reason in ffmpeg's notice that the muxer refused a
/// packet.
const MUXER_NOTICE: &str = "Error submitting a packet to the muxer:";

/// The words before the reason in ffmpeg's notice that the last of its
/// output could not be written, as it finished.
const TRAILER_NOTICE: &str = "Error writing trailer:";

/// Why the recording cannot be written, or its end as ffmpeg finishes, as
/// a sentence in the operator's words, when `line` is ffmpeg's notice of
/// that in an encode whose only destination is the recording (see the
/// module docs); `None` for every other line.
pub fn fatal(line: &LogLine) -> Option<String> {
    let message = line.message;
    let (what, why) = if line.context == Some("tee") && message.starts_with("Slave '") {
        // The slave's own text, with the file's path, comes before the
        // words: the reason is what follows their last occurrence.
        let why = SLAVE_NOTICES
            .iter()
            .filter_map(|words| message.rsplit_once(words))
            .map(|(_, why)| why)
            .min_by_key(|why| why.len())?;
        ("the recording", why)
    } else if let Some(why) = message.strip_prefix(MUXER_NOTICE) {
        ("the recording", why)
    } else {
        (
            "the end of the recording",
            message.strip_prefix(TRAILER_NOTICE)?,
        )
    };
    let why = match why.trim() {
        "" => NO_REASON.to_owned(),
        why => plain_reason(why),
    };
    Some(format!("{what} could not be written: {why}"))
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
    known_reason(why).map_or_else(|| why.trim().to_owned(), str::to_owned)
}

/// The operator's words for an operating-system error text that
/// [`plain_reason`] knows; `None` for any other text.
fn known_reason(why: &str) -> Option<&'static str> {
    Some(match why.trim() {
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
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reason `text`, a whole stderr line, gives for slave 0.
    fn reason(text: &str) -> Option<String> {
        failure(&LogLine::parse(text), 0, None)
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
        assert_eq!(failure(&stream, 1, None).as_deref(), Some("Broken pipe"));
    }

    #[test]
    fn a_reason_in_ffmpegs_own_words_shows_no_key_and_a_known_one_keeps_its_words() {
        let tee = |why: &str, url: &str| {
            let text = format!(
                "[tee @ 0x1] [error] Slave muxer #0 failed: {why}, continuing with 1/2 slaves."
            );
            failure(&LogLine::parse(&text), 0, Some(url)).unwrap()
        };
        // A text this module does not know is ffmpeg's, and may repeat
        // anything: the key is hidden in it wherever it stands.
        assert_eq!(
            tee("cannot serve live/KEYxyz987", "rtmp://host/live/KEYxyz987"),
            "cannot serve live/<redacted>"
        );
        assert_eq!(
            tee("Stale file handle", "rtmp://host/live/handle"),
            "Stale file <redacted>"
        );
        // A text it knows is given in the app's words, whatever the key:
        // one that is a word of the system's text or of the app's own
        // strikes nothing from them.
        for key in ["space", "device", "disk", "full"] {
            let url = format!("rtmp://host/live/{key}");
            assert_eq!(
                tee("No space left on device", &url),
                "the disk is full",
                "{key}"
            );
        }
    }

    /// The sentence `text`, a whole stderr line, gives an encode that only
    /// records.
    fn sentence(text: &str) -> Option<String> {
        fatal(&LogLine::parse(text))
    }

    #[test]
    fn a_recording_alone_names_its_reason_at_every_stage() {
        // As ffmpeg 6.1 logs a header that cannot be written and a write
        // that fails later; a file that cannot be opened and the audio's
        // packet are worded by the same code.
        for (text, why) in [
            (
                "[tee @ 0x5618471df480] [error] Slave '[f=mp4:movflags=+frag_keyframe+empty_moov\
                 +default_base_moof]file:/rec/show.mp4': error writing header: \
                 No space left on device",
                "the disk is full",
            ),
            (
                "[vost#0:0/libx264 @ 0x55f94c64ec40] [error] Error submitting a packet to the \
                 muxer: File too large",
                "the file reached the largest size this disk allows",
            ),
            (
                "[tee @ 0x1] [error] Slave '[f=mp4]file:/gone/show.mp4': error opening: \
                 No such file or directory",
                "the recording's folder is missing",
            ),
            (
                "[aost#0:1/aac @ 0x1] [error] Error submitting a packet to the muxer: \
                 Input/output error",
                "the disk reported a write error",
            ),
            // A reason this does not know is kept, a missing one is said
            // to be missing.
            (
                "[vost#0:0/h264_videotoolbox @ 0x1] [error] Error submitting a packet to the \
                 muxer: Stale file handle",
                "Stale file handle",
            ),
            (
                "[tee @ 0x1] [error] Slave '[f=mp4]file:a.mp4': error opening: ",
                NO_REASON,
            ),
        ] {
            assert_eq!(
                sentence(text),
                Some(format!("the recording could not be written: {why}")),
                "{text}"
            );
        }
    }

    #[test]
    fn a_recording_alone_whose_end_cannot_be_written_says_that() {
        // As ffmpeg 9.1 logs it, after the tee's `All tee outputs failed.`
        for (text, why) in [
            (
                "[out#0/tee @ 0x55d0c1a2b3c0] [error] Error writing trailer: File too large",
                "the file reached the largest size this disk allows",
            ),
            (
                "[out#0/tee @ 0x1] [error] Error writing trailer: No space left on device",
                "the disk is full",
            ),
            (
                "[out#0/tee @ 0x1] [error] Error writing trailer: ",
                NO_REASON,
            ),
        ] {
            assert_eq!(
                sentence(text),
                Some(format!(
                    "the end of the recording could not be written: {why}"
                )),
                "{text}"
            );
        }
        // Words about a trailer elsewhere in a line are no such notice.
        assert_eq!(
            sentence("[out#0/tee @ 0x1] [error] No Error writing trailer: here"),
            None
        );
    }

    #[test]
    fn a_path_worded_like_a_notice_does_not_change_the_reason() {
        assert_eq!(
            sentence(
                "[tee @ 0x1] [error] Slave '[f=mp4]file:/rec/it': error writing header: x/a.mp4': \
                 error opening: Permission denied"
            )
            .as_deref(),
            Some("the recording could not be written: the folder does not allow writing")
        );
        assert_eq!(
            sentence(
                "[tee @ 0x1] [error] Slave '[f=mp4]file:/rec/it': error opening: x/a.mp4': \
                 error writing header: Read-only file system"
            )
            .as_deref(),
            Some("the recording could not be written: the disk is read-only")
        );
    }

    #[test]
    fn what_ffmpeg_says_around_the_reason_is_not_one() {
        // The lines ffmpeg 6.1 and 7.1 end on, the tee's notice of a
        // recording given up beside a stream, and other objects' lines.
        for text in [
            "[tee @ 0x1] [error] All tee outputs failed.",
            "[out#0/tee @ 0x1] [error] Error muxing a packet",
            "[out#0/tee @ 0x1] [error] Could not write header (incorrect codec parameters ?): \
             File too large",
            "[error] Error while filtering: File too large",
            "[out#0/tee @ 0x1] [error] Nothing was written into output file, because at least \
             one of its streams received no packets.",
            "[out#0/tee @ 0x1] [error] Task finished with error code: -28 (No space left on device)",
            "[out#0/tee @ 0x1] [error] Terminating thread with return code -28 (No space left on \
             device)",
            "[tee @ 0x1] [error] Slave muxer #0 failed: No space left on device, continuing \
             with 1/2 slaves.",
            "[fifo @ 0x1] [error] Slave 'x': error opening: Connection refused",
            "[tee @ 0x1] [error] Slave 'x' is fine",
            "[tee @ 0x1] [error] error opening: Permission denied",
            "[vost#0:0/libx264 @ 0x1] [error] Error submitting a packet to the encoder: no",
            "fake ffmpeg failed on purpose",
            "",
        ] {
            assert_eq!(sentence(text), None, "{text}");
        }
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
