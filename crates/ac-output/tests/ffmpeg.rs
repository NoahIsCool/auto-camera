//! End-to-end encodes with the real ffmpeg, verified with ffprobe.
//!
//! Every test returns early (passing) when ffmpeg with libx264 or ffprobe is
//! not installed, so the suite needs no media tooling to pass; with the
//! tools present they prove the command line, the transports and the
//! lifecycle against the actual encoder, a kill in the middle of a
//! recording included. No network is used: the RTMP test targets a closed
//! loopback port.
//!
//! They also hold the ffmpeg at hand to what `ac_output::recording_end`
//! reads a recording's end from: one that ffmpeg finished ends with its
//! fragment index, alone and beside a stream, and one whose ffmpeg was
//! killed does not. An ffmpeg that stopped writing that index would make
//! every killed finish report a recording that may lack its end, and
//! these are the tests that would say so first.

mod common;

use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use ac_output::recording_end::end_of;
use ac_output::{
    AudioFormat, Encoder, EncoderChoice, OutputConfig, OutputError, RecordingEnd, StreamState,
};
use ac_proc::Guarded;

/// A small 30 fps libx264 config recording to `path`.
fn small(path: std::path::PathBuf) -> OutputConfig {
    OutputConfig {
        width: 320,
        height: 180,
        fps: 30,
        video_bitrate_kbps: 800,
        keyframe_seconds: 1,
        encoder: Encoder::Libx264,
        record_path: Some(path),
        ..OutputConfig::default()
    }
}

#[test]
fn encodes_frames_and_sine_to_a_playable_fragmented_mp4() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("mp4");
    // Quote and space exercise the tee escaping.
    let path = dir.join("it's the program.mp4");
    let audio = AudioFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let config = OutputConfig {
        audio: Some(audio),
        audio_bitrate_kbps: 128,
        ..small(path.clone())
    };
    let enc = common::start(&config).unwrap();
    assert_eq!(enc.encoder(), EncoderChoice::Libx264);
    let sine = common::sine(48_000, 2, 440.0, 1.0);
    let per_frame = 48_000 / 30 * 2;
    // As fast as possible: drops are expected and must be repaid exactly.
    for i in 0..60u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        let start = i as usize * per_frame;
        if let Some(block) = sine.get(start..start + per_frame) {
            enc.push_audio(block).unwrap();
        }
    }
    let stats = enc.finish().unwrap();
    assert_eq!(stats.frames_in, 60);
    assert_eq!(stats.frames_written, 60, "{stats:?}");
    assert_eq!(
        stats.frames_written - stats.frames_repeated + stats.frames_dropped,
        60
    );
    assert_eq!(stats.audio_samples_written, 96_000, "{stats:?}");
    assert!(stats.audio_connected);
    assert!(!stats.ffmpeg_alive);
    assert_eq!(stats.exit_code, Some(0));
    assert_eq!(stats.stream, None, "the encode only records");
    assert!(stats.progress.ended, "{stats:?}");
    assert_eq!(stats.progress.frame, 60);
    assert!(
        stats.progress.bitrate_kbps.is_some_and(|b| b > 0.0),
        "{stats:?}"
    );

    let video = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,width,height,pix_fmt,color_space,color_primaries,\
             color_transfer,color_range,has_b_frames,nb_read_frames,duration",
        ],
    );
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(
        (video["width"].as_str(), video["height"].as_str()),
        ("320", "180")
    );
    assert_eq!(video["pix_fmt"], "yuv420p");
    for key in ["color_space", "color_primaries", "color_transfer"] {
        assert_eq!(video[key], "bt709", "{key}");
    }
    assert_eq!(video["color_range"], "tv");
    assert_eq!(video["has_b_frames"], "0");
    assert_eq!(video["nb_read_frames"], "60");
    let vdur = common::num(&video, "duration");
    assert!((1.95..2.1).contains(&vdur), "video duration {vdur}");

    // keyframe_seconds = 1 at 30 fps: keyframes at frames 0 and 30.
    let keys = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-skip_frame",
            "nokey",
            "-count_frames",
            "-show_entries",
            "stream=nb_read_frames",
        ],
    );
    assert_eq!(keys["nb_read_frames"], "2");

    let sound = common::probe(
        &path,
        &[
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,sample_rate,channels,duration",
        ],
    );
    assert_eq!(sound["codec_name"], "aac");
    assert_eq!(sound["sample_rate"], "48000");
    assert_eq!(sound["channels"], "2");
    let adur = common::num(&sound, "duration");
    assert!((0.95..1.1).contains(&adur), "audio duration {adur}");

    let format = common::probe(&path, &["-show_entries", "format=duration"]);
    let fdur = common::num(&format, "duration");
    assert!((1.95..2.1).contains(&fdur), "format duration {fdur}");
    // Fragmented MP4: movie fragments, so a crash keeps what was written.
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.windows(4).any(|w| w == b"moof"), "no moof box");
    // And it ends with the index of its fragments, which ffmpeg writes
    // last: the mark of a recording that was finished.
    assert_eq!(end_of(&path), RecordingEnd::Complete);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repeated_frames_for_skipped_ticks_keep_the_timeline() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("repeats");
    let path = dir.join("program.mp4");
    let enc = common::start(&small(path.clone())).unwrap();
    for i in 0..30u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
    }
    // The caller skipped 15 ticks: they are owed, then 15 more frames.
    assert_eq!(enc.repeat_frames(15), 15);
    for i in 30..45u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
    }
    let stats = enc.finish().unwrap();
    // Dropped frames are repaid too, so the count is exact either way.
    assert_eq!(stats.frames_written, 60, "{stats:?}");
    assert_eq!(
        stats.frames_repeated,
        stats.frames_dropped + 15,
        "{stats:?}"
    );
    let video = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=nb_read_frames",
        ],
    );
    assert_eq!(video["nb_read_frames"], "60");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_test_encode_tells_working_encoders_apart() {
    if !common::have_ffmpeg() {
        return;
    }
    let ffmpeg = std::path::Path::new("ffmpeg");
    assert!(ac_output::encoder_works(ffmpeg, EncoderChoice::Libx264));
    // Off macOS, Auto never tries VideoToolbox.
    if !cfg!(target_os = "macos") {
        assert_eq!(
            ac_output::detect_encoder(ffmpeg, Encoder::Auto).unwrap(),
            EncoderChoice::Libx264
        );
    }
}

/// A real VideoToolbox encode, when this Mac can open a session (hosted
/// runners and virtual machines usually cannot: then Auto must have fallen
/// back to libx264, which is checked instead).
#[cfg(target_os = "macos")]
#[test]
fn videotoolbox_encodes_a_playable_file_when_it_can() {
    if !common::have_ffmpeg() {
        return;
    }
    let ffmpeg = std::path::Path::new("ffmpeg");
    let auto = ac_output::detect_encoder(ffmpeg, Encoder::Auto).unwrap();
    if !ac_output::encoder_works(ffmpeg, EncoderChoice::VideoToolbox) {
        eprintln!("skipping: VideoToolbox cannot open a session here");
        assert_eq!(auto, EncoderChoice::Libx264);
        return;
    }
    assert_eq!(auto, EncoderChoice::VideoToolbox);
    let dir = common::scratch_dir("vt");
    let path = dir.join("program.mp4");
    let config = OutputConfig {
        encoder: Encoder::VideoToolbox,
        ..small(path.clone())
    };
    let enc = common::start(&config).unwrap();
    assert_eq!(enc.encoder(), EncoderChoice::VideoToolbox);
    for i in 0..30u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    let stats = enc.finish().unwrap();
    assert_eq!(stats.frames_written, 30, "{stats:?}");
    let video = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height",
        ],
    );
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["width"], "320");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unreachable_rtmp_does_not_stop_the_recording() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("rtmp");
    let path = dir.join("program.mp4");
    // A port that was just free: connections to it are refused.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let config = OutputConfig {
        rtmp_url: Some(format!("rtmp://127.0.0.1:{port}/live/test-stream-key")),
        ..small(path.clone())
    };
    let enc = common::start(&config).unwrap();
    for i in 0..45u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    let stats = enc.finish().unwrap();
    assert_eq!(stats.frames_written, 45);
    assert_eq!(stats.recording_end, Some(RecordingEnd::Complete));
    let err = stats.last_error.expect("the RTMP failure is reported");
    assert!(!err.contains("test-stream-key"), "key leaked: {err}");
    let stream = stats.stream.expect("the encode streamed");
    assert_eq!(stream.state, StreamState::Down, "ffmpeg has exited");
    assert!(stream.outages >= 1, "{stream:?}");
    assert_eq!(stream.reconnects, 0, "{stream:?}");

    let video = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,nb_read_frames",
        ],
    );
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["nb_read_frames"], "45");
    // Finished like a recording without a stream, through its own queue.
    assert_eq!(end_of(&path), RecordingEnd::Complete);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn finish_reports_progress_and_leaves_no_child() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("finish");
    let enc = common::start(&small(dir.join("program.mp4"))).unwrap();
    let pid = enc.pid();
    assert!(common::process_exists(pid));
    // Real-time pacing until ffmpeg has published a progress report.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut i = 0;
    let stats = loop {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        i += 1;
        thread::sleep(Duration::from_millis(33));
        let stats = enc.stats();
        if stats.progress.frame > 0 || Instant::now() > deadline {
            break stats;
        }
    };
    assert!(stats.ffmpeg_alive, "{stats:?}");
    assert_eq!(stats.exit_code, None);
    assert!(stats.progress.frame > 0, "no progress report: {stats:?}");
    assert!(stats.progress.out_time.is_some());
    let done = enc.finish().unwrap();
    assert_eq!(done.frames_written, u64::from(i));
    assert!(!common::process_exists(pid), "ffmpeg {pid} still running");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dropping_a_running_encoder_kills_ffmpeg() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("drop");
    let config = OutputConfig {
        audio: Some(AudioFormat {
            sample_rate: 48_000,
            channels: 1,
        }),
        ..small(dir.join("program.mp4"))
    };
    let enc = common::start(&config).unwrap();
    let pid = enc.pid();
    for i in 0..5u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        enc.push_audio(&vec![0.0; 1600]).unwrap();
    }
    drop(enc);
    assert!(!common::process_exists(pid), "ffmpeg {pid} still running");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Records noise to a scratch directory named `name`, also streaming to
/// `rtmp_url` if there is one, kills ffmpeg once a megabyte is on the
/// disk, and checks that what was written plays.
#[cfg(unix)]
fn kill_mid_recording(name: &str, rtmp_url: Option<String>) {
    let dir = common::scratch_dir(name);
    let path = dir.join("program.mp4");
    // Noise at a show's kind of bitrate: megabytes reach the disk within
    // seconds, as they do in a real recording (ffmpeg writes a file in
    // pieces of 256 KiB, so a trickle would still be in its buffer).
    let enc = common::start(&OutputConfig {
        video_bitrate_kbps: 4000,
        rtmp_url,
        ..small(path.clone())
    })
    .unwrap();
    let on_disk = || std::fs::metadata(&path).map_or(0, |m| m.len());
    let mut feed = common::Feed::of(&enc, common::noise);
    feed.until(Duration::from_secs(30), |_| on_disk() > 1_000_000)
        .unwrap_or_else(|| panic!("nothing reaches the disk: {:?}", enc.stats()));
    // As a crash or an out-of-memory kill ends it: no chance to close the
    // file.
    let killed = std::process::Command::new("kill")
        .args(["-KILL", &enc.pid().to_string()])
        .finish()
        .unwrap();
    assert!(killed.success());
    let deadline = Instant::now() + Duration::from_secs(10);
    while enc.stats().ffmpeg_alive {
        assert!(Instant::now() < deadline, "ffmpeg survives the kill");
        thread::sleep(Duration::from_millis(10));
    }
    let size = on_disk();
    let err = enc.finish().unwrap_err();
    // It has no end: the index that closes a finished recording was
    // never written, and the error says so.
    let text = err.to_string();
    let tail = "; the end of the recording may be missing";
    assert!(text.ends_with(tail), "{text}");
    let OutputError::Failed { stats, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(stats.recording_end, Some(RecordingEnd::Cut), "{stats:?}");
    assert_eq!(end_of(&path), RecordingEnd::Cut);
    // The file is what it was, and it plays: at least a second of it.
    assert_eq!(on_disk(), size);
    let video = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,nb_read_frames",
        ],
    );
    assert_eq!(video["codec_name"], "h264");
    let frames = common::num(&video, "nb_read_frames");
    assert!(frames >= 30.0, "{frames} frames survive");
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_killed_ffmpeg_leaves_what_it_had_written_playable() {
    if !common::have_ffmpeg() {
        return;
    }
    kill_mid_recording("killed", None);
}

#[cfg(unix)]
#[test]
fn a_killed_ffmpeg_leaves_a_recording_beside_a_stream_playable_too() {
    if !common::have_ffmpeg() {
        return;
    }
    // Beside a stream the recording is written by a thread of its own,
    // from a queue (see `ac_output::args`); the stream goes nowhere here.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = format!("rtmp://127.0.0.1:{port}/live/test-stream-key");
    kill_mid_recording("killed-streaming", Some(url));
}

#[test]
fn existing_recordings_are_never_overwritten() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("exists");
    let path = dir.join("program.mp4");
    std::fs::write(&path, b"yesterday's service").unwrap();
    // The name is taken: no refusal, the recording goes beside it.
    let enc = common::start(&small(path.clone())).unwrap();
    let second = dir.join("program-2.mp4");
    assert_eq!(enc.config().record_path.as_deref(), Some(second.as_path()));
    for i in 0..15u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
    }
    // A second encoder while the first still runs takes the next name.
    let other = common::start(&small(path.clone())).unwrap();
    let third = dir.join("program-3.mp4");
    assert_eq!(other.config().record_path.as_deref(), Some(third.as_path()));
    other.push_video(&common::frame(320, 180, 0)).unwrap();
    other.finish().unwrap();
    enc.finish().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"yesterday's service");
    let video = common::probe(
        &second,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=nb_read_frames",
        ],
    );
    assert_eq!(video["nb_read_frames"], "15");
    assert!(std::fs::metadata(&third).unwrap().len() > 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_recording_folder_is_made_and_an_unusable_one_is_reported() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("folder");
    let path = dir.join("shows/tonight/program.mp4");
    let enc = common::start(&small(path.clone())).unwrap();
    assert_eq!(enc.config().record_path.as_deref(), Some(path.as_path()));
    enc.push_video(&common::frame(320, 180, 0)).unwrap();
    enc.finish().unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() > 0);

    // A file where the folder would be: said plainly, and ffmpeg never runs.
    let blocked = dir.join("shows/tonight/program.mp4/inside.mp4");
    let err = common::start(&small(blocked)).unwrap_err();
    assert!(
        matches!(&err, OutputError::Recording(m) if m.starts_with("cannot create the folder ")),
        "{err:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// How long the show goes on after ffmpeg was interrupted before it is
/// ended: time enough for an ffmpeg that ends on the signal to have
/// done so on a quiet machine, and all that one which takes no notice
/// of it costs this test ([`interrupt_mid_recording`]).
#[cfg(unix)]
const HEARD: Duration = Duration::from_secs(3);

/// Records noise to a scratch directory named `name`, also streaming to
/// `rtmp_url` if there is one, interrupts ffmpeg once a megabyte is on
/// the disk, and checks what the finish says of the recording. Returns
/// the finish's error as the operator reads it.
///
/// Releases of ffmpeg differ in what the signal does. Most look for it
/// between two frames: they finish their file and exit at once. Releases
/// 7.0 to 7.1.1, and 8.0, look for it only where they read their
/// terminal, which the app's ffmpeg is told not to (`-nostdin`): they go
/// on for as long as the show does and finish their file when it ends.
/// Both then exit with a failure's status, and the finish must say the
/// same of both, so the show here goes on for [`HEARD`] at most and is
/// ended whether ffmpeg is still there or not. An ffmpeg that went on
/// must have recorded what it was given meanwhile.
#[cfg(unix)]
fn interrupt_mid_recording(name: &str, rtmp_url: Option<String>) -> String {
    let dir = common::scratch_dir(name);
    let path = dir.join("program.mp4");
    let enc = common::start(&OutputConfig {
        video_bitrate_kbps: 4000,
        rtmp_url,
        ..small(path.clone())
    })
    .unwrap();
    let on_disk = || std::fs::metadata(&path).map_or(0, |m| m.len());
    let mut feed = common::Feed::of(&enc, common::noise);
    feed.until(Duration::from_secs(30), |_| on_disk() > 1_000_000)
        .unwrap_or_else(|| panic!("nothing reaches the disk: {:?}", enc.stats()));
    // As `killall -INT ffmpeg` ends it, or a terminal's Ctrl-C would if
    // ffmpeg were in the app's process group: ffmpeg takes the signal
    // for a request to end, finishes its file, and exits with a
    // failure's status all the same.
    let sent = std::process::Command::new("kill")
        .args(["-INT", &enc.pid().to_string()])
        .finish()
        .unwrap();
    assert!(sent.success());
    // The show goes on: until ffmpeg has exited, from when on it takes
    // no more, or for as long as an ffmpeg that heard the signal needs.
    let sent_at = (Instant::now(), feed.frames);
    while enc.stats().ffmpeg_alive && sent_at.0.elapsed() < HEARD {
        if feed.push().is_err() {
            thread::sleep(Duration::from_millis(10));
        }
    }
    let went_on = enc.stats().ffmpeg_alive;
    let after = feed.frames - sent_at.1;
    if went_on {
        eprintln!("note: this ffmpeg took no notice of the signal; it ends with the show");
    }
    let err = enc.finish().unwrap_err();
    let text = err.to_string();
    let OutputError::Failed { stats, .. } = err else {
        panic!("{err:?}");
    };
    assert_eq!(stats.exit_code, Some(255), "{stats:?}");
    assert_eq!(
        stats.recording_end,
        Some(RecordingEnd::Complete),
        "{stats:?}"
    );
    assert_eq!(end_of(&path), RecordingEnd::Complete);
    // And it plays to its end: every frame ffmpeg had encoded.
    let video = common::probe(
        &path,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,nb_read_frames",
        ],
    );
    assert_eq!(video["codec_name"], "h264");
    let frames = common::num(&video, "nb_read_frames");
    assert!(frames >= 30.0, "{frames} frames");
    if went_on {
        // Nothing of the show is missing, then: the frames from after
        // the signal are in the file with those from before it.
        assert!(after >= 30, "the show went on for {after} frames");
        assert!(
            frames >= stats.frames_written as f64 - 1.0,
            "{frames} of the {} frames written, {after} pushed after the signal: {stats:?}",
            stats.frames_written
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
    text
}

#[cfg(unix)]
#[test]
fn an_interrupted_ffmpeg_exits_badly_over_a_recording_it_finished() {
    if !common::have_ffmpeg() {
        return;
    }
    // ffmpeg calls it no error, and the recording is what was asked.
    assert_eq!(
        interrupt_mid_recording("interrupted", None),
        "ffmpeg exited with exit status: 255: no error output; the recording is complete"
    );
    // Beside a stream too: the recording is closed before the stream.
    // What ffmpeg ended on is then what the stream's attempts wrote, to a
    // port that was just free and refuses them.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let url = format!("rtmp://127.0.0.1:{port}/live/test-stream-key");
    let text = interrupt_mid_recording("interrupted-streaming", Some(url));
    assert!(
        text.starts_with("ffmpeg exited with exit status: 255: "),
        "{text}"
    );
    assert!(text.ends_with("; the recording is complete"), "{text}");
    assert!(!text.contains("test-stream-key"), "{text}");
}

#[test]
fn an_encode_ended_before_its_first_frame_or_just_after_it_leaves_a_finished_recording() {
    if !common::have_ffmpeg() {
        return;
    }
    // What a session comes to that the operator stops as soon as they
    // have started it. ffmpeg finishes the file all the same, so such a
    // session is not taken for one whose recording lost its end.
    for frames in [0u32, 1, 2] {
        for streams in [false, true] {
            let dir = common::scratch_dir(&format!("short-{frames}-{streams}"));
            let path = dir.join("program.mp4");
            // A port that was just free: connections to it are refused.
            let port = TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port();
            let config = OutputConfig {
                rtmp_url: streams.then(|| format!("rtmp://127.0.0.1:{port}/live/a-key")),
                ..small(path.clone())
            };
            let enc = common::start(&config).unwrap();
            for i in 0..frames {
                enc.push_video(&common::frame(320, 180, i)).unwrap();
            }
            let done = enc.finish().unwrap();
            let case = format!("{frames} frames, stream {streams}: {done:?}");
            assert_eq!(done.exit_code, Some(0), "{case}");
            assert_eq!(done.frames_written, u64::from(frames), "{case}");
            assert_eq!(done.recording_end, Some(RecordingEnd::Complete), "{case}");
            assert_eq!(end_of(&path), RecordingEnd::Complete, "{case}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
