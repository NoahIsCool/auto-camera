//! Lifecycle and back-pressure tests against a fake ffmpeg.
//!
//! The fake is a shell script that answers `-encoders` like ffmpeg and then
//! either hangs without reading its input or fails at once. That makes the
//! hard cases deterministic and needs no media tooling: a hung encoder must
//! be killed by `finish` and by `Drop`, a full queue must drop and count
//! without blocking, and an encoder that dies must be reported, with all
//! it wrote as it ended and not its last line alone, or, when it was
//! killed, with nothing made up for it. Unix only, because the fake is a
//! `/bin/sh` script.
//!
//! The fake writes a recording only where a test is about when the file
//! is read: it then writes the whole of it a moment after its input has
//! ended, as ffmpeg writes a recording's end. Everywhere else a test
//! that is about how a recording ends is itself ffmpeg's hand on the
//! file: it puts there what ffmpeg would have left (a whole recording,
//! one without its end, nothing, a named pipe that stands for a drive
//! which does not answer), and the fake hangs, or says in ffmpeg's words
//! that it gave the recording up, while it runs, once its input has
//! ended or only after it has exited, or says that it cannot write its
//! only recording, or exits badly, or reads its input to the end and
//! exits well without a word, which is all ffmpeg does when the last
//! writes of a recording fail.

#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use ac_core::SourceId;
use ac_media::{AudioBlock, VideoFrame};
use ac_output::recording_end::END_CHECK_LIMIT;
use ac_output::{AudioFormat, Encoder, OutputConfig, OutputError, Push, RecordingEnd};
use ac_proc::Guarded;

/// How the fake ffmpeg behaves once the start's questions are answered
/// (it lists libx264, and takes a queue length before an input).
#[derive(Clone, Copy)]
enum Fake {
    /// Never reads its input and never exits on its own.
    Hang,
    /// Prints an error and exits with status 3.
    Fail,
    /// Ends as ffmpeg 9.1 does when a queue length stands before an
    /// input: three lines, the cause first, and status 234.
    Refuse,
    /// Says that it gave the recording up ([`GAVE_UP`]) and then hangs
    /// like [`Fake::Hang`].
    GiveUpAndHang,
    /// Reads its input to the end, says then that it gave the recording
    /// up, and exits well: a recording that fails as the encode ends.
    GiveUpAtTheEnd,
    /// Reads its input to the end and exits well; a process it leaves
    /// behind says a moment later that the recording was given up. The
    /// notice is still on its way when the exit is seen.
    GiveUpAfterTheExit,
    /// Says that the muxer refused a packet for a full disk and exits
    /// with status 1, as ffmpeg does when its only destination cannot be
    /// written.
    CannotWrite,
    /// Reads its input to the end and exits well, having said nothing.
    ExitWell,
    /// Reads its input to the end, waits a moment, writes then the whole
    /// of its recording ([`whole_recording`]) and exits well: until it is
    /// gone the file says nothing of how the recording ends.
    EndLate,
    /// The same, and then exits with status 3 and an error.
    EndLateAndFail,
}

/// [`whole_recording`] as the format of the shell's `printf`.
const WHOLE_AS_PRINTF: &str = "a show, and then its index: \\000\\000\\000\\030mfra\\000\\000\\000\\020mfro\\000\\000\\000\\000\\000\\000\\000\\030";

/// The tee's notice that it gave up its first slave, the recording, for
/// a full disk, as the encoder's log settings tag it.
const GAVE_UP: &str = "[tee @ 0x5581] [error] Slave muxer #0 failed: No space left on device, \
                       continuing with 1/2 slaves.";

/// ffmpeg's notice that the muxer refused a packet because the disk is
/// full, as the encoder's log settings tag it.
const CANNOT_WRITE: &str = "[vost#0:0/libx264 @ 0x55f9] [error] Error submitting a packet to the \
                            muxer: No space left on device";

/// What ffmpeg 9.1 ends on then, as the encoder's log settings tag it.
const REFUSAL: [&str; 3] = [
    "[error] Option thread_queue_size (set the maximum number of queued packets per stream on \
     the muxer) cannot be applied to input url pipe:0 -- you are trying to apply an input \
     option to an output file or vice versa. Move this option before the file it belongs to.",
    "[error] Error parsing options for input file pipe:0.",
    "[fatal] Error opening input files: Invalid argument",
];

/// Writes the fake ffmpeg script and returns a config that uses it.
fn fake_config(fake: Fake, name: &str) -> (OutputConfig, PathBuf) {
    let dir = common::scratch_dir(name);
    let script = dir.join("ffmpeg");
    let refuse = format!(
        "printf '%s\\n' '{}' '{}' '{}' >&2; exit 234",
        REFUSAL[0], REFUSAL[1], REFUSAL[2]
    );
    let give_up_and_hang = format!("echo '{GAVE_UP}' >&2; exec sleep 30");
    let give_up_at_the_end = format!("cat >/dev/null; echo '{GAVE_UP}' >&2; exit 0");
    let give_up_after_the_exit =
        format!("cat >/dev/null; (sleep 0.3; echo '{GAVE_UP}' >&2) & exit 0");
    let cannot_write = format!("echo '{CANNOT_WRITE}' >&2; exit 1");
    let end_late = format!(
        "cat >/dev/null; sleep 0.3; printf '{WHOLE_AS_PRINTF}' > '{}'",
        dir.join("program.mp4").display()
    );
    let end_late_and_fail = format!("{end_late}; echo 'fake ffmpeg failed on purpose' >&2; exit 3");
    let behaviour = match fake {
        Fake::Hang => "exec sleep 30",
        Fake::Fail => "echo 'fake ffmpeg failed on purpose' >&2; exit 3",
        Fake::Refuse => &refuse,
        Fake::GiveUpAndHang => &give_up_and_hang,
        Fake::GiveUpAtTheEnd => &give_up_at_the_end,
        Fake::GiveUpAfterTheExit => &give_up_after_the_exit,
        Fake::CannotWrite => &cannot_write,
        Fake::ExitWell => "cat >/dev/null; exit 0",
        Fake::EndLate => &end_late,
        Fake::EndLateAndFail => &end_late_and_fail,
    };
    // The start's questions: the encoders, a test run, and (of an encode
    // that streams) the long help, which lists nothing here.
    let body = format!(
        "#!/bin/sh\ncase \" $* \" in *\" -encoders \"*) \
         echo ' V....D libx264   libx264 H.264'; exit 0;; esac\n\
         case \" $* \" in *\" -f lavfi \"*) exit 0;; esac\n\
         case \" $* \" in *\" -h long \"*) exit 0;; esac\n{behaviour}\n"
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config = OutputConfig {
        ffmpeg: script,
        width: 320,
        height: 180,
        encoder: Encoder::Libx264,
        record_path: Some(dir.join("program.mp4")),
        ..OutputConfig::default()
    };
    (config, dir)
}

/// The same config with a stream beside its recording. Nothing is ever
/// sent: the fake opens no connection.
fn with_stream(config: OutputConfig) -> OutputConfig {
    OutputConfig {
        rtmp_url: Some("rtmp://127.0.0.1:9/live/a-key".into()),
        ..config
    }
}

/// What a finished recording ends with, after a little that stands for
/// the show: the smallest fragment index, an `mfra` box that holds its
/// `mfro` and nothing else (`ac_output::recording_end`).
fn whole_recording() -> Vec<u8> {
    let mut bytes = b"a show, and then its index: ".to_vec();
    bytes.extend_from_slice(&[0, 0, 0, 24]);
    bytes.extend_from_slice(b"mfra");
    bytes.extend_from_slice(&[0, 0, 0, 16]);
    bytes.extend_from_slice(b"mfro");
    bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 24]);
    bytes
}

/// The same config with 48 kHz stereo audio.
fn with_audio(config: OutputConfig) -> OutputConfig {
    OutputConfig {
        audio: Some(AudioFormat {
            sample_rate: 48_000,
            channels: 2,
        }),
        ..config
    }
}

#[test]
fn finish_kills_a_hung_ffmpeg_after_the_timeout() {
    let (config, dir) = fake_config(Fake::Hang, "hang-finish");
    let enc = common::start(&with_audio(config)).unwrap();
    let pid = enc.pid();
    for i in 0..10u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        enc.push_audio(&[0.0; 960]).unwrap();
    }
    let started = Instant::now();
    let err = enc
        .finish_with_timeout(Duration::from_millis(200))
        .unwrap_err();
    assert!(matches!(err, OutputError::Timeout(_)), "{err:?}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert!(!common::process_exists(pid), "fake ffmpeg {pid} survived");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_finish_that_kills_ffmpeg_says_how_the_recording_ends() {
    let cases = [
        (
            "end-whole",
            Some(whole_recording()),
            RecordingEnd::Complete,
            "; the recording is complete",
        ),
        (
            "end-cut",
            Some(b"a show without its index".to_vec()),
            RecordingEnd::Cut,
            "; the end of the recording may be missing",
        ),
        (
            "end-empty",
            None,
            RecordingEnd::Empty,
            "; nothing was recorded",
        ),
    ];
    let wait = Duration::from_millis(200);
    for (name, written, end, words) in cases {
        let (config, dir) = fake_config(Fake::Hang, name);
        let enc = common::start(&config).unwrap();
        let path = enc.config().record_path.clone().unwrap();
        if let Some(bytes) = &written {
            std::fs::write(&path, bytes).unwrap();
        }
        let err = enc.finish_with_timeout(wait).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("ffmpeg did not finish within 0.2 s and was killed{words}"),
            "{name}"
        );
        let OutputError::Timeout(killed) = err else {
            panic!("{name}: {err:?}");
        };
        assert_eq!(killed.after, wait, "{name}");
        assert_eq!(killed.stats.recording_end, Some(end), "{name}");
        // The statistics are the final ones: ffmpeg is gone, by a signal.
        assert!(!killed.stats.ffmpeg_alive, "{name}: {killed:?}");
        assert_eq!(killed.stats.exit_code, None, "{name}: {killed:?}");
        // The file is as it was; one that never held a byte is given back.
        match written {
            Some(bytes) => assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name}"),
            None => assert!(!path.exists(), "{name}: the empty file stayed"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_killed_ffmpeg_that_only_streamed_has_no_recording_to_speak_of() {
    let (config, dir) = fake_config(Fake::Hang, "end-stream-only");
    let config = with_stream(OutputConfig {
        record_path: None,
        ..config
    });
    let enc = common::start(&config).unwrap();
    let err = enc
        .finish_with_timeout(Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "ffmpeg did not finish within 0.2 s and was killed"
    );
    let OutputError::Timeout(killed) = err else {
        panic!("{err:?}");
    };
    assert_eq!(killed.stats.recording_end, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_ffmpeg_that_exits_well_is_still_asked_how_its_recording_ends() {
    let cases = [
        (
            "exit-whole",
            Some(whole_recording()),
            RecordingEnd::Complete,
        ),
        (
            "exit-cut",
            Some(b"a show without its index".to_vec()),
            RecordingEnd::Cut,
        ),
        ("exit-empty", None, RecordingEnd::Empty),
    ];
    for (name, written, end) in cases {
        for streams in [false, true] {
            let (config, dir) = fake_config(Fake::ExitWell, name);
            let config = if streams { with_stream(config) } else { config };
            let enc = common::start(&config).unwrap();
            let path = enc.config().record_path.clone().unwrap();
            if let Some(bytes) = &written {
                std::fs::write(&path, bytes).unwrap();
            }
            // While ffmpeg runs nothing can be said of the end.
            assert_eq!(enc.stats().recording_end, None, "{name}");
            let done = enc.finish().unwrap();
            assert_eq!(done.exit_code, Some(0), "{name}: {done:?}");
            assert_eq!(done.recording_end, Some(end.clone()), "{name} {streams}");
            match &written {
                Some(bytes) => assert_eq!(&std::fs::read(&path).unwrap(), bytes, "{name}"),
                None => assert!(!path.exists(), "{name}: the empty file stayed"),
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_recording_that_is_gone_when_ffmpeg_exits_cannot_be_checked() {
    // Moved or renamed during the show: ffmpeg wrote on, wherever it went.
    let (config, dir) = fake_config(Fake::ExitWell, "exit-gone");
    let enc = common::start(&config).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    std::fs::write(&path, whole_recording()).unwrap();
    std::fs::rename(&path, dir.join("elsewhere.mp4")).unwrap();
    let done = enc.finish().unwrap();
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    let end = RecordingEnd::Unknown("the file or its drive is no longer there".into());
    assert_eq!(done.recording_end, Some(end), "{done:?}");
    assert!(!path.exists(), "the finish made a file");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_whose_drive_does_not_answer_holds_a_finish_for_a_second_at_most() {
    let (config, dir) = fake_config(Fake::ExitWell, "exit-hung-drive");
    let enc = common::start(&config).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    // A named pipe that nobody writes to: opening it waits, as a read
    // waits on a drive that went to sleep or a share that stalled.
    std::fs::remove_file(&path).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .finish()
            .unwrap()
            .success()
    );
    // On a thread of its own, so that a finish which waited for the
    // drive would fail this test instead of hanging it.
    let (finished_tx, finished) = channel();
    let finisher = thread::spawn(move || {
        let started = Instant::now();
        let result = enc.finish();
        let _ = finished_tx.send((result, started.elapsed()));
    });
    let answer = finished.recv_timeout(Duration::from_secs(30));
    // Whatever came of it, the drive answers now: opening a pipe for
    // reading and writing never waits, and ends the wait of the check.
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path);
    let (result, took) = answer.expect("the finish waits for the drive");
    finisher.join().unwrap();
    let done = result.unwrap();
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    let end = RecordingEnd::Unknown("its drive did not answer within 1 s".into());
    assert_eq!(done.recording_end, Some(end), "{done:?}");
    // The whole limit was given to the drive, and it was given once.
    assert!(took >= END_CHECK_LIMIT, "{took:?}");
    assert!(took < END_CHECK_LIMIT + Duration::from_secs(15), "{took:?}");
    // What stands at the recording's name is as it was.
    assert!(path.exists(), "the finish removed what it could not read");
    drop(pipe);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_recording_is_read_once_ffmpeg_is_gone_and_not_before() {
    // The stand-in writes its recording a moment after its input ended:
    // a look at the file as soon as ffmpeg was told to end would find
    // the empty file that took the name, and remove it.
    let (config, dir) = fake_config(Fake::EndLate, "end-late");
    let enc = common::start(&config).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    let done = enc.finish().unwrap();
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    assert_eq!(done.recording_end, Some(RecordingEnd::Complete), "{done:?}");
    assert_eq!(std::fs::read(&path).unwrap(), whole_recording());
    std::fs::remove_dir_all(dir).unwrap();

    // The same of an ffmpeg that exits badly once it has written it.
    let (config, dir) = fake_config(Fake::EndLateAndFail, "end-late-and-fail");
    let enc = common::start(&config).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    let err = enc.finish().unwrap_err();
    assert_eq!(
        err.to_string(),
        "ffmpeg exited with exit status: 3: fake ffmpeg failed on purpose; \
         the recording is complete"
    );
    let OutputError::Failed { stats, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(
        stats.recording_end,
        Some(RecordingEnd::Complete),
        "{stats:?}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), whole_recording());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ffmpeg_leads_a_process_group_of_its_own() {
    // A terminal sends its Ctrl-C to every process of the app's group.
    // An ffmpeg in that group would end the encode by itself, with a
    // failure's status, while the app is still finishing it.
    let (config, dir) = fake_config(Fake::Hang, "own-group");
    let enc = common::start(&config).unwrap();
    let group_of = |pid: u32| {
        let out = Command::new("ps")
            .args(["-o", "pgid=", "-p", &pid.to_string()])
            .answer()
            .expect("ps runs");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    let ours = group_of(std::process::id());
    assert!(!ours.is_empty(), "ps does not know this process");
    let theirs = group_of(enc.pid());
    assert_eq!(theirs, enc.pid().to_string());
    assert_ne!(theirs, ours);
    drop(enc);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_ffmpeg_that_only_streamed_and_exits_well_has_no_recording_to_speak_of() {
    let (config, dir) = fake_config(Fake::ExitWell, "exit-stream-only");
    let config = with_stream(OutputConfig {
        record_path: None,
        ..config
    });
    let done = common::start(&config).unwrap().finish().unwrap();
    assert_eq!(done.recording_end, None, "{done:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_ffmpeg_that_exits_badly_says_how_the_recording_ends_too() {
    // A bad exit is not the recording's end: an ffmpeg that was sent a
    // signal of its own finishes the file and exits with a failure.
    let cases = [
        (
            "bad-whole",
            Some(whole_recording()),
            RecordingEnd::Complete,
            "; the recording is complete",
        ),
        (
            "bad-cut",
            Some(b"a show without its index".to_vec()),
            RecordingEnd::Cut,
            "; the end of the recording may be missing",
        ),
        (
            "bad-empty",
            None,
            RecordingEnd::Empty,
            "; nothing was recorded",
        ),
    ];
    for (name, written, end, words) in cases {
        let (config, dir) = fake_config(Fake::Fail, name);
        let enc = common::start(&config).unwrap();
        let path = enc.config().record_path.clone().unwrap();
        if let Some(bytes) = &written {
            std::fs::write(&path, bytes).unwrap();
        }
        let err = enc.finish().unwrap_err();
        assert_eq!(
            err.to_string(),
            format!("ffmpeg exited with exit status: 3: fake ffmpeg failed on purpose{words}"),
            "{name}"
        );
        let OutputError::Failed {
            status,
            last_error,
            stats,
        } = err
        else {
            panic!("{name}: {err:?}");
        };
        assert_eq!(status, "exit status: 3", "{name}");
        assert_eq!(
            last_error.as_deref(),
            Some("fake ffmpeg failed on purpose"),
            "{name}"
        );
        // The statistics are the final ones, with the recording's end.
        assert_eq!(stats.recording_end, Some(end), "{name}");
        assert_eq!(stats.exit_code, Some(3), "{name}: {stats:?}");
        assert!(!stats.ffmpeg_alive, "{name}: {stats:?}");
        assert!(stats.errors_final, "{name}: {stats:?}");
        match written {
            Some(bytes) => assert_eq!(std::fs::read(&path).unwrap(), bytes, "{name}"),
            None => assert!(!path.exists(), "{name}: the empty file stayed"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn an_ffmpeg_that_only_streamed_and_exits_badly_has_no_recording_to_speak_of() {
    let (config, dir) = fake_config(Fake::Fail, "bad-stream-only");
    let config = with_stream(OutputConfig {
        record_path: None,
        ..config
    });
    let err = common::start(&config).unwrap().finish().unwrap_err();
    assert_eq!(
        err.to_string(),
        "ffmpeg exited with exit status: 3: fake ffmpeg failed on purpose"
    );
    let OutputError::Failed { stats, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(stats.recording_end, None, "{stats:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_ffmpeg_gave_up_ends_there_whatever_its_file_ends_with() {
    let (config, dir) = fake_config(Fake::GiveUpAndHang, "end-given-up");
    let enc = common::start(&with_stream(config)).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    // Even an index at its end does not make it the whole show.
    std::fs::write(&path, whole_recording()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while enc.recording_failure().is_none() {
        assert!(Instant::now() < deadline, "never read: {:?}", enc.stats());
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(enc.recording_failure().as_deref(), Some("the disk is full"));
    // Its end is said once ffmpeg is gone, and not before.
    assert_eq!(enc.stats().recording_end, None);
    let err = enc
        .finish_with_timeout(Duration::from_millis(200))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "ffmpeg did not finish within 0.2 s and was killed; \
         the recording had already stopped (the disk is full)"
    );
    let OutputError::Timeout(killed) = err else {
        panic!("{err:?}");
    };
    let end = RecordingEnd::GivenUp("the disk is full".into());
    assert_eq!(killed.stats.recording_end, Some(end));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_given_up_during_the_finish_is_in_the_final_statistics() {
    let (config, dir) = fake_config(Fake::GiveUpAtTheEnd, "end-lost-late");
    let enc = common::start(&with_stream(config)).unwrap();
    for i in 0..10u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
    }
    // While the encode runs ffmpeg has said nothing of the recording:
    // whoever only looks then never learns of it.
    assert_eq!(enc.recording_failure(), None);
    // Not even a whole file makes up for what ffmpeg said of it.
    let path = enc.config().record_path.clone().unwrap();
    std::fs::write(&path, whole_recording()).unwrap();
    let done = enc.finish().unwrap();
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    let end = RecordingEnd::GivenUp("the disk is full".into());
    assert_eq!(done.recording_end, Some(end), "{done:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_notice_that_comes_after_the_exit_is_read_before_the_recording_is_judged() {
    // The exit is seen while the last lines of the log are still on
    // their way: a finish that asked then would take the whole file the
    // test puts there for the recording's end.
    let (config, dir) = fake_config(Fake::GiveUpAfterTheExit, "end-lost-after-exit");
    let enc = common::start(&with_stream(config)).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    std::fs::write(&path, whole_recording()).unwrap();
    let done = enc.finish().unwrap();
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    assert!(done.errors_final, "{done:?}");
    let end = RecordingEnd::GivenUp("the disk is full".into());
    assert_eq!(done.recording_end, Some(end), "{done:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_ffmpeg_said_it_could_not_write_is_not_complete_whatever_its_file_ends_with() {
    // An encode that only records ends at that failure. ffmpeg may close
    // the file with an index all the same: that does not make it whole.
    let (config, dir) = fake_config(Fake::CannotWrite, "cannot-write");
    let enc = common::start(&config).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    std::fs::write(&path, whole_recording()).unwrap();
    let err = enc.finish().unwrap_err();
    assert_eq!(
        err.to_string(),
        "ffmpeg exited with exit status: 1: the recording could not be written: the disk is \
         full; the end of the recording may be missing"
    );
    let OutputError::Failed { stats, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(stats.recording_end, Some(RecordingEnd::Cut), "{stats:?}");
    // The file itself is as it was.
    assert_eq!(std::fs::read(&path).unwrap(), whole_recording());
    std::fs::remove_dir_all(dir).unwrap();
    // Beside a stream those words do not say which destination was
    // refused, and a recording that fails there is given up by a notice
    // of its own: the file's end stands.
    let (config, dir) = fake_config(Fake::CannotWrite, "cannot-write-beside-a-stream");
    let enc = common::start(&with_stream(config)).unwrap();
    let path = enc.config().record_path.clone().unwrap();
    std::fs::write(&path, whole_recording()).unwrap();
    let err = enc.finish().unwrap_err();
    assert!(
        err.to_string().ends_with("; the recording is complete"),
        "{err}"
    );
    let OutputError::Failed { stats, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(
        stats.recording_end,
        Some(RecordingEnd::Complete),
        "{stats:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drop_kills_a_hung_ffmpeg() {
    let (config, dir) = fake_config(Fake::Hang, "hang-drop");
    let enc = common::start(&with_audio(config)).unwrap();
    let pid = enc.pid();
    assert!(common::process_exists(pid));
    assert!(enc.stats().ffmpeg_alive);
    // The recording's name is taken while the encoder lives.
    assert!(dir.join("program.mp4").exists());
    let started = Instant::now();
    drop(enc);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(!common::process_exists(pid), "fake ffmpeg {pid} survived");
    assert!(!dir.join("program.mp4").exists(), "an empty file is left");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn full_queues_drop_and_count_without_blocking() {
    let (config, dir) = fake_config(Fake::Hang, "backpressure");
    let enc = common::start(&with_audio(config)).unwrap();
    let frame = common::frame(320, 180, 0);
    let started = Instant::now();
    let mut dropped = 0;
    for _ in 0..100 {
        if enc.push_video(&frame).unwrap() == Push::Dropped {
            dropped += 1;
        }
    }
    // The fake never connects to the audio input, so its queue fills too.
    let mut audio_dropped = 0;
    for _ in 0..400 {
        if enc.push_audio(&[0.1; 480]).unwrap() == Push::Dropped {
            audio_dropped += 1;
        }
    }
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "pushing blocked"
    );
    let stats = enc.stats();
    assert_eq!(stats.frames_in, 100);
    // A frame is larger than any pipe buffer, so at most a handful get out.
    assert!(dropped >= 90, "only {dropped} dropped");
    assert_eq!(stats.frames_dropped, dropped);
    assert!(audio_dropped >= 100, "only {audio_dropped} audio drops");
    assert_eq!(stats.audio_samples_in, 400 * 480);
    assert_eq!(stats.audio_samples_dropped, audio_dropped * 480);
    assert!(!stats.audio_connected);
    drop(enc);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_encoder_that_dies_is_reported() {
    let (config, dir) = fake_config(Fake::Fail, "fail");
    let enc = common::start(&config).unwrap();
    let frame = common::frame(320, 180, 0);
    let deadline = Instant::now() + Duration::from_secs(10);
    let stopped = loop {
        match enc.push_video(&frame) {
            Err(OutputError::Stopped) => break true,
            Ok(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            other => panic!("expected Stopped, got {other:?}"),
        }
    };
    assert!(stopped);
    let deadline = Instant::now() + Duration::from_secs(10);
    while enc.stats().ffmpeg_alive && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let stats = enc.stats();
    assert!(!stats.ffmpeg_alive);
    assert_eq!(stats.exit_code, Some(3));
    match enc.finish() {
        Err(OutputError::Failed { last_error, .. }) => {
            assert_eq!(last_error.as_deref(), Some("fake ffmpeg failed on purpose"));
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    // Nothing was recorded, so the name the encoder took is free again.
    assert!(!dir.join("program.mp4").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_encoder_that_ends_is_reported_with_all_it_wrote_as_it_ended() {
    let (config, dir) = fake_config(Fake::Refuse, "refuse");
    let enc = common::start(&config).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let stats = loop {
        let stats = enc.stats();
        if !stats.ffmpeg_alive && stats.error_burst.len() == REFUSAL.len() {
            break stats;
        }
        assert!(Instant::now() < deadline, "{stats:?}");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(stats.exit_code, Some(234));
    // The lines as the operator reads them: without the level, in order.
    let lines = REFUSAL.map(|line| line.split_once("] ").unwrap().1);
    assert_eq!(stats.error_burst, lines);
    // The newest line alone says only that something was wrong.
    assert_eq!(stats.last_error.as_deref(), Some(lines[2]));
    let told = lines.join(" / ");
    assert_eq!(stats.ended_on().as_deref(), Some(told.as_str()));
    assert!(told.starts_with("Option thread_queue_size"), "{told}");
    match enc.finish() {
        Err(error @ OutputError::Failed { .. }) => {
            let text = error.to_string();
            assert!(text.starts_with("ffmpeg exited with "), "{text}");
            // It never wrote a byte of its recording.
            let tail = format!(": {told}; nothing was recorded");
            assert!(text.ends_with(&tail), "{text}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_encoder_that_is_killed_is_not_reported_with_the_pipe_it_broke() {
    let (config, dir) = fake_config(Fake::Hang, "killed");
    let enc = common::start(&config).unwrap();
    // The fake reads nothing, so the writer is in the middle of a frame.
    let frame = common::frame(320, 180, 0);
    assert_eq!(enc.push_video(&frame).unwrap(), Push::Queued);
    let killed = std::process::Command::new("kill")
        .args(["-KILL", &enc.pid().to_string()])
        .finish()
        .unwrap();
    assert!(killed.success());
    // Its exit, and the writer's broken pipe, the only error there is.
    let deadline = Instant::now() + Duration::from_secs(10);
    let stats = loop {
        let stats = enc.stats();
        if !stats.ffmpeg_alive && stats.last_error.is_some() {
            break stats;
        }
        assert!(Instant::now() < deadline, "{stats:?}");
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(stats.exit_code, None, "a signal ended it");
    let pipe = stats.last_error.as_deref().unwrap();
    assert!(pipe.starts_with("video pipe: "), "{pipe}");
    // The pipe says only that ffmpeg went: it is not what ffmpeg ended on.
    assert_eq!(stats.error_burst, [""; 0]);
    assert_eq!(stats.ended_on(), None);
    match enc.finish() {
        Err(error @ OutputError::Failed { .. }) => {
            let text = error.to_string();
            assert!(text.starts_with("ffmpeg exited with signal: 9"), "{text}");
            let tail = ": no error output; nothing was recorded";
            assert!(text.ends_with(tail), "{text}");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pushes_are_validated() {
    let (config, dir) = fake_config(Fake::Hang, "validate");
    let enc = common::start(&with_audio(config.clone())).unwrap();
    assert!(matches!(
        enc.push_video(&[0; 16]),
        Err(OutputError::FrameSize {
            expected: 230_400,
            actual: 16
        })
    ));
    let small = VideoFrame::new(
        SourceId("pgm".into()),
        0,
        Duration::ZERO,
        2,
        2,
        Arc::from(vec![0u8; 16]),
    )
    .unwrap();
    assert!(matches!(
        enc.push_frame(&small),
        Err(OutputError::FrameDimensions {
            expected: (320, 180),
            actual: (2, 2)
        })
    ));
    let full = VideoFrame::new(
        SourceId("pgm".into()),
        1,
        Duration::ZERO,
        320,
        180,
        Arc::from(common::frame(320, 180, 1)),
    )
    .unwrap();
    assert!(enc.push_frame(&full).is_ok());
    assert!(matches!(
        enc.push_audio(&[0.0; 3]),
        Err(OutputError::AudioLength {
            len: 3,
            channels: 2
        })
    ));
    assert_eq!(enc.push_audio(&[]).unwrap(), Push::Queued);
    let block = |sample_rate, channels| AudioBlock {
        source: SourceId("mix".into()),
        seq: 0,
        pts: Duration::ZERO,
        sample_rate,
        channels,
        samples: Arc::from(vec![0.0f32; 96]),
    };
    assert!(matches!(
        enc.push_audio_block(&block(44_100, 2)),
        Err(OutputError::AudioFormatMismatch { .. })
    ));
    assert!(enc.push_audio_block(&block(48_000, 2)).is_ok());
    // Only valid pushes are counted.
    let stats = enc.stats();
    assert_eq!(stats.frames_in, 1);
    assert_eq!(stats.audio_samples_in, 96);
    drop(enc);

    let silent = common::start(&OutputConfig {
        record_path: Some(dir.join("silent.mp4")),
        ..config
    })
    .unwrap();
    assert!(matches!(
        silent.push_audio(&[0.0; 2]),
        Err(OutputError::AudioNotConfigured)
    ));
    assert!(matches!(
        silent.push_audio_block(&block(48_000, 2)),
        Err(OutputError::AudioNotConfigured)
    ));
    drop(silent);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repeats_for_skipped_ticks_are_owed_up_to_the_debt_cap() {
    let (config, dir) = fake_config(Fake::Hang, "repeats");
    let enc = common::start(&config).unwrap();
    assert_eq!(enc.repeat_frames(0), 0);
    assert_eq!(enc.repeat_frames(12), 12);
    // Ten seconds of video at 30 fps at most, whatever was owed before.
    assert_eq!(enc.repeat_frames(u64::MAX), 300 - 12);
    assert_eq!(enc.repeat_frames(1), 0);
    let stats = enc.stats();
    assert_eq!((stats.frames_dropped, stats.frames_in), (0, 0), "{stats:?}");
    drop(enc);
    std::fs::remove_dir_all(dir).unwrap();
}
