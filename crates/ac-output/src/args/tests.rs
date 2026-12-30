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

/// An ffmpeg that takes neither mux statistics nor queue lengths before
/// an input.
const NONE: Abilities = Abilities {
    mux_stats: false,
    input_queues: false,
};

/// An ffmpeg that writes mux statistics.
const STATS: Abilities = Abilities {
    mux_stats: true,
    input_queues: false,
};

/// An ffmpeg that takes a queue length before an input.
const QUEUES: Abilities = Abilities {
    mux_stats: false,
    input_queues: true,
};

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
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, NONE);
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
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, NONE);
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
    let args = build_ffmpeg_args(&config(), &EncoderChoice::VideoToolbox, None, NONE);
    assert_eq!(value(&args, "-c:v"), "h264_videotoolbox");
    assert_eq!(value(&args, "-realtime"), "1");
    assert_eq!(value(&args, "-bf"), "0");
    for x264_only in ["-preset", "-tune", "-sc_threshold", "-keyint_min"] {
        assert!(!args.contains(&x264_only.to_owned()), "{x264_only}");
    }
}

#[test]
fn picture_is_tagged_bt709_limited_range() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::VideoToolbox, None, NONE);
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
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, Some(url), NONE);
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
        let args = build_ffmpeg_args(c, &EncoderChoice::Libx264, input, NONE);
        assert_eq!(values(&args, "-i"), ["pipe:0"]);
        assert_eq!(values(&args, "-map"), ["0:v:0"]);
        assert!(args.contains(&"-an".to_owned()));
        assert!(!args.contains(&"-c:a".to_owned()));
    }
}

#[test]
fn tee_records_first_and_isolates_rtmp() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, NONE);
    assert_eq!(values(&args, "-f").last(), Some(&"tee"));
    let tee = args.last().unwrap();
    let (mp4, rtmp) = tee.split_once('|').unwrap();
    // Beside a stream, a failed recording must not end the tee, and its
    // writes wait on a thread of their own, behind thirty seconds of the
    // 60 fps program's packets, which are never dropped.
    assert_eq!(
        mp4,
        "'[f=mp4:onfail=ignore:use_fifo=1:fifo_options=queue_size=3210:\
         flush_packets=1:movflags=+frag_keyframe+empty_moov+default_base_moof]file:/rec/program.mp4'"
    );
    assert!(!mp4.contains("drop_pkts_on_overflow") && !mp4.contains("attempt_recovery"));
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
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, NONE);
    assert_eq!(value(&args, "-loglevel"), "repeat+level+info");
    assert!(args.contains(&"-nostats".to_owned()));
}

#[test]
fn mux_statistics_only_when_supported_and_streaming() {
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, STATS);
    assert_eq!(value(&args, "-stats_mux_pre"), "pipe:1");
    assert_eq!(value(&args, "-stats_mux_pre_fmt"), "mux {sidx} {t} {size}");
    // An output option: before the tee output, which stays last.
    let at = args.iter().position(|a| a == "-stats_mux_pre").unwrap();
    assert!(at < args.iter().position(|a| a == "tee").unwrap());
    assert!(args.last().unwrap().contains("rtmp://"));
    let unsupported = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, NONE);
    let record_only = OutputConfig {
        rtmp_url: None,
        ..config()
    };
    let not_streaming = build_ffmpeg_args(&record_only, &EncoderChoice::Libx264, None, STATS);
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
    // Alone, its failure ends ffmpeg as before: no `onfail`, and no fifo,
    // as nothing else waits behind its writes.
    assert_eq!(
        tee_outputs(&record_only),
        "'[f=mp4:flush_packets=1:movflags=+frag_keyframe+empty_moov+default_base_moof]file:/rec/program.mp4'"
    );
    let stream_only = OutputConfig {
        record_path: None,
        ..config()
    };
    assert_eq!(isolated_recording_slave(&stream_only), None);
}

#[test]
fn the_recordings_queue_is_thirty_seconds_of_packets() {
    assert_eq!(RECORDING_QUEUE_SECONDS, 30);
    // Video frames and 47 AAC packets a second.
    assert_eq!(recording_queue_packets(30), 2310);
    assert_eq!(recording_queue_packets(60), 3210);
    // Rates no valid config has: never nothing, never past what ffmpeg
    // takes for a queue's size.
    assert_eq!(recording_queue_packets(0), 1410);
    assert_eq!(recording_queue_packets(u32::MAX), i32::MAX as u32);
    let c = OutputConfig {
        fps: 30,
        ..config()
    };
    assert!(
        tee_outputs(&c)
            .contains("use_fifo=1:fifo_options=queue_size=2310:flush_packets=1:movflags=")
    );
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
        "'[f=mp4:flush_packets=1:movflags=+frag_keyframe+empty_moov+default_base_moof]\
         file:/rec/it'\\''s a|b [1]:x.mp4'"
    );
    // Beside a stream the same path follows the fifo's options: the tee
    // hands a slave's target on as it is.
    let both = OutputConfig {
        rtmp_url: config().rtmp_url,
        ..c
    };
    let tee = tee_outputs(&both);
    let (mp4, _) = tee.split_once("'|'").unwrap();
    assert!(
        mp4.ends_with("default_base_moof]file:/rec/it'\\''s a|b [1]:x.mp4"),
        "{mp4}"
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
    let args = build_ffmpeg_args(&c, &EncoderChoice::Libx264, None, NONE);
    assert_eq!(value(&args, "-g"), "30");
}

#[test]
fn queue_lengths_stand_before_each_input_only_where_ffmpeg_takes_them() {
    let url = "tcp://127.0.0.1:5000";
    // Up to ffmpeg 9.0: a short queue for the video, a long one for the
    // audio, each before its own input (an input option belongs to the
    // next `-i`).
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, Some(url), QUEUES);
    assert_eq!(values(&args, "-thread_queue_size"), ["4", "128"]);
    let at = |flag: &str, nth: usize| {
        let mut places = (0..args.len()).filter(|&i| args[i] == flag);
        places.nth(nth).unwrap()
    };
    assert!(at("-thread_queue_size", 0) < at("-i", 0));
    assert!(at("-i", 0) < at("-thread_queue_size", 1));
    assert!(at("-thread_queue_size", 1) < at("-i", 1));
    let silent = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, QUEUES);
    assert_eq!(values(&silent, "-thread_queue_size"), ["4"]);

    // ffmpeg 9.1 refuses the option there and ends: it is nowhere in the
    // command line, and nothing else differs.
    let without = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, Some(url), NONE);
    assert!(!without.contains(&"-thread_queue_size".to_owned()));
    let mut rest = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if word == "-thread_queue_size" {
            words.next();
        } else {
            rest.push(word.clone());
        }
    }
    assert_eq!(without, rest);
}

#[test]
fn what_ffmpeg_takes_is_asked_part_by_part() {
    // The default is the command line every ffmpeg takes.
    assert_eq!(Abilities::default(), NONE);
    let both = Abilities {
        mux_stats: true,
        input_queues: true,
    };
    let args = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, both);
    assert_eq!(value(&args, "-stats_mux_pre"), "pipe:1");
    assert_eq!(value(&args, "-thread_queue_size"), "4");
    // Neither part brings the other.
    let stats = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, STATS);
    assert!(!stats.contains(&"-thread_queue_size".to_owned()));
    let queues = build_ffmpeg_args(&config(), &EncoderChoice::Libx264, None, QUEUES);
    assert!(!queues.contains(&"-stats_mux_pre".to_owned()));
}
