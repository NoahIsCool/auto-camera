//! Reading a program's output on a thread of its own.
//!
//! # Theory
//!
//! A pipe holds a few tens of kilobytes; a program that writes more
//! blocks until someone reads. So each pipe is read while the program
//! runs, on a thread of its own, to its end. The first [`KEEP`] bytes
//! are kept and the rest is read and dropped: a chatty program neither
//! blocks on a full pipe nor is killed by a closed one, and cannot make
//! this process hold more than that. The reader says when what it kept
//! is not all that was written (it dropped some, or the pipe failed), so
//! that the beginning of an answer is not taken for all of it.
//!
//! The thread appends what it reads to a buffer it shares with the
//! [`Reader`], and holds one end of a channel for as long as it reads:
//! the other end learns that the pipe has ended from the channel's end,
//! which comes however the thread goes. Whoever waits for the program
//! can therefore take what was read so far without the end: a pipe that
//! someone else holds open never ends while they live, and the thread
//! then goes on alone, dropping what it reads, until they close it.
//!
//! # Invariants
//!
//! * The shared buffer is locked only to append to it or to take it,
//!   never across a read.
//! * At most [`KEEP`] bytes are kept, and none once the buffer was taken.

use std::io::{self, ErrorKind, Read};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Instant;

/// Most bytes of a program's output that are kept, for each of its two
/// streams; what it writes beyond them is read and dropped.
pub const KEEP: usize = 1 << 20;

/// Bytes asked of a pipe in one read.
const CHUNK: usize = 8 << 10;

/// What a reading thread has kept so far.
#[derive(Debug, Default)]
struct Kept {
    /// The first [`KEEP`] bytes that it read.
    bytes: Vec<u8>,
    /// These are not all that was written: it read more and dropped the
    /// rest, or the pipe failed before its end.
    cut: bool,
}

/// What a reading thread shares with its [`Reader`]; `None` once it was
/// taken.
type Shared = Arc<Mutex<Option<Kept>>>;

/// One stream of a program, read on its own thread; see the module docs.
#[derive(Debug)]
pub(crate) struct Reader {
    /// What was read so far.
    kept: Shared,
    /// Ends when the thread does, which is when the pipe has ended:
    /// nothing is ever sent.
    reading: Receiver<()>,
    /// Whether the end was seen.
    seen: bool,
}

impl Reader {
    /// Starts reading `pipe`; with no pipe there is nothing to read, and
    /// the reader has ended. Fails when the thread cannot be started.
    pub(crate) fn start(pipe: Option<impl Read + Send + 'static>) -> io::Result<Self> {
        let kept: Shared = Arc::new(Mutex::new(Some(Kept::default())));
        let (while_reading, reading) = mpsc::channel();
        if let Some(pipe) = pipe {
            let kept = kept.clone();
            thread::Builder::new()
                .name("ac-proc-read".into())
                .spawn(move || {
                    // Dropped when the thread ends, and with no pipe
                    // before this function returns.
                    let _while_reading = while_reading;
                    read_to_end(pipe, &kept);
                })?;
        }
        Ok(Self {
            kept,
            reading,
            seen: false,
        })
    }

    /// True once the pipe has ended, waiting for that until `deadline` at
    /// most.
    pub(crate) fn ended_by(&mut self, deadline: Instant) -> bool {
        if !self.seen {
            let left = deadline.saturating_duration_since(Instant::now());
            // Nothing is sent, so anything but a wait that ran out is the
            // channel's end: the thread is gone and has read all it will.
            self.seen = !matches!(
                self.reading.recv_timeout(left),
                Err(RecvTimeoutError::Timeout)
            );
        }
        self.seen
    }

    /// What was read so far, and whether that is known to be less than
    /// was written: true when the pipe gave more than [`KEEP`] bytes, or
    /// failed. A thread that is still reading keeps nothing more.
    pub(crate) fn take(self) -> (Vec<u8>, bool) {
        let kept = self
            .kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .unwrap_or_default();
        (kept.bytes, kept.cut)
    }
}

/// Reads `pipe` until it ends or fails, keeping the first [`KEEP`] bytes
/// in `kept` for as long as nobody has taken them.
fn read_to_end(mut pipe: impl Read, kept: &Shared) {
    let mut chunk = vec![0; CHUNK];
    loop {
        let read = match pipe.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => Some(n),
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            // A pipe that fails keeps what it gave, and says that there
            // may have been more.
            Err(_) => None,
        };
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(n) = read else {
            if let Some(kept) = kept.as_mut() {
                kept.cut = true;
            }
            return;
        };
        if let Some(kept) = kept.as_mut() {
            let room = KEEP.saturating_sub(kept.bytes.len());
            kept.bytes.extend_from_slice(&chunk[..n.min(room)]);
            kept.cut |= n > room;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Sender;
    use std::time::Duration;

    use super::*;

    /// A pipe whose writer the test holds: it gives what it is sent, and
    /// ends only when the sender is dropped.
    struct Fed(Receiver<Vec<u8>>);

    impl Read for Fed {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.recv() {
                Ok(bytes) => {
                    buf[..bytes.len()].copy_from_slice(&bytes);
                    Ok(bytes.len())
                }
                Err(_) => Ok(0),
            }
        }
    }

    /// A fed pipe and its writer.
    fn fed() -> (Sender<Vec<u8>>, Fed) {
        let (tx, rx) = mpsc::channel();
        (tx, Fed(rx))
    }

    /// A moment from now, long enough for a thread to run.
    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(20)
    }

    #[test]
    fn a_pipe_is_read_to_its_end() {
        let mut reader = Reader::start(Some(&b"one\ntwo\n"[..])).unwrap();
        assert!(reader.ended_by(soon()));
        assert!(reader.ended_by(Instant::now()), "and stays ended");
        assert_eq!(reader.take(), (b"one\ntwo\n".to_vec(), false));
    }

    #[test]
    fn no_pipe_has_ended_and_holds_nothing() {
        let mut reader = Reader::start(None::<&[u8]>).unwrap();
        assert!(reader.ended_by(Instant::now()));
        assert_eq!(reader.take(), (Vec::new(), false));
    }

    #[test]
    fn a_pipe_that_is_held_open_gives_what_it_had() {
        let (writer, pipe) = fed();
        let mut reader = Reader::start(Some(pipe)).unwrap();
        writer.send(b"all of it".to_vec()).unwrap();
        // The end does not come while the writer lives, however long the
        // wait; what was written does.
        assert!(!reader.ended_by(Instant::now() + Duration::from_millis(300)));
        assert_eq!(reader.take(), (b"all of it".to_vec(), false));
        // What comes after the take is read and dropped; the thread ends
        // with the writer.
        writer.send(b"more".to_vec()).unwrap();
    }

    #[test]
    fn the_end_is_seen_as_soon_as_it_comes() {
        let (writer, pipe) = fed();
        let mut reader = Reader::start(Some(pipe)).unwrap();
        writer.send(b"x".to_vec()).unwrap();
        assert!(!reader.ended_by(Instant::now()), "not yet");
        drop(writer);
        let asked = Instant::now();
        assert!(reader.ended_by(soon()));
        assert!(asked.elapsed() < Duration::from_secs(15), "no full wait");
        assert_eq!(reader.take(), (b"x".to_vec(), false));
    }

    #[test]
    fn the_first_bytes_are_kept_and_the_rest_is_drained() {
        // Far more than is kept, and it still ends: all of it was read.
        let long = io::repeat(b'y').take(KEEP as u64 + 300_000);
        let mut reader = Reader::start(Some(long)).unwrap();
        assert!(reader.ended_by(soon()));
        let (kept, cut) = reader.take();
        assert_eq!(kept.len(), KEEP);
        assert!(kept.iter().all(|&b| b == b'y'));
        assert!(cut, "and the reader says that there was more");
    }

    #[test]
    fn an_output_is_cut_only_when_it_is_longer_than_what_is_kept() {
        for (length, cut) in [(KEEP - 1, false), (KEEP, false), (KEEP + 1, true)] {
            let pipe = io::repeat(b'z').take(length as u64);
            let mut reader = Reader::start(Some(pipe)).unwrap();
            assert!(reader.ended_by(soon()));
            let (kept, was_cut) = reader.take();
            assert_eq!(
                (kept.len(), was_cut),
                (length.min(KEEP), cut),
                "{length} bytes"
            );
        }
    }

    #[test]
    fn a_pipe_that_fails_keeps_what_it_gave() {
        /// Gives five bytes, then an interruption, then five more, then
        /// fails.
        struct Failing(u8);
        impl Read for Failing {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.0 += 1;
                match self.0 {
                    1 | 3 => {
                        buf[..5].copy_from_slice(b"12345");
                        Ok(5)
                    }
                    2 => Err(ErrorKind::Interrupted.into()),
                    _ => Err(io::Error::other("the pipe broke")),
                }
            }
        }
        let mut reader = Reader::start(Some(Failing(0))).unwrap();
        assert!(reader.ended_by(soon()));
        assert_eq!(
            reader.take(),
            (b"1234512345".to_vec(), true),
            "an interruption is none, and a failure says that this may not be all"
        );
    }
}
