//! An encoder whose recording is on a drive that stopped answering: the
//! read of the recording's size hangs, as a `stat` does on a disk that
//! went to sleep or a share that stalled.
//!
//! The encoder is a real [`ProgramEncoder`] with all its threads. Its
//! ffmpeg is a shell script that reports twenty progress blocks, ten
//! seconds of media, and then waits for its input to close, so that
//! finishing it is clean; its size function is the test's, and blocks on a
//! gate. What must hold while the gate is shut: the stats follow every
//! report, the stream is judged at the newest media time, and a finish
//! waits for the size reader only as long as its limit. Unix only, because
//! the stand-in is a `/bin/sh` script.

use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::{Sender, channel};
use std::time::Instant;

use ac_proc::Guarded;

use super::*;
use crate::stream::StreamState;
use crate::transport::SIZE_JOIN_LIMIT;

/// Generous bound for something that is expected at once.
const SOON: Duration = Duration::from_secs(10);

/// The stand-in for ffmpeg: it answers the three questions of a start
/// (its encoders, its help, a queue length before an input), writes
/// twenty progress blocks as ffmpeg writes them for a tee (half a second
/// of media each) and then reads its input until that closes.
const FFMPEG: &str = r#"#!/bin/sh
case " $* " in *" -encoders "*) echo ' V....D libx264   libx264 H.264'; exit 0;; esac
case " $* " in *" -h "*) exit 0;; esac
case " $* " in *" -f lavfi "*) exit 0;; esac
i=1
while [ "$i" -le 20 ]; do
  printf 'frame=%d\nfps=30\nbitrate=N/A\ntotal_size=N/A\nout_time_us=%d\nprogress=continue\n' \
    "$((i * 15))" "$((i * 500000))"
  i=$((i + 1))
done
cat > /dev/null
"#;

/// Waits until the stand-in at `script` can be run.
///
/// A file this test has just written can still be open for writing in a
/// process that another test's thread forked while it was being written
/// (the child holds a copy of every descriptor until it runs its own
/// program), and running the file meanwhile fails with "Text file busy".
/// That is a property of a test binary that writes its own programs, not
/// of the encoder. Nobody can open the file for writing again, so once it
/// has run it stays runnable.
fn runnable(script: &Path) {
    let deadline = Instant::now() + SOON;
    loop {
        match std::process::Command::new(script).arg("-h").answer() {
            Ok(out) if out.status.success() => return,
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {}
            other => panic!("the stand-in ffmpeg does not run: {other:?}"),
        }
        assert!(Instant::now() < deadline, "the stand-in ffmpeg stays busy");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Tells the test that the size function was dropped, which is when the
/// size reader's thread has ended.
struct Ended(Sender<()>);

impl Drop for Ended {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

#[test]
fn a_drive_that_does_not_answer_holds_up_neither_the_stats_nor_the_finish() {
    let dir = std::env::temp_dir().join(format!("ac-output-hung-drive-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ffmpeg");
    std::fs::write(&script, FFMPEG).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    runnable(&script);
    let config = OutputConfig {
        ffmpeg: script,
        width: 320,
        height: 180,
        encoder: Encoder::Libx264,
        record_path: Some(dir.join("program.mp4")),
        rtmp_url: Some("rtmp://127.0.0.1:9/app/key".into()),
        ..OutputConfig::default()
    };
    let (entered_tx, entered) = channel();
    let (gate, opened) = channel::<()>();
    let (ended_tx, ended) = channel();
    let size = {
        let ended = Ended(ended_tx);
        move |_: &Path| {
            let _ = &ended;
            let _ = entered_tx.send(());
            let _ = opened.recv();
            Ok(1_000_000)
        }
    };
    let enc = ProgramEncoder::start_measuring(config, size).unwrap();
    // Declared after the encoder, so dropped before it: should an
    // assertion fail, the drive answers before the encoder is torn down.
    let gate = gate;
    entered
        .recv_timeout(SOON)
        .expect("the first report has the size read");

    // That read hangs, and every report is in the stats all the same.
    let deadline = Instant::now() + SOON;
    let stats = loop {
        let stats = enc.stats();
        if stats.progress.out_time == Some(Duration::from_secs(10)) {
            break stats;
        }
        assert!(Instant::now() < deadline, "the reports stopped: {stats:?}");
        thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(stats.progress.frame, 300);
    assert_eq!(stats.progress.bitrate_kbps, None, "nothing is measured");
    assert!(stats.ffmpeg_alive);
    // Nothing is logged when a stream connects: it is inferred from the
    // media time, which has not stood still.
    let stream = stats.stream.expect("the encode streams");
    assert_eq!(stream.state, StreamState::Connected);
    assert!(!stream.stalled);

    // A finish waits for the size reader for its limit and no longer. It
    // runs on a thread of its own, so that one which did wait for the
    // drive would fail this test instead of hanging it.
    let (finished_tx, finished) = channel();
    let finisher = thread::spawn(move || {
        let started = Instant::now();
        let result = enc.finish();
        let _ = finished_tx.send((result, started.elapsed()));
    });
    let (result, took) = finished
        .recv_timeout(SIZE_JOIN_LIMIT + SOON)
        .expect("a finish does not wait for the drive");
    finisher.join().unwrap();
    assert!(took >= SIZE_JOIN_LIMIT, "{took:?}");
    let stats = result.unwrap();
    assert_eq!(stats.exit_code, Some(0));
    assert_eq!(stats.progress.bitrate_kbps, None);

    // The thread left behind ends by itself once the drive answers.
    assert!(ended.try_recv().is_err(), "the read still hangs");
    drop(gate);
    ended
        .recv_timeout(SOON)
        .expect("the size reader ends when the drive answers");
    std::fs::remove_dir_all(dir).unwrap();
}
