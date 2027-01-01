//! Unit tests for the encoder paths that fail before or without ffmpeg
//! (the real encodes live in `tests/ffmpeg.rs` and `tests/lifecycle.rs`),
//! in `hung_drive` for an encoder whose recording's drive does not
//! answer, which needs the crate's own seam for the size function, in
//! `exit` for who tells the error record that ffmpeg is gone, which needs
//! a look at the record, and in `settled` for the one call a finish makes
//! to the recording's drive, which needs the finish taken apart.

use super::*;

#[cfg(unix)]
mod exit;
#[cfg(unix)]
mod hung_drive;
#[cfg(unix)]
mod settled;

/// A config whose ffmpeg cannot exist, for paths that fail before spawn.
fn config() -> OutputConfig {
    OutputConfig {
        ffmpeg: "/nonexistent/ffmpeg-for-ac-output-tests".into(),
        record_path: Some(std::env::temp_dir().join("ac-output-never-written.mp4")),
        ..OutputConfig::default()
    }
}

#[test]
fn handle_is_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<ProgramEncoder>();
}

#[test]
fn start_validates_before_spawning() {
    let err = ProgramEncoder::start(OutputConfig {
        width: 641,
        ..config()
    })
    .unwrap_err();
    assert!(matches!(err, OutputError::InvalidConfig(_)), "{err:?}");
}

#[test]
fn start_reports_missing_ffmpeg() {
    let err = ProgramEncoder::start(config()).unwrap_err();
    assert!(
        matches!(&err, OutputError::FfmpegNotFound(p) if p == &config().ffmpeg),
        "{err:?}"
    );
    let err = detect_encoder(&config().ffmpeg, Encoder::Auto).unwrap_err();
    assert!(matches!(err, OutputError::FfmpegNotFound(_)), "{err:?}");
}

#[test]
fn a_question_without_an_answer_fails_the_start_in_words() {
    let ffmpeg = Path::new("/opt/tools/ffmpeg");
    let late = RunError::Unfinished {
        limit: Duration::from_secs(10),
    };
    assert_eq!(
        unanswered(ffmpeg, "-encoders", late).to_string(),
        "ffmpeg did not answer (-encoders): it did not finish within 10 s and was stopped"
    );
    let lost = RunError::Watch(io::Error::other("no child processes"));
    assert_eq!(
        unanswered(ffmpeg, "-encoders", lost).to_string(),
        "ffmpeg did not answer (-encoders): it could not be watched: no child processes"
    );
    // An ffmpeg that never started is not one that did not answer.
    let missing = RunError::Start(io::ErrorKind::NotFound.into());
    let e = unanswered(ffmpeg, "-encoders", missing);
    assert!(
        matches!(&e, OutputError::FfmpegNotFound(p) if p == ffmpeg),
        "{e:?}"
    );
    let refused = RunError::Start(io::ErrorKind::PermissionDenied.into());
    let e = unanswered(ffmpeg, "-encoders", refused);
    assert!(
        matches!(&e, OutputError::Io(io) if io.kind() == io::ErrorKind::PermissionDenied),
        "{e:?}"
    );
}

#[test]
fn a_start_that_fails_before_ffmpeg_runs_touches_no_file_or_folder() {
    // ffmpeg is missing: the recording's folder is not made and an
    // existing file is neither touched nor given a sibling.
    let folder = std::env::temp_dir().join(format!("ac-output-unmade-{}", std::process::id()));
    let missing = OutputConfig {
        record_path: Some(folder.join("program.mp4")),
        ..config()
    };
    let err = ProgramEncoder::start(missing).unwrap_err();
    assert!(matches!(err, OutputError::FfmpegNotFound(_)), "{err:?}");
    assert!(!folder.exists());
    let existing =
        std::env::temp_dir().join(format!("ac-output-exists-{}.mp4", std::process::id()));
    std::fs::write(&existing, b"keep me").unwrap();
    let err = ProgramEncoder::start(OutputConfig {
        record_path: Some(existing.clone()),
        ..config()
    })
    .unwrap_err();
    assert!(matches!(err, OutputError::FfmpegNotFound(_)), "{err:?}");
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
    assert!(!record_path::numbered(&existing, 2).exists());
    std::fs::remove_file(&existing).unwrap();
}
