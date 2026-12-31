//! The end of a recording, read from bytes made by hand: the index in its
//! smallest and in a lifelike form, every way a file can fall short of it,
//! a file longer than four gigabytes, files that cannot be read, a check
//! that does not answer, and what a finish does with an empty file. What
//! a real ffmpeg leaves behind is checked in the crate's `recording`
//! integration tests.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Instant;

use super::*;

/// The limit given to a check whose answer a test goes on to read: far
/// more than a busy machine takes to start the thread that looks. What
/// the limit itself does has its own tests, with a check that does not
/// answer.
const PATIENT: Duration = Duration::from_secs(30);

/// A box: its length, its type and `body`.
fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let len = u32::try_from(BOX_HEADER as usize + body.len()).unwrap();
    let mut bytes = len.to_be_bytes().to_vec();
    bytes.extend_from_slice(kind);
    bytes.extend_from_slice(body);
    bytes
}

/// The fragment index ffmpeg ends a recording with: an `mfra` box that
/// holds `entries` (its `tfra` boxes) and ends with its `mfro`.
fn index(entries: &[u8]) -> Vec<u8> {
    let len = u32::try_from(BOX_HEADER as usize + entries.len() + MFRO_LEN as usize).unwrap();
    let mut body = entries.to_vec();
    body.extend_from_slice(&16u32.to_be_bytes());
    body.extend_from_slice(b"mfro");
    body.extend_from_slice(&[0; 4]);
    body.extend_from_slice(&len.to_be_bytes());
    boxed(b"mfra", &body)
}

/// A recording's bytes before its index: a header and two fragments.
fn show() -> Vec<u8> {
    let mut bytes = boxed(b"ftyp", b"isom\0\0\x02\0isomiso6mp41");
    bytes.extend(boxed(b"moov", &[7; 90]));
    for fragment in 0..2u8 {
        bytes.extend(boxed(b"moof", &[fragment; 40]));
        bytes.extend(boxed(b"mdat", &[0xA5; 300]));
    }
    bytes
}

/// A whole recording: [`show`] and an index of one track's two entries.
fn whole() -> Vec<u8> {
    let mut bytes = show();
    bytes.extend(index(&boxed(b"tfra", &[3; 35])));
    bytes
}

/// How a file of `bytes` ends.
fn end(bytes: &[u8]) -> RecordingEnd {
    end_in(&mut Cursor::new(bytes)).unwrap()
}

/// `bytes` with the byte `back` places from the end replaced by `with`.
fn patched(mut bytes: Vec<u8>, back: usize, with: u8) -> Vec<u8> {
    let at = bytes.len() - back;
    bytes[at] = with;
    bytes
}

/// A fresh, empty folder for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// The folder for the test called `name`.
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ac-output-recording-end-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The path of a file `name` in the folder, holding `bytes`.
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    /// Removes the folder and everything in it.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A file of `len` bytes of which only the last are kept, `tail`: what a
/// recording of many gigabytes is to a check that reads its end. A read
/// before the tail fails, so a check that lost the upper half of an
/// offset is found out.
struct Long {
    /// The file's length.
    len: u64,
    /// Its last bytes.
    tail: Vec<u8>,
    /// Where the next read starts.
    at: u64,
}

impl Long {
    /// A file of `len` bytes that ends with `tail`.
    fn new(len: u64, tail: Vec<u8>) -> Self {
        Self { len, tail, at: 0 }
    }
}

impl Read for Long {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let kept_from = self.len - self.tail.len() as u64;
        let Some(start) = self.at.checked_sub(kept_from) else {
            return Err(io::Error::other(format!("read at {}", self.at)));
        };
        let rest = &self.tail[usize::try_from(start).unwrap().min(self.tail.len())..];
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Long {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = match to {
            SeekFrom::Start(at) => at,
            SeekFrom::End(back) => self.len.checked_add_signed(back).unwrap(),
            SeekFrom::Current(by) => self.at.checked_add_signed(by).unwrap(),
        };
        Ok(self.at)
    }
}

/// A file whose length can be asked for and whose reads fail.
struct Unreadable(u64);

impl Read for Unreadable {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the drive went away"))
    }
}

impl Seek for Unreadable {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Ok(self.0)
    }
}

#[test]
fn a_file_that_ends_with_the_fragment_index_is_complete() {
    assert_eq!(end(&whole()), RecordingEnd::Complete);
    // An index of several tracks, and one far longer than a byte counts.
    let mut two_tracks = show();
    let mut entries = boxed(b"tfra", &[1; 35]);
    entries.extend(boxed(b"tfra", &[2; 51]));
    two_tracks.extend(index(&entries));
    assert_eq!(end(&two_tracks), RecordingEnd::Complete);
    let mut long = show();
    long.extend(index(&boxed(b"tfra", &[9; 70_000])));
    assert_eq!(end(&long), RecordingEnd::Complete);
}

#[test]
fn the_smallest_index_is_one_that_holds_nothing_else() {
    // After a show, and as the whole file.
    let mut after_a_show = show();
    after_a_show.extend(index(&[]));
    assert_eq!(end(&after_a_show), RecordingEnd::Complete);
    let alone = index(&[]);
    assert_eq!(alone.len(), 24);
    assert_eq!(end(&alone), RecordingEnd::Complete);
}

#[test]
fn a_file_without_a_byte_is_empty() {
    assert_eq!(end(&[]), RecordingEnd::Empty);
}

#[test]
fn a_show_without_its_index_is_cut() {
    // As a killed ffmpeg leaves it: whole fragments and no more.
    assert_eq!(end(&show()), RecordingEnd::Cut);
    // Cut inside a fragment, and inside the header.
    let bytes = show();
    assert_eq!(end(&bytes[..bytes.len() - 120]), RecordingEnd::Cut);
    assert_eq!(end(&bytes[..40]), RecordingEnd::Cut);
    // Too short to hold an index at all.
    assert_eq!(end(&[0]), RecordingEnd::Cut);
    assert_eq!(end(&index(&[])[1..]), RecordingEnd::Cut);
}

#[test]
fn an_index_that_was_not_written_to_its_end_is_cut() {
    let bytes = whole();
    for missing in [1, 4, 8, 15, 16, 17, 40] {
        let cut = &bytes[..bytes.len() - missing];
        assert_eq!(end(cut), RecordingEnd::Cut, "{missing} bytes short");
    }
    // And so is one with anything after it.
    let mut longer = whole();
    longer.push(0);
    assert_eq!(end(&longer), RecordingEnd::Cut);
}

#[test]
fn bytes_that_only_resemble_an_index_are_cut() {
    // The last box is not an `mfro`: its type, then its length.
    assert_eq!(end(&patched(whole(), 9, b'x')), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 13, 17)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 16, 1)), RecordingEnd::Cut);
    // The length it gives leads before the file, into the index, at the
    // `mfro` itself, nowhere at all, or one byte off.
    assert_eq!(end(&patched(whole(), 3, 1)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 1, 30)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 1, 16)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 1, 0)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 1, 68)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), 1, 66)), RecordingEnd::Cut);
    // It leads to a box of the right length that is not an `mfra`, and to
    // an `mfra` that gives another length for itself.
    let index_len = index(&boxed(b"tfra", &[3; 35])).len();
    assert_eq!(index_len, 67);
    assert_eq!(
        end(&patched(whole(), index_len - 7, b'x')),
        RecordingEnd::Cut
    );
    assert_eq!(end(&patched(whole(), index_len - 3, 66)), RecordingEnd::Cut);
    assert_eq!(end(&patched(whole(), index_len, 1)), RecordingEnd::Cut);
    // Media that happens to end with the bytes of an `mfro` header and a
    // length that leads into the media.
    let mut media = show();
    media.extend_from_slice(&16u32.to_be_bytes());
    media.extend_from_slice(b"mfro");
    media.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 200]);
    assert_eq!(end(&media), RecordingEnd::Cut);
}

#[test]
fn a_recording_longer_than_four_gigabytes_is_read_at_its_real_end() {
    // Three hours at a show's bitrate: offsets that do not fit 32 bits.
    let len = 9 * (1u64 << 30) + 12_345;
    let index = index(&boxed(b"tfra", &[3; 35]));
    assert_eq!(
        end_in(&mut Long::new(len, index.clone())).unwrap(),
        RecordingEnd::Complete
    );
    // Media data to the last byte: cut, and found so at the same place.
    assert_eq!(
        end_in(&mut Long::new(len, vec![0xA5; index.len()])).unwrap(),
        RecordingEnd::Cut
    );
    // The stand-in itself fails a read that is not at the file's end.
    let mut long = Long::new(len, index);
    long.seek(SeekFrom::Start(len % (1 << 32))).unwrap();
    assert!(long.read(&mut [0; 8]).is_err());
}

#[test]
fn a_file_that_cannot_be_read_gives_the_error() {
    let error = end_in(&mut Unreadable(4_000)).unwrap_err();
    assert_eq!(error.to_string(), "the drive went away");
    // Nothing is read of a file without a byte, or of one too short.
    assert_eq!(end_in(&mut Unreadable(0)).unwrap(), RecordingEnd::Empty);
    assert_eq!(end_in(&mut Unreadable(23)).unwrap(), RecordingEnd::Cut);
}

#[test]
fn the_end_of_a_file_on_disk_is_read_and_the_file_left_as_it_was() {
    let scratch = Scratch::new("on-disk");
    let files = [
        ("whole.mp4", whole(), RecordingEnd::Complete),
        ("cut.mp4", show(), RecordingEnd::Cut),
        ("empty.mp4", Vec::new(), RecordingEnd::Empty),
    ];
    for (name, bytes, wanted) in files {
        let path = scratch.file(name, &bytes);
        assert_eq!(end_of(&path), wanted, "{name}");
        assert_eq!(end_within(&path, PATIENT), wanted, "{name}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name}");
    }
}

#[test]
fn what_cannot_be_read_is_unknown_and_says_why() {
    let scratch = Scratch::new("unknown");
    let missing = scratch.0.join("never-there.mp4");
    assert_eq!(
        end_of(&missing),
        RecordingEnd::Unknown("the file or its drive is no longer there".into())
    );
    assert!(!missing.exists(), "the check made the file");
    // A folder is not a recording, whatever its file system answers.
    assert_eq!(
        end_of(&scratch.0),
        RecordingEnd::Unknown("it is not a file".into())
    );
}

#[test]
fn read_errors_are_put_in_the_operators_words() {
    let reason = |text: &str| read_reason(&io::Error::other(text.to_owned()));
    assert_eq!(
        reason("Input/output error"),
        "the disk reported a read error"
    );
    let refused = "the system does not let the app read the file";
    assert_eq!(reason("Permission denied"), refused);
    assert_eq!(reason("Operation not permitted"), refused);
    assert_eq!(
        reason("Device not configured"),
        "the drive is no longer connected"
    );
    // The error's number is left out, and a text nobody knows is kept.
    let numbered = io::Error::from_raw_os_error(2);
    assert_eq!(
        read_reason(&numbered),
        "the file or its drive is no longer there"
    );
    assert_eq!(reason("Stale file handle"), "Stale file handle");
}

#[test]
fn every_end_has_words_for_the_operator() {
    let words = |end: RecordingEnd| end.in_words();
    assert_eq!(words(RecordingEnd::Complete), "the recording is complete");
    assert_eq!(
        words(RecordingEnd::Cut),
        "the end of the recording may be missing"
    );
    assert_eq!(words(RecordingEnd::Empty), "nothing was recorded");
    assert_eq!(
        words(RecordingEnd::GivenUp("the disk is full".into())),
        "the recording had already stopped (the disk is full)"
    );
    // A doubt says what to do about it.
    assert_eq!(
        words(RecordingEnd::Unknown("it is not a file".into())),
        "the recording could not be checked (it is not a file): play its end to see whether \
         it is all there"
    );
}

#[test]
fn a_finish_reads_the_end_and_gives_back_only_a_name_never_written_to() {
    let scratch = Scratch::new("settle");
    let settle = |path: &Path| settle_within(path, None, PATIENT);
    let whole_file = scratch.file("whole.mp4", &whole());
    assert_eq!(settle(&whole_file), RecordingEnd::Complete);
    assert_eq!(std::fs::read(&whole_file).unwrap(), whole());
    let cut = scratch.file("cut.mp4", &show());
    assert_eq!(settle(&cut), RecordingEnd::Cut);
    assert_eq!(std::fs::read(&cut).unwrap(), show());
    // The empty file that took the name: read as empty, and removed.
    let empty = scratch.file("empty.mp4", &[]);
    assert_eq!(settle(&empty), RecordingEnd::Empty);
    assert!(!empty.exists(), "the empty file stayed");
    let missing = scratch.0.join("never-there.mp4");
    assert_eq!(
        settle(&missing),
        RecordingEnd::Unknown("the file or its drive is no longer there".into())
    );
}

#[test]
fn a_recording_ffmpeg_gave_up_is_not_read_and_keeps_what_it_holds() {
    let scratch = Scratch::new("settle-given-up");
    let gave_up = || Some("the disk is full".to_owned());
    let end = RecordingEnd::GivenUp("the disk is full".into());
    // Not even an index at its end makes it the whole show.
    let held = scratch.file("half.mp4", &whole());
    assert_eq!(settle_within(&held, gave_up(), PATIENT), end);
    assert_eq!(std::fs::read(&held).unwrap(), whole());
    // Given up before its first byte: the name is given back, and the
    // end says that no file is left to look at.
    let empty = scratch.file("empty.mp4", &[]);
    let never = RecordingEnd::NeverBegun("the disk is full".into());
    assert_eq!(settle_within(&empty, gave_up(), PATIENT), never);
    assert!(!empty.exists(), "the empty file stayed");
    assert_eq!(never.in_words(), "nothing was recorded (the disk is full)");
    // Nothing there at all: the reason stands, and nothing is made.
    let missing = scratch.0.join("never-there.mp4");
    assert_eq!(settle_within(&missing, gave_up(), PATIENT), end);
    assert!(!missing.exists());
}

#[test]
fn a_given_up_recording_whose_drive_does_not_answer_is_not_said_to_be_empty() {
    let why = || "the disk is full".to_owned();
    let gave_up = RecordingEnd::GivenUp(why());
    // Whatever kept the answer away, the file may hold the show up to
    // the loss: it stays a file to look at.
    assert_eq!(given_up_end(why(), Err(NoAnswer::Late)), gave_up);
    assert_eq!(given_up_end(why(), Err(NoAnswer::Died)), gave_up);
    let refused = NoAnswer::NotStarted(io::Error::other("no thread to be had"));
    assert_eq!(given_up_end(why(), Err(refused)), gave_up);
    // An answer is believed either way.
    assert_eq!(given_up_end(why(), Ok(false)), gave_up);
    let never = RecordingEnd::NeverBegun(why());
    assert_eq!(given_up_end(why(), Ok(true)), never);
}

#[test]
fn a_check_that_answers_in_time_is_believed() {
    let answer = answer_within(Duration::from_secs(30), || RecordingEnd::Complete);
    assert_eq!(answer, RecordingEnd::Complete);
    let answer = answer_within(Duration::from_secs(30), || RecordingEnd::Cut);
    assert_eq!(answer, RecordingEnd::Cut);
}

#[test]
fn a_check_that_does_not_answer_is_not_waited_for_beyond_its_limit() {
    // The check waits until the test lets it go, like a read of a drive
    // that has stopped answering.
    let (release, held) = channel::<()>();
    let limit = Duration::from_millis(60);
    let asked = Instant::now();
    let answer = answer_within(limit, move || {
        let _ = held.recv();
        RecordingEnd::Complete
    });
    let waited = asked.elapsed();
    assert_eq!(
        answer,
        RecordingEnd::Unknown("its drive did not answer within 0.06 s".into())
    );
    assert!(waited >= limit, "{waited:?}");
    // Not much beyond it either: what a busy machine adds, not minutes.
    assert!(waited < Duration::from_secs(20), "{waited:?}");
    // The drive answers after all: the thread ends, and nobody hears it.
    drop(release);
}

#[test]
fn a_check_that_dies_is_unknown_at_once() {
    let asked = Instant::now();
    let answer = answer_within(Duration::from_secs(30), || {
        // Without the panic hook's report in the test's output.
        std::panic::resume_unwind(Box::new("the check died"))
    });
    assert_eq!(
        answer,
        RecordingEnd::Unknown("the check itself failed".into())
    );
    assert!(
        asked.elapsed() < Duration::from_secs(20),
        "waited the limit out"
    );
}
