//! Unit tests for the size reader: that a read of the recording's size
//! which hangs holds up neither the progress reports nor the stream's
//! health, that wakes do not queue up behind it, what the figure is on a
//! drive that answers, and the join with a limit.
//!
//! The progress reader runs here as it does for an encoder, on a thread of
//! its own, over a stdout the test writes report by report; the size
//! function is the test's, and blocks on a gate where a `stat` would block
//! on a drive. Every wait is bounded and every gate opens when the test
//! ends, also by a failed assertion, so no thread is left stuck.

use std::io::Read;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;

use super::*;
use crate::stream::{StreamMonitor, StreamState};
use crate::transport::progress_reader;

/// Generous bound for something that is expected at once.
const SOON: Duration = Duration::from_secs(10);

/// ffmpeg's stdout as a test writes it: chunks from a channel, and end of
/// file once the sender is dropped.
struct Stdout {
    /// The chunks still to come.
    chunks: Receiver<Vec<u8>>,
    /// What is left of the chunk being read.
    rest: Vec<u8>,
}

impl Read for Stdout {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.rest.is_empty() {
            match self.chunks.recv() {
                Ok(chunk) => self.rest = chunk,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.rest.len());
        buf[..n].copy_from_slice(&self.rest[..n]);
        self.rest.drain(..n);
        Ok(n)
    }
}

/// A progress block as ffmpeg writes it for a tee at `millis` of media.
fn report(millis: u64) -> Vec<u8> {
    format!(
        "frame={}\nfps=30\nbitrate=N/A\ntotal_size=N/A\nout_time_us={}\nprogress=continue\n",
        millis * 30 / 1000,
        millis * 1000
    )
    .into_bytes()
}

/// Waits until `done` holds, at most [`SOON`]; panics with `what` if it
/// never does.
fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

/// A progress reader on its own thread, over a stdout the test writes
/// through the returned sender, waking a size reader on its own thread
/// that reads sizes with `size`. Returns the stdout, the progress
/// reader's thread and the size reader's.
fn readers(
    shared: &Arc<Shared>,
    size: impl FnMut(&Path) -> io::Result<u64> + Send + 'static,
) -> (Sender<Vec<u8>>, JoinHandle<()>, JoinHandle<()>) {
    let (wake, wakes) = size_mailbox();
    let s = shared.clone();
    let path = PathBuf::from("/a/drive/that/sleeps/show.mp4");
    let size_thread = thread::spawn(move || size_reader(wakes, s, path, size));
    let (stdout, chunks) = channel();
    let s = shared.clone();
    let progress_thread = thread::spawn(move || {
        let stdout = Stdout {
            chunks,
            rest: Vec::new(),
        };
        progress_reader(stdout, s, Some(wake));
    });
    (stdout, progress_thread, size_thread)
}

/// Joins `thread`, which is expected to end at once.
fn joined(thread: JoinHandle<()>) {
    join_within(thread, SOON)
        .expect("the thread ends")
        .expect("the thread does not panic");
}

#[test]
fn a_read_that_hangs_holds_neither_the_progress_reports_nor_the_stream() {
    let shared = Arc::new(Shared::default());
    // The stream's monitor as the stderr reader publishes it. Nothing is
    // logged when a stream connects: it is inferred from media time.
    shared.publish_stream(StreamMonitor::new(Duration::from_secs(3), 1));
    let (entered_tx, entered) = channel();
    let (gate, opened) = channel::<()>();
    let reads = Arc::new(AtomicUsize::new(0));
    // The first read hangs until the gate opens and finds a small file;
    // a later one finds the whole recording.
    let size = {
        let reads = reads.clone();
        move |_: &Path| {
            let read = reads.fetch_add(1, Ordering::SeqCst);
            let _ = entered_tx.send(());
            let _ = opened.recv();
            Ok(if read == 0 { 1_000 } else { 2_000_000 })
        }
    };
    let (stdout, progress_thread, size_thread) = readers(&shared, size);

    stdout.send(report(1000)).unwrap();
    entered
        .recv_timeout(SOON)
        .expect("the first report has the size read");
    // The stream's health at the newest report's media time, as an
    // encoder's stats give it.
    let health = || {
        let monitor = shared.stream().unwrap();
        monitor.health(shared.progress().out_time, true, None)
    };
    assert_eq!(health().state, StreamState::Connecting);

    // Nine more reports while that read hangs: each one is published.
    for seconds in 2..=10 {
        stdout.send(report(seconds * 1000)).unwrap();
        wait_until("the report is published", || {
            shared.progress().out_time == Some(Duration::from_secs(seconds))
        });
    }
    assert_eq!(shared.progress().frame, 300);
    assert_eq!(reads.load(Ordering::SeqCst), 1, "no read queues up");
    assert_eq!(shared.progress().bitrate_kbps, None, "nothing is measured");
    // The stream is judged at the media time that keeps arriving.
    assert_eq!(health().state, StreamState::Connected);
    assert!(!health().stalled);

    // ffmpeg exits. The progress reader ends although the read hangs, and
    // the size reader is given up at the limit.
    drop(stdout);
    joined(progress_thread);
    assert!(shared.stdout_closed.load(Ordering::SeqCst));
    let started = Instant::now();
    let size_thread =
        join_within(size_thread, Duration::from_millis(50)).expect_err("it is still in the read");
    assert!(started.elapsed() < SOON, "{:?}", started.elapsed());
    assert_eq!(shared.progress().bitrate_kbps, None);

    // The drive answers. The read under way returns, the one wake that
    // waited is served with a second read, and the size reader ends: its
    // figure is that read's size over the newest media time, 2 MB in 10 s.
    drop(gate);
    joined(size_thread);
    assert_eq!(reads.load(Ordering::SeqCst), 2, "nine wakes, one read");
    assert_eq!(shared.progress().bitrate_kbps, Some(1600.0));
}

#[test]
fn the_figure_follows_the_reports_on_a_drive_that_answers() {
    let shared = Arc::new(Shared::default());
    // What the drive answers: a size, or an error for `u64::MAX`.
    let answer = Arc::new(AtomicU64::new(0));
    let reads = Arc::new(AtomicUsize::new(0));
    let size = {
        let (answer, reads) = (answer.clone(), reads.clone());
        move |path: &Path| {
            assert_eq!(path, Path::new("/a/drive/that/sleeps/show.mp4"));
            reads.fetch_add(1, Ordering::SeqCst);
            match answer.load(Ordering::SeqCst) {
                u64::MAX => Err(io::Error::other("the drive is gone")),
                bytes => Ok(bytes),
            }
        }
    };
    let (stdout, progress_thread, size_thread) = readers(&shared, size);
    let figure = |want: Option<f64>| {
        wait_until("the figure is measured", || {
            shared.progress().bitrate_kbps == want
        });
    };

    // 500 kB after two seconds, 1.5 MB after four.
    answer.store(500_000, Ordering::SeqCst);
    stdout.send(report(2000)).unwrap();
    figure(Some(2000.0));
    answer.store(1_500_000, Ordering::SeqCst);
    stdout.send(report(4000)).unwrap();
    figure(Some(3000.0));
    // The other fields are the report's own.
    let progress = shared.progress();
    assert_eq!((progress.frame, progress.fps), (120, Some(30.0)));
    assert!(!progress.ended);

    // A size that cannot be read leaves no figure, and a later one that
    // can gives one again.
    answer.store(u64::MAX, Ordering::SeqCst);
    stdout.send(report(5000)).unwrap();
    figure(None);
    answer.store(3_000_000, Ordering::SeqCst);
    stdout.send(report(6000)).unwrap();
    figure(Some(4000.0));

    // The last report is measured before the size reader ends, as a
    // finish needs it: the final stats carry the final bitrate.
    answer.store(5_000_000, Ordering::SeqCst);
    let last = b"frame=240\nout_time_us=8000000\nprogress=end\n";
    stdout.send(last.to_vec()).unwrap();
    drop(stdout);
    joined(progress_thread);
    joined(size_thread);
    let progress = shared.progress();
    assert!(progress.ended);
    assert_eq!(progress.bitrate_kbps, Some(5000.0));
    assert_eq!(reads.load(Ordering::SeqCst), 5, "one read for each report");
}

#[test]
fn only_a_report_that_lacks_a_bitrate_and_has_a_time_wakes_the_size_reader() {
    let shared = Arc::new(Shared::default());
    let reads = Arc::new(AtomicUsize::new(0));
    let size = {
        let reads = reads.clone();
        move |_: &Path| {
            reads.fetch_add(1, Ordering::SeqCst);
            Ok(1_000_000)
        }
    };
    let (stdout, progress_thread, size_thread) = readers(&shared, size);
    // Before the first packet ffmpeg knows no media time: there is nothing
    // to divide the size by.
    stdout
        .send(b"frame=0\nbitrate=N/A\nout_time_us=N/A\nprogress=continue\n".to_vec())
        .unwrap();
    // A bitrate of ffmpeg's own (an output that is not a tee) is the
    // report's bitrate, and the recording's drive is left alone.
    stdout
        .send(b"frame=30\nbitrate= 158.3kbits/s\nout_time_us=1000000\nprogress=end\n".to_vec())
        .unwrap();
    drop(stdout);
    joined(progress_thread);
    joined(size_thread);
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert_eq!(shared.progress().bitrate_kbps, Some(158.3));
    assert_eq!(*lock(&shared.recording_kbps), None);

    // Less than a tenth of a second of media is too little for a figure;
    // the read is made all the same.
    let shared = Arc::new(Shared::default());
    let reads = Arc::new(AtomicUsize::new(0));
    let size = {
        let reads = reads.clone();
        move |_: &Path| {
            reads.fetch_add(1, Ordering::SeqCst);
            Ok(1_000_000)
        }
    };
    let (stdout, progress_thread, size_thread) = readers(&shared, size);
    stdout.send(report(50)).unwrap();
    drop(stdout);
    joined(progress_thread);
    joined(size_thread);
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert_eq!(shared.progress().bitrate_kbps, None);
}

#[test]
fn a_wake_never_blocks_and_many_wakes_owe_one_read() {
    // No one reads the mailbox, as while a read of the size hangs.
    let (wake, wakes) = size_mailbox();
    let waker = thread::spawn(move || {
        for _ in 0..1000 {
            wake.wake();
        }
        wake
    });
    wait_until("a thousand wakes return", || waker.is_finished());
    let wake = waker.join().unwrap();
    assert!(wakes.try_recv().is_ok(), "one read is owed");
    assert!(wakes.try_recv().is_err(), "and no more than one");

    // A wake after the size reader is gone is nobody's error.
    drop(wakes);
    wake.wake();

    // Dropping the wake ends a size reader that waits for one, without a
    // read.
    let shared = Arc::new(Shared::default());
    let (wake, wakes) = size_mailbox();
    let s = shared.clone();
    let reader = thread::spawn(move || {
        size_reader(wakes, s, PathBuf::from("unused"), |_: &Path| {
            panic!("no read without a wake")
        });
    });
    drop(wake);
    joined(reader);
}

#[test]
fn a_join_has_a_limit_and_never_loses_a_thread_that_ended() {
    // A thread that ended is joined, with its panic if it had one, even
    // with no time to wait.
    let ended = thread::spawn(|| {});
    wait_until("the thread ends", || ended.is_finished());
    assert!(matches!(join_within(ended, Duration::ZERO), Ok(Ok(()))));
    let panicked = thread::spawn(|| panic!("on purpose"));
    wait_until("the thread ends", || panicked.is_finished());
    assert!(matches!(join_within(panicked, Duration::ZERO), Ok(Err(_))));

    // A thread that is stuck is given back at the limit, and joined once
    // it has come free.
    let (free, stuck_until) = channel::<()>();
    let stuck = thread::spawn(move || {
        let _ = stuck_until.recv();
    });
    let started = Instant::now();
    let stuck = join_within(stuck, Duration::from_millis(30)).expect_err("it is stuck");
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(30), "{waited:?}");
    assert!(waited < SOON, "{waited:?}");
    let stuck = join_within(stuck, Duration::ZERO).expect_err("it is still stuck");
    drop(free);
    joined(stuck);
}

#[test]
fn the_size_of_a_file_is_its_length_and_a_missing_file_has_none() {
    let dir = std::env::temp_dir().join(format!("ac-output-size-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("show.mp4");
    std::fs::write(&file, [0u8; 1234]).unwrap();
    assert_eq!(file_size(&file).unwrap(), 1234);
    std::fs::remove_file(&file).unwrap();
    assert!(file_size(&file).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
