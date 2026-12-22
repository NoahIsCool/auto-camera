//! The ffmpeg command line, argument by argument: the whole contract with
//! ffmpeg that [`build_ffmpeg_args`] and [`tee_outputs`] make, without
//! running it.

use super::*;
use crate::config::AudioFormat;

/// A 720p60 config with both destinations and stereo audio.
fn config() -> OutputConfig {
    OutputConfig {
        width: 1280,
        height: 720,
        fps: 60,
        video_bitrate_kbps: 4500,
        keyframe_seconds: 2,
        rtmp_url: Some("rtmp://live.example.com/app/key".into()),
        record_path: Some("/rec/program.mp4".into()),
        audio: Some(AudioFormat {
            sample_rate: 44_100,
            channels: 2,
        }),
        audio_bitrate_kbps: 192,
        ..OutputConfig::default()
    }
}

/// The value following `flag`, asserting the flag occurs exactly once.
fn value<'a>(args: &'a [String], flag: &str) -> &'a str {
    let hits: Vec<usize> = (0..args.len()).filter(|&i| args[i] == flag).collect();
    assert_eq!(hits.len(), 1, "{flag} occurs {} times", hits.len());
    &args[hits[0] + 1]
}

/// Every value following `flag`, in order.
fn values<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    args.windows(2)
        .filter(|w| w[0] == flag)
        .map(|w| w[1].as_str())
        .collect()
}

#[test]
fn video_input_is_constant_rate_raw_rgba_on_stdin() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, false);
    assert_eq!(value(&args, "-pixel_format"), "rgba");
    assert_eq!(value(&args, "-video_size"), "1280x720");
    assert_eq!(value(&args, "-framerate"), "60");
    assert_eq!(values(&args, "-i"), ["pipe:0"]);
    assert_eq!(values(&args, "-f")[0], "rawvideo");
    assert_eq!(value(&args, "-progress"), "pipe:1");
    assert!(args.contains(&"-nostdin".to_owned()));
}

#[test]
fn x264_is_low_latency_with_fixed_gop_and_no_b_frames() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, false);
    assert_eq!(value(&args, "-c:v"), "libx264");
    assert_eq!(value(&args, "-preset"), "veryfast");
    assert_eq!(value(&args, "-tune"), "zerolatency");
    assert_eq!(value(&args, "-g"), "120");
    assert_eq!(value(&args, "-keyint_min"), "120");
    assert_eq!(value(&args, "-sc_threshold"), "0");
    assert_eq!(value(&args, "-bf"), "0");
    assert_eq!(value(&args, "-b:v"), "4500k");
    assert_eq!(value(&args, "-maxrate"), "4500k");
    assert_eq!(value(&args, "-bufsize"), "9000k");
    assert!(!args.contains(&"-realtime".to_owned()));
}

#[test]
fn videotoolbox_is_realtime_without_x264_options() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::VideoToolbox, None, false);
    assert_eq!(value(&args, "-c:v"), "h264_videotoolbox");
    assert_eq!(value(&args, "-realtime"), "1");
    assert_eq!(value(&args, "-bf"), "0");
    for x264_only in ["-preset", "-tune", "-sc_threshold", "-keyint_min"] {
        assert!(!args.contains(&x264_only.to_owned()), "{x264_only}");
    }
}

#[test]
fn picture_is_tagged_bt709_limited_range() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::VideoToolbox, None, false);
    let vf = value(&args, "-vf");
    assert!(vf.contains("out_color_matrix=bt709"), "{vf}");
    assert!(vf.contains("out_range=tv"), "{vf}");
    assert!(vf.ends_with("format=yuv420p"), "{vf}");
    assert_eq!(value(&args, "-pix_fmt"), "yuv420p");
    for flag in ["-colorspace", "-color_primaries", "-color_trc"] {
        assert_eq!(value(&args, flag), "bt709");
    }
    assert_eq!(value(&args, "-color_range"), "tv");
    assert!(value(&args, "-bsf:v").starts_with("h264_metadata=colour_primaries=1:"));
    assert_eq!(value(&args, "-flags"), "+global_header");
}

#[test]
fn audio_input_and_encode_when_configured() {
    let url = "tcp://127.0.0.1:5000";
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, Some(url), false);
    assert_eq!(values(&args, "-i"), ["pipe:0", url]);
    assert_eq!(values(&args, "-f")[..2], ["rawvideo", "f32le"]);
    assert_eq!(values(&args, "-ar"), ["44100", "48000"]);
    assert_eq!(values(&args, "-ac"), ["2", "2"]);
    assert_eq!(values(&args, "-map"), ["0:v:0", "1:a:0"]);
    assert_eq!(value(&args, "-c:a"), "aac");
    assert_eq!(value(&args, "-b:a"), "192k");
    assert!(!args.contains(&"-an".to_owned()));
    // Both inputs skip probing so neither holds the other up.
    assert_eq!(values(&args, "-probesize"), ["32", "32"]);
    assert_eq!(values(&args, "-analyzeduration"), ["0", "0"]);
}

#[test]
fn no_audio_without_format_or_input() {
    let url = Some("tcp://127.0.0.1:5000");
    let silent = OutputConfig {
        audio: None,
        ..config()
    };
    for (c, input) in [(&silent, url), (&config(), None)] {
        let args = build_ffmpeg_args(c, &EncoderChoice::Libx264, input, false);
        assert_eq!(values(&args, "-i"), ["pipe:0"]);
        assert_eq!(values(&args, "-map"), ["0:v:0"]);
        assert!(args.contains(&"-an".to_owned()));
        assert!(!args.contains(&"-c:a".to_owned()));
    }
}

#[test]
fn tee_records_first_and_isolates_rtmp() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, false);
    assert_eq!(values(&args, "-f").last(), Some(&"tee"));
    let tee = args.last().unwrap();
    let (mp4, rtmp) = tee.split_once('|').unwrap();
    // Beside a stream, a failed recording must not end the tee.
    assert_eq!(
        mp4,
        "'[f=mp4:onfail=ignore:movflags=+frag_keyframe+empty_moov+default_base_moof]\
         file:/rec/program.mp4'"
    );
    // The I/O timeout is the slave's own option, in microseconds: the
    // tee hands it on to the connection; the fifo would not know it.
    assert!(
        rtmp.starts_with(
            "'[f=flv:onfail=ignore:use_fifo=1:rw_timeout=5000000:fifo_options=drop_pkts"
        ),
        "{rtmp}"
    );
    assert_eq!(rtmp.matches("rw_timeout").count(), 1);
    assert!(!mp4.contains("rw_timeout"), "a file has no use for it");
    assert!(rtmp.contains(r"drop_pkts_on_overflow=1\:attempt_recovery=1\:"));
    assert!(rtmp.contains(r"\:restart_with_keyframe=1\:queue_size=60]"));
    assert!(rtmp.ends_with("]rtmp://live.example.com/app/key'"));
}

#[test]
fn stderr_is_tagged_and_unfolded() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, false);
    assert_eq!(value(&args, "-loglevel"), "repeat+level+info");
    assert!(args.contains(&"-nostats".to_owned()));
}

#[test]
fn mux_statistics_only_when_supported_and_streaming() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, true);
    assert_eq!(value(&args, "-stats_mux_pre"), "pipe:1");
    assert_eq!(value(&args, "-stats_mux_pre_fmt"), "mux {sidx} {t} {size}");
    // An output option: before the tee output, which stays last.
    let at = args.iter().position(|a| a == "-stats_mux_pre").unwrap();
    assert!(at < args.iter().position(|a| a == "tee").unwrap());
    assert!(args.last().unwrap().contains("rtmp://"));
    let unsupported = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, false);
    let record_only = OutputConfig {
        rtmp_url: None,
        ..config()
    };
    let not_streaming = build_ffmpeg_args(&record_only, &EncoderChoice::Libx264, None, true);
    for args in [unsupported, not_streaming] {
        assert!(!args.contains(&"-stats_mux_pre".to_owned()));
        assert!(!args.contains(&"-stats_mux_pre_fmt".to_owned()));
    }
}

#[test]
fn the_rtmp_slave_follows_the_recording() {
    assert_eq!(rtmp_slave_index(&config()), 1);
    let stream_only = OutputConfig {
        record_path: None,
        ..config()
    };
    assert_eq!(rtmp_slave_index(&stream_only), 0);
    assert!(tee_outputs(&stream_only).starts_with("'[f=flv"));
}

#[test]
fn only_a_recording_beside_a_stream_is_isolated() {
    assert_eq!(isolated_recording_slave(&config()), Some(0));
    let record_only = OutputConfig {
        rtmp_url: None,
        ..config()
    };
    assert_eq!(isolated_recording_slave(&record_only), None);
    // Alone, its failure ends ffmpeg as before: no `onfail`.
    assert_eq!(
        tee_outputs(&record_only),
        "'[f=mp4:movflags=+frag_keyframe+empty_moov+default_base_moof]file:/rec/program.mp4'"
    );
    let stream_only = OutputConfig {
        record_path: None,
        ..config()
    };
    assert_eq!(isolated_recording_slave(&stream_only), None);
}

#[test]
fn tee_with_a_single_destination() {
    let record_only = OutputConfig {
        rtmp_url: None,
        ..config()
    };
    assert!(!tee_outputs(&record_only).contains('|'));
    assert!(tee_outputs(&record_only).contains("f=mp4"));
    let stream_only = OutputConfig {
        record_path: None,
        ..config()
    };
    assert!(!tee_outputs(&stream_only).contains('|'));
    assert!(tee_outputs(&stream_only).contains("f=flv"));
    let nothing = OutputConfig {
        rtmp_url: None,
        record_path: None,
        ..config()
    };
    assert_eq!(tee_outputs(&nothing), "");
}

#[test]
fn tee_escapes_awkward_paths() {
    let c = OutputConfig {
        rtmp_url: None,
        record_path: Some("/rec/it's a|b [1]:x.mp4".into()),
        ..config()
    };
    let tee = tee_outputs(&c);
    assert_eq!(
        tee,
        "'[f=mp4:movflags=+frag_keyframe+empty_moov+default_base_moof]\
         file:/rec/it'\\''s a|b [1]:x.mp4'"
    );
    assert_eq!(quote_tee_token(""), "''");
    assert_eq!(quote_tee_token("'"), r"''\'''");
}

#[test]
fn gop_follows_keyframe_seconds() {
    let c = OutputConfig {
        fps: 30,
        keyframe_seconds: 1,
        ..config()
    };
    let args = build_ffmpeg_args(&c, &EncoderChoice::Libx264, None, false);
    assert_eq!(value(&args, "-g"), "30");
}
