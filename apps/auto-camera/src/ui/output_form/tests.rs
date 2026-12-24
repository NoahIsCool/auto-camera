//! Tests of the output form: what Start sends, and that a real engine
//! takes a cleared field as "no such destination".

use std::time::Duration;

use ac_engine::{Engine, EngineOptions, MonitorSettings, OutputState, StudioConfig};
use ac_sources::SourceConfig;

use super::*;
use crate::testing::temp_path;

#[test]
fn the_output_form_needs_a_valid_destination() {
    let mut form = OutputForm::new(None, None);
    assert_eq!(form.command(), Err("give an RTMP URL or a recording path"));
    form.rtmp_url = "  ".into();
    assert!(form.command().is_err(), "blanks are not a destination");
    form.record_path = " /tmp/show.mp4 ".into();
    assert_eq!(
        form.command(),
        Ok(EngineCommand::StartOutput {
            rtmp_url: Some(String::new()),
            record_path: Some("/tmp/show.mp4".into())
        })
    );
    form.rtmp_url = "http://example.com/live".into();
    assert!(form.command().is_err());
    form.rtmp_url = " rtmp://example.com/app/key ".into();
    form.record_path.clear();
    assert_eq!(
        form.command(),
        Ok(EngineCommand::StartOutput {
            rtmp_url: Some("rtmp://example.com/app/key".into()),
            record_path: Some(PathBuf::new())
        })
    );
    let pre = OutputForm::new(Some("rtmp://a/b"), Some(Path::new("x.mp4")));
    assert_eq!(
        (pre.rtmp_url.as_str(), pre.record_path.as_str()),
        ("rtmp://a/b", "x.mp4")
    );
}

#[test]
fn the_form_is_printed_without_its_stream_key() {
    let form = OutputForm::new(
        Some("rtmp://example.com/app/sk-4242"),
        Some(Path::new("x.mp4")),
    );
    let printed = format!("{form:?}");
    assert!(!printed.contains("sk-4242"), "{printed}");
    assert!(printed.contains("<hidden>") && printed.contains("x.mp4"));
    // Anything typed there may be a key, address or not.
    let typed = OutputForm {
        rtmp_url: "sk-4242".into(),
        ..OutputForm::default()
    };
    assert!(!format!("{typed:?}").contains("sk-4242"));
    assert!(!format!("{:?}", OutputForm::default()).contains("<hidden>"));
}

#[test]
fn a_cleared_field_is_not_filled_in_from_the_studio_by_the_engine() {
    let dir = temp_path("output-form");
    std::fs::create_dir_all(&dir).unwrap();
    let mut config = StudioConfig::with_source(
        "stage",
        SourceConfig::Synthetic {
            width: 160,
            height: 90,
            fps: 30.0,
            subjects: 1,
        },
    );
    config.output.width = 160;
    config.output.height = 90;
    config.monitors = MonitorSettings::disabled();
    // The studio has both destinations; no encoder can start, so nothing
    // is streamed or written whatever the engine decides.
    config.output.rtmp_url = Some("rtmp://127.0.0.1:9/app/configured-key".into());
    config.output.record_path = Some(dir.join("configured.mp4"));
    config.output.ffmpeg = dir.join("no-such-ffmpeg");
    let engine = Engine::start_with(config.clone(), EngineOptions::default()).unwrap();
    let handle = engine.handle();
    let mut form = OutputForm::new(
        config.output.rtmp_url.as_deref(),
        config.output.record_path.as_deref(),
    );
    assert!(form.rtmp_url.ends_with("configured-key"));

    // A record-only rehearsal: the operator empties Stream.
    form.rtmp_url.clear();
    form.record_path = dir.join("rehearsal.mp4").display().to_string();
    handle.send(form.command().unwrap()).unwrap();
    let started = |s: &ac_engine::EngineSnapshot| s.output.record_path.is_some();
    let snap = handle.wait_until(Duration::from_secs(10), started).unwrap();
    assert_eq!(snap.output.rtmp_url, None, "the cleared field streamed");
    assert_eq!(snap.output.record_path, Some(dir.join("rehearsal.mp4")));

    // A stream-only start: the operator empties Record.
    let failed = |s: &ac_engine::EngineSnapshot| matches!(s.output.state, OutputState::Failed(_));
    handle.wait_until(Duration::from_secs(10), failed).unwrap();
    form.rtmp_url = "rtmp://127.0.0.1:9/app/typed-key".into();
    form.record_path.clear();
    handle.send(form.command().unwrap()).unwrap();
    let restarted = |s: &ac_engine::EngineSnapshot| s.output.rtmp_url.is_some();
    let snap = handle
        .wait_until(Duration::from_secs(10), restarted)
        .unwrap();
    assert_eq!(snap.output.record_path, None, "the cleared field recorded");
    assert!(
        snap.output
            .rtmp_url
            .as_deref()
            .is_some_and(|u| !u.contains("typed-key")),
        "the snapshot redacts the key: {:?}",
        snap.output.rtmp_url
    );
    engine.shutdown().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
