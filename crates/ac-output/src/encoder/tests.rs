//! Unit tests for the encoder paths that fail before or without ffmpeg
//! (the real encodes live in `tests/ffmpeg.rs` and `tests/lifecycle.rs`),
//! and, in `hung_drive`, for an encoder whose recording's drive does not
//! answer, which needs the crate's own seam for the size function.

use super::*;

#[cfg(unix)]
mod hung_drive;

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

#[test]
fn a_missing_ffmpeg_cannot_encode() {
    assert!(!encoder_works(&config().ffmpeg, EncoderChoice::Libx264));
    assert!(!encoder_works(
        &config().ffmpeg,
        EncoderChoice::VideoToolbox
    ));
}

#[test]
fn help_listings_are_searched_for_whole_options() {
    let help = "Advanced per-stream options:\n\
                -stats_enc_post     write encoding stats after encoding\n\
                -stats_mux_pre      write packets stats before muxing\n\
                -stats_mux_pre_fmt  format of the stats written with -stats_mux_pre\n";
    assert!(lists_option(help, "-stats_mux_pre"));
    assert!(lists_option(help, "-stats_mux_pre_fmt"));
    // Named only in another option's description, or only as a prefix.
    assert!(!lists_option(
        "-other  see -stats_mux_pre\n",
        "-stats_mux_pre"
    ));
    assert!(!lists_option("-stats_mux_pre_fmt  x\n", "-stats_mux_pre"));
    assert!(!lists_option("", "-stats_mux_pre"));
    assert!(!mux_stats_supported(&config().ffmpeg));
}

#[test]
fn help_listings_with_stream_specifiers_name_the_option() {
    // ffmpeg 7.0 and newer print what an option can be specified for.
    let help = "Advanced per-stream options:\n\
                -c[:<stream_spec>] <codec>  select encoder/decoder\n\
                -stats_mux_pre[:<stream_spec>]  write packets stats before muxing\n\
                -stats_mux_pre_fmt[:<stream_spec>]  format of the stats written with -stats_mux_pre\n\
                -metadata[:<spec>] <key=value>  add metadata\n";
    assert!(lists_option(help, "-stats_mux_pre"));
    assert!(lists_option(help, "-stats_mux_pre_fmt"));
    assert!(lists_option(help, "-c"));
    assert!(lists_option(help, "-metadata"));
    assert!(!lists_option(
        "-stats_mux_pre_fmt[:<stream_spec>]  x\n",
        "-stats_mux_pre"
    ));
    assert!(!lists_option(
        "-other[:<stream_spec>]  see -stats_mux_pre\n",
        "-stats_mux_pre"
    ));
}
