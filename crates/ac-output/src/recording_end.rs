//! Whether a recording is whole: what its file says once ffmpeg is gone.
//!
//! # Theory
//!
//! A recording is a fragmented MP4 ([`crate::args`]): a header, then one
//! fragment after another (a `moof` box and its `mdat`), each written to
//! the drive as it is finished, so that the file plays up to its last
//! whole fragment whatever becomes of ffmpeg. An ffmpeg that ends a
//! recording by itself writes the fragment it was at and then, last of
//! all and in one piece, an index of the fragments: an `mfra` box (movie
//! fragment random access), whose last 16 bytes are an `mfro` box that
//! gives the length of the whole `mfra`, so that a player finds the index
//! from the end of the file (ISO/IEC 14496-12, 8.8.9 to 8.8.11):
//!
//! ```text
//! ftyp moov  moof mdat  moof mdat  …  mfra[ tfra …  mfro[ 16, "mfro", 0, length of mfra ] ]
//! ```
//!
//! The end of the file therefore says how the recording ended
//! ([`RecordingEnd`]). One that ends with that index was written to its
//! end: nothing ffmpeg was given is missing from it. One that has content
//! but not the index was cut off: ffmpeg was killed, or died, before it
//! had written the end, or could not write it, and the file holds the
//! show up to its last whole fragment. What is missing is the fragment
//! ffmpeg was at (a keyframe interval at most) and whatever it had not
//! written yet: little as a rule, and beside a stream as much as the
//! recording's queue held for a drive that was slow ([`crate::args`]).
//! A file that is still as empty as it was reserved
//! ([`crate::record_path`]) holds nothing.
//!
//! [`ProgramEncoder::finish`](crate::ProgramEncoder::finish) asks this of
//! every recording once its ffmpeg is gone, whether it exited well, exited
//! badly or had to be killed, because how ffmpeg went does not say it, in
//! either direction:
//!
//! * ffmpeg closes the recording before the stream ([`crate::args`]), so
//!   an ffmpeg that hung while it closed its stream and had to be killed
//!   has left a whole recording, and whoever tells the operator can say
//!   so instead of leaving them to fear for the one copy of their show.
//! * An ffmpeg whose last writes to the recording failed (a disk that
//!   filled during the last fragment) exits well and logs nothing. Its
//!   MP4 muxer answers the trailer of a fragmented file with the size of
//!   the index it wrote, and ffmpeg looks at the error of the writes only
//!   where a muxer answers zero (`mov_write_trailer` and
//!   `av_write_trailer`, read in ffmpeg 6.1 and 7.1); the tee and fifo
//!   muxers around it do not look when they close the file either. The
//!   file is then the only witness.
//!
//! The file is not asked about a recording ffmpeg gave up during the
//! encode, beside a stream that went on ([`crate::recording`]). That one
//! ends where its failure left it, and ffmpeg may even have closed it
//! with an index: its end is [`RecordingEnd::GivenUp`], with ffmpeg's
//! reason, whatever its last bytes are. Only whether it holds anything
//! is still asked. A recording given up before its first byte (a disk
//! that was full when the show began) is the empty file that took its
//! name, and that is removed like any other: its end is
//! [`RecordingEnd::NeverBegun`], so that nobody is sent to look for a
//! file that is no longer there. For the same reason a finish
//! does not call a recording complete that ffmpeg, in an encode which
//! only records, said it could not write: that one is
//! [`RecordingEnd::Cut`] at the failure, index or not.
//!
//! What the end of a file cannot say is whether the bytes before it
//! reached the disk. On a drive that reports a failed write only when
//! the file is closed (some network shares), a recording can end with
//! its index and still have lost data: neither ffmpeg nor this check
//! waits for the drive to confirm.
//!
//! The index is looked for strictly: the last 16 bytes must be an `mfro`
//! box, and the length it gives must lead back to the header of an `mfra`
//! box of exactly that length. Media data that happened to end with the
//! bytes of an `mfro` header would still have to give a length that leads
//! to such a header.
//!
//! # A drive that does not answer
//!
//! Reading the end of the file is a call to the drive, and nothing can end
//! such a call early (the private `transport` module has the same trouble
//! with the file's size). An ffmpeg that had to be killed is the very case
//! in which the drive may be the reason, so [`end_within`] asks on a
//! thread of its own and waits for the answer only so long. A check that
//! has not answered by then reads [`RecordingEnd::Unknown`]; its thread
//! holds nothing but the path and ends by itself when the drive answers,
//! or with the process.
//!
//! A finish has one more call to make to that drive: a recording that is
//! still the empty file which took its name is removed
//! ([`crate::record_path::discard_if_empty`]). [`settle_within`] makes
//! both calls on the one thread and within the one limit, so that a
//! finish asks the drive once and is never held by it for longer.
//!
//! # Invariants
//!
//! * [`RecordingEnd::Complete`] is said only of a file whose end is the
//!   index described above. Whatever cannot be read, or does not fit,
//!   reads [`RecordingEnd::Cut`] or [`RecordingEnd::Unknown`]: a doubt
//!   sends the operator to look at the file, never away from it.
//! * Nothing here writes to a recording or renames it, and only
//!   [`settle_within`] removes one: a file without a byte.
//! * [`end_within`] and [`settle_within`] return once the drive has
//!   answered or the limit has passed, whichever comes first. The call
//!   they left behind does nothing more than they would have done.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

use crate::record_path::{discard_if_empty, os_text};
use crate::recording::plain_reason;

/// Bytes of a box's header: its length and its four-letter type.
const BOX_HEADER: u64 = 8;

/// Bytes of an `mfro` box: a header, version and flags, and the length of
/// the `mfra` box it ends.
const MFRO_LEN: u64 = 16;

/// How long a finish waits to learn how the recording ends
/// ([`end_within`]). On a drive that answers the check is two reads of a
/// few bytes, so the limit is only ever reached by a drive that hangs; it
/// is then what the hang adds to that finish, once.
pub const END_CHECK_LIMIT: Duration = Duration::from_secs(1);

/// How a recording's file ends; see the module docs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingEnd {
    /// The file ends with the index ffmpeg writes last: the recording was
    /// written to its end.
    Complete,
    /// The file has content but does not end with that index: ffmpeg was
    /// ended before it had finished the recording, or could not write its
    /// end. The file holds the show up to its last whole fragment. A
    /// finish says this also of a recording that ffmpeg said it could
    /// not write, whatever its file ends with.
    Cut,
    /// The file is empty: nothing was recorded.
    Empty,
    /// ffmpeg gave the recording up during the encode and went on with
    /// the stream: why, in the operator's words
    /// ([`crate::recording::failure`]). The file holds the show up to
    /// then. The file itself is not read for this.
    GivenUp(String),
    /// ffmpeg gave the recording up before a byte of it was on the drive,
    /// and went on with the stream: why, in the operator's words. Nothing
    /// was recorded, and the empty file that had taken the name is
    /// removed, so there is no file to look at.
    NeverBegun(String),
    /// The file could not be read: why, in the operator's words.
    Unknown(String),
}

impl RecordingEnd {
    /// What this end means for the operator, as a clause that can follow
    /// the news that ffmpeg had to be killed.
    pub fn in_words(&self) -> String {
        match self {
            Self::Complete => "the recording is complete".to_owned(),
            Self::Cut => "the end of the recording may be missing".to_owned(),
            Self::Empty => "nothing was recorded".to_owned(),
            Self::GivenUp(why) => format!("the recording had already stopped ({why})"),
            Self::NeverBegun(why) => format!("nothing was recorded ({why})"),
            Self::Unknown(why) => format!(
                "the recording could not be checked ({why}): play its end to see whether it is \
                 all there"
            ),
        }
    }
}

/// The big-endian number in the first four of `bytes`.
fn be32(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .take(4)
        .fold(0, |n, &byte| (n << 8) | u64::from(byte))
}

/// How the recording in `file` ends: [`RecordingEnd::Complete`] only when
/// its last bytes are the fragment index (see the module docs),
/// [`RecordingEnd::Empty`] for no bytes at all and [`RecordingEnd::Cut`]
/// for anything else. Fails when the file cannot be read.
pub fn end_in<F: Read + Seek>(file: &mut F) -> io::Result<RecordingEnd> {
    let len = file.seek(SeekFrom::End(0))?;
    if len == 0 {
        return Ok(RecordingEnd::Empty);
    }
    // The smallest index is an `mfra` that holds its `mfro` and nothing
    // else.
    if len < BOX_HEADER + MFRO_LEN {
        return Ok(RecordingEnd::Cut);
    }
    let mut mfro = [0; MFRO_LEN as usize];
    file.seek(SeekFrom::Start(len - MFRO_LEN))?;
    file.read_exact(&mut mfro)?;
    if be32(&mfro) != MFRO_LEN || &mfro[4..8] != b"mfro" {
        return Ok(RecordingEnd::Cut);
    }
    let index = be32(&mfro[12..]);
    if index < BOX_HEADER + MFRO_LEN || index > len {
        return Ok(RecordingEnd::Cut);
    }
    let mut header = [0; BOX_HEADER as usize];
    file.seek(SeekFrom::Start(len - index))?;
    file.read_exact(&mut header)?;
    Ok(if be32(&header) == index && &header[4..] == b"mfra" {
        RecordingEnd::Complete
    } else {
        RecordingEnd::Cut
    })
}

/// How the recording at `path` ends ([`end_in`]); what cannot be opened
/// or read, or is not a file, is [`RecordingEnd::Unknown`], with the
/// reason. The call takes as long as the drive does to answer.
pub fn end_of(path: &Path) -> RecordingEnd {
    let read = File::open(path).and_then(|mut file| {
        // A folder can be opened too, and what it answers to the reads
        // below differs from one file system to the next.
        if !file.metadata()?.is_file() {
            return Ok(RecordingEnd::Unknown("it is not a file".to_owned()));
        }
        end_in(&mut file)
    });
    read.unwrap_or_else(|e| RecordingEnd::Unknown(read_reason(&e)))
}

/// Why a recording could not be read, in the operator's words: the
/// operating system's text put plainly where it is one of those a read
/// meets, and as [`plain_reason`] has it otherwise (a drive that is gone).
fn read_reason(error: &io::Error) -> String {
    match os_text(error).as_str() {
        "No such file or directory" => "the file or its drive is no longer there".to_owned(),
        "Input/output error" => "the disk reported a read error".to_owned(),
        "Permission denied" | "Operation not permitted" => {
            "the system does not let the app read the file".to_owned()
        }
        other => plain_reason(other),
    }
}

/// [`end_of`] `path`, waited for at most `limit`: a drive that has not
/// answered by then leaves the end [`RecordingEnd::Unknown`] (see the
/// module docs).
pub fn end_within(path: &Path, limit: Duration) -> RecordingEnd {
    let path = path.to_path_buf();
    answer_within(limit, move || end_of(&path))
}

/// What a finish asks of the drive of the recording at `path` once
/// ffmpeg is gone, all of it waited for at most `limit`: how the
/// recording ended, and the removal of a file that is still empty
/// ([`discard_if_empty`]). A recording ffmpeg gave up (`given_up`, its
/// reason) ends there and is not read ([`RecordingEnd::GivenUp`]),
/// unless it is still the empty file, which is removed
/// ([`RecordingEnd::NeverBegun`]); any other is read ([`end_of`]), and
/// is [`RecordingEnd::Unknown`] when the drive has not answered by
/// `limit`. Nobody waits for a drive that answers later; a file it then
/// shows to be empty is still removed, also one that was given up and
/// reads [`RecordingEnd::GivenUp`] because nobody knew it was empty.
pub fn settle_within(path: &Path, given_up: Option<String>, limit: Duration) -> RecordingEnd {
    let path = path.to_path_buf();
    match given_up {
        // Only its name can still be given back.
        Some(why) => given_up_end(why, within(limit, move || discard_if_empty(&path))),
        None => answer_within(limit, move || {
            let end = end_of(&path);
            if end == RecordingEnd::Empty {
                discard_if_empty(&path);
            }
            end
        }),
    }
}

/// How a recording ended that ffmpeg gave up for the reason `why`, from
/// what its drive answered when asked to give back a file that is still
/// empty (`emptied`: whether it was one). Only the answer that the file
/// held nothing makes it a recording that never began. A drive that did
/// not answer leaves the recording given up: whether its file holds
/// anything nobody knows, and the operator is not told that there is
/// nothing to look for.
fn given_up_end(why: String, emptied: Result<bool, NoAnswer>) -> RecordingEnd {
    match emptied {
        Ok(true) => RecordingEnd::NeverBegun(why),
        Ok(false) | Err(_) => RecordingEnd::GivenUp(why),
    }
}

/// Why [`within`] has no answer.
#[derive(Debug)]
enum NoAnswer {
    /// The thread could not be started: the system's reason.
    NotStarted(io::Error),
    /// The limit passed first.
    Late,
    /// The thread ended without an answer: the call panicked.
    Died,
}

/// Runs `call` on a thread of its own and returns its answer, unless it
/// has not answered within `limit`. The thread is not waited for beyond
/// that: it ends when `call` returns.
fn within<T: Send + 'static>(
    limit: Duration,
    call: impl FnOnce() -> T + Send + 'static,
) -> Result<T, NoAnswer> {
    let (answer, answers) = sync_channel(1);
    std::thread::Builder::new()
        .name("ac-output-recording-end".into())
        .spawn(move || {
            // The receiver may be gone: nobody waits any more.
            let _ = answer.send(call());
        })
        .map_err(NoAnswer::NotStarted)?;
    answers.recv_timeout(limit).map_err(|e| match e {
        RecvTimeoutError::Timeout => NoAnswer::Late,
        RecvTimeoutError::Disconnected => NoAnswer::Died,
    })
}

/// The answer of `check`, or [`RecordingEnd::Unknown`] with the reason
/// when it has not answered within `limit` ([`within`]).
fn answer_within(
    limit: Duration,
    check: impl FnOnce() -> RecordingEnd + Send + 'static,
) -> RecordingEnd {
    within(limit, check).unwrap_or_else(|none| {
        RecordingEnd::Unknown(match none {
            NoAnswer::NotStarted(e) => format!("the check could not be started: {e}"),
            NoAnswer::Late => format!("its drive did not answer within {} s", limit.as_secs_f32()),
            NoAnswer::Died => "the check itself failed".to_owned(),
        })
    })
}

#[cfg(test)]
mod tests;
