//! A recording session through the engine runtime: start, run, stop and
//! check the file; a stream that cannot connect beside it; and an ffmpeg
//! that is killed in the middle of a show and started again by the
//! engine. Skipped when ffmpeg is not installed.

mod common;

use std::net::TcpListener;

use ac_core::ShotId;
use ac_engine::{CommandError, CommandReply, EngineCommand, OutputState};
use ac_output::StreamState;
use ac_proc::Guarded;

use common::{WAIT, have, start, studio, temp_path};

#[test]
fn a_recording_session_writes_a_playable_file() {
    if !have("ffmpeg") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let path = temp_path("program.mp4");
    let engine = start(studio(1));
    let h = engine.handle();
    let wide = ShotId("stage/wide".into());
    h.wait_until(WAIT, |s| s.shot(&wide).is_some_and(|v| v.available))
        .expect("the source delivers frames");
    h.send(EngineCommand::SetPreview {
        shot: ShotId("stage/wide".into()),
    })
    .unwrap();
    h.send(EngineCommand::Cut {
        preview: Some(ShotId("stage/wide".into())),
    })
    .unwrap();
    assert_eq!(
        h.send(EngineCommand::StartOutput {
            rtmp_url: None,
            record_path: Some(path.clone()),
        }),
        Ok(CommandReply::OutputStarting)
    );
    assert_eq!(
        h.send(EngineCommand::StartOutput {
            rtmp_url: None,
            record_path: Some(temp_path("second.mp4")),
        }),
        Err(CommandError::OutputBusy("starting"))
    );
    let running = h
        .wait_until(WAIT, |s| s.output.state == OutputState::Running)
        .expect("the encoder starts");
    let frames = running.output.frames_pushed;
    h.wait_until(WAIT, |s| s.output.frames_pushed >= frames + 60)
        .expect("frames reach the encoder");
    assert_eq!(
        h.send(EngineCommand::StopOutput),
        Ok(CommandReply::OutputStopping)
    );
    let done = h
        .wait_until(WAIT, |s| {
            !matches!(s.output.state, OutputState::Stopping | OutputState::Running)
        })
        .expect("the encoder finishes");
    assert_eq!(
        done.output.state,
        OutputState::Finished,
        "{:?}",
        done.output
    );
    let stats = done.output.stats.as_ref().expect("final stats");
    assert!(stats.frames_written >= 60, "{stats:?}");
    assert!(!stats.ffmpeg_alive);
    assert_eq!(stats.exit_code, Some(0));
    engine.shutdown().unwrap();

    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    assert!(size > 0, "{} is empty", path.display());
    if have("ffprobe") {
        let out = std::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=codec_name,width,height",
                "-of",
                "csv=p=0",
            ])
            .arg(&path)
            .answer()
            .expect("ffprobe runs");
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(text.trim(), "h264,320,180", "ffprobe: {text}");
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_stream_outage_shows_in_the_view_and_leaves_the_session_running() {
    if !have("ffmpeg") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let path = temp_path("streamed.mp4");
    // A loopback port that was free a moment ago refuses the connection, so
    // the stream reconnects while the recording goes on.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let engine = start(studio(1));
    let h = engine.handle();
    h.send(EngineCommand::StartOutput {
        rtmp_url: Some(format!("rtmp://127.0.0.1:{port}/live/engine-test-key")),
        record_path: Some(path.clone()),
    })
    .unwrap();
    let stream_state = |s: &ac_engine::EngineSnapshot| {
        s.output
            .stats
            .as_ref()
            .and_then(|st| st.stream)
            .map(|st| st.state)
    };
    let out = h
        .wait_until(WAIT, |s| {
            matches!(stream_state(s), Some(StreamState::Reconnecting { .. }))
        })
        .expect("the refused stream reconnects");
    assert_eq!(out.output.state, OutputState::Running, "{:?}", out.output);
    let stats = out.output.stats.as_ref().unwrap();
    assert!(stats.stream.unwrap().outages >= 1, "{stats:?}");
    let err = stats.last_error.as_deref().expect("the outage is reported");
    assert!(!err.contains("engine-test-key"), "key leaked: {err}");
    let url = out.output.rtmp_url.as_deref().unwrap();
    assert!(!url.contains("engine-test-key"), "key shown: {url}");

    h.send(EngineCommand::StopOutput).unwrap();
    let done = h
        .wait_until(WAIT, |s| {
            !matches!(s.output.state, OutputState::Stopping | OutputState::Running)
        })
        .expect("the encoder finishes");
    assert_eq!(
        done.output.state,
        OutputState::Finished,
        "{:?}",
        done.output
    );
    assert_eq!(stream_state(&done), Some(StreamState::Down));
    engine.shutdown().unwrap();
    assert!(std::fs::metadata(&path).is_ok_and(|m| m.len() > 0));
    let _ = std::fs::remove_file(&path);
}

/// The process ids whose command line names `path`: the ffmpeg this
/// test's engine started for that recording, and nothing else, since the
/// path is unique to the test.
#[cfg(unix)]
fn encoders_of(path: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("pgrep")
        .arg("-f")
        .arg(path)
        .answer()
        .expect("pgrep runs");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// True when ffprobe finds the test's H.264 picture in the file at `path`.
#[cfg(unix)]
fn plays(path: &std::path::Path) -> bool {
    let out = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=codec_name,width,height"])
        .args(["-of", "csv=p=0"])
        .arg(path)
        .answer()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&out.stdout).trim() == "h264,320,180"
}

#[cfg(unix)]
#[test]
fn an_ffmpeg_killed_mid_show_is_started_again_and_records_on() {
    if !have("ffmpeg") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let path = temp_path("killed.mp4");
    let second = ac_output::record_path::numbered(&path, 2);
    let engine = start(studio(1));
    let h = engine.handle();
    h.send(EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(path.clone()),
    })
    .unwrap();
    // On air for longer than a start needs to count as a show under way
    // (five seconds of engine time): six seconds of frames.
    h.wait_until(WAIT, |s| {
        s.output.state == OutputState::Running && s.output.frames_pushed >= 180
    })
    .expect("the encoder runs");
    let pids = encoders_of(&path);
    assert_eq!(pids.len(), 1, "one ffmpeg records to the path: {pids:?}");
    // As a crash or an out-of-memory kill would end it.
    let killed = std::process::Command::new("kill")
        .args(["-KILL", &pids[0]])
        .finish()
        .expect("kill runs");
    assert!(killed.success());
    let planned = h
        .wait_until(WAIT, |s| s.output.restart.is_some())
        .expect("the engine plans a restart");
    let planned = planned.output.restart.as_ref().unwrap();
    assert_eq!(planned.attempt, 1, "{planned:?}");
    // A new ffmpeg, a second or so of engine time later, takes frames.
    let again = h
        .wait_until(WAIT, |s| {
            s.output.state == OutputState::Running
                && s.output.restart.is_some()
                && s.output.frames_pushed >= 60
                && s.output.stats.as_ref().is_some_and(|st| st.ffmpeg_alive)
        })
        .expect("the encoder is started again");
    let now = again.output.record_path.clone().expect("it records");
    // The first file keeps its name when ffmpeg had put any of it on
    // disk, and the new recording is then the numbered one beside it; a
    // file nothing was written to gives its name back.
    assert!(now == second || now == path, "{}", now.display());
    let first = (now == second).then(|| std::fs::read(&path).expect("the first file is kept"));
    assert_eq!(encoders_of(&now).len(), 1, "one ffmpeg again");
    assert_eq!(
        h.send(EngineCommand::StopOutput),
        Ok(CommandReply::OutputStopping)
    );
    let done = h
        .wait_until(WAIT, |s| {
            !matches!(s.output.state, OutputState::Stopping | OutputState::Running)
        })
        .expect("the encoder finishes");
    assert_eq!(
        done.output.state,
        OutputState::Finished,
        "{:?}",
        done.output
    );
    assert_eq!(done.output.restart, None, "stopped by the operator");
    engine.shutdown().unwrap();
    assert!(encoders_of(&path).is_empty() && encoders_of(&second).is_empty());
    // The restart left what the first ffmpeg had written alone (whether
    // a killed recording plays is ac-output's test: this small picture
    // leaves too little on disk for that).
    if let Some(first) = first {
        assert!(!first.is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), first);
    }
    if have("ffprobe") {
        assert!(plays(&now), "{} does not play", now.display());
    }
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&second);
}
