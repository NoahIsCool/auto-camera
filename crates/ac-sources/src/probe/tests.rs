//! Tests of locating the tools, parsing ffprobe's output (against canned
//! output, so without ffmpeg installed) and running ffprobe under its time
//! limit.
//!
//! The runs use a stand-in for ffprobe: a shell script in a directory of
//! its own, named as `AC_FFPROBE` would name it ([`FfmpegTools::ffprobe`]),
//! that answers, fails or hangs. The one that hangs replaces itself with
//! `sleep` (`exec`), so the process the probe kills is the sleeper and no
//! child is left behind.

use std::time::Instant;

use ac_proc::Guarded;

use super::*;

#[test]
fn tools_off_the_path_are_found_in_fallback_directories() {
    let root = std::env::temp_dir().join(format!("ac-sources-locate-{}", std::process::id()));
    let (on_path, brew) = (root.join("bin"), root.join("brew"));
    std::fs::create_dir_all(&on_path).unwrap();
    std::fs::create_dir_all(&brew).unwrap();
    std::fs::write(brew.join("ffmpeg"), b"").unwrap();
    let brew_dir = brew.to_str().unwrap();
    let path = std::env::join_paths([&on_path]).unwrap();
    // Not on PATH: the fallback's full path.
    assert_eq!(
        locate("ffmpeg", Some(&path), &[brew_dir]),
        brew.join("ffmpeg")
    );
    // On PATH: the bare name, so PATH order still decides.
    std::fs::write(on_path.join("ffmpeg"), b"").unwrap();
    assert_eq!(
        locate("ffmpeg", Some(&path), &[brew_dir]),
        PathBuf::from("ffmpeg")
    );
    // Nowhere: the bare name, so the error names the tool.
    assert_eq!(
        locate("ffprobe", Some(&path), &[brew_dir]),
        PathBuf::from("ffprobe")
    );
    assert_eq!(locate("ffprobe", None, &[]), PathBuf::from("ffprobe"));
    std::fs::remove_dir_all(root).unwrap();
}

/// Trimmed real ffprobe output for a 160x120 30 fps clip with stereo audio.
const CLIP: &str = r#"{
    "streams": [
        {"index": 0, "codec_type": "video", "width": 160, "height": 120,
         "r_frame_rate": "30/1", "avg_frame_rate": "30/1",
         "disposition": {"default": 0, "attached_pic": 0},
         "tags": {"DURATION": "00:00:01.000000000"}},
        {"index": 1, "codec_type": "audio", "sample_rate": "48000",
         "channels": 2, "r_frame_rate": "0/0", "avg_frame_rate": "0/0"}
    ],
    "format": {"filename": "t.mkv", "duration": "1.000000"}
}"#;

#[test]
fn parses_video_audio_and_duration() {
    let p = parse_probe(CLIP).unwrap();
    assert_eq!(
        (p.video.index, p.video.width, p.video.height),
        (0, 160, 120)
    );
    assert_eq!(p.video.frame_rate, FrameRate::new(30, 1).unwrap());
    assert_eq!(p.video.rotation, 0);
    assert_eq!(p.video.color_space, None);
    let a = p.audio.unwrap();
    assert_eq!((a.index, a.sample_rate, a.channels), (1, 48_000, 2));
    assert_eq!(p.duration, Some(Duration::from_secs(1)));
    assert_eq!((p.start_time, p.video.start_time), (None, None));
}

#[test]
fn reads_where_the_container_and_its_video_start() {
    // Trimmed real ffprobe output for an MPEG-TS recording: audio from
    // 1.4 s, video from 1.421333 s.
    let json = r#"{"streams": [
        {"index": 0, "codec_type": "video", "width": 64, "height": 36,
         "avg_frame_rate": "30000/1001", "start_time": "1.421333"},
        {"index": 1, "codec_type": "audio", "sample_rate": "48000", "channels": 2,
         "start_time": "1.400000"}
    ], "format": {"format_name": "mpegts", "start_time": "1.400000", "duration": "6.0"}}"#;
    let p = parse_probe(json).unwrap();
    assert_eq!(p.start_time, Some(1.4));
    assert_eq!(p.video.start_time, Some(1.421333));
    // Unreadable or missing times are unknown, not zero.
    let json = r#"{"streams": [{"index": 0, "codec_type": "video", "width": 8,
        "height": 8, "avg_frame_rate": "25/1", "start_time": "N/A"}],
        "format": {"start_time": "nan"}}"#;
    let p = parse_probe(json).unwrap();
    assert_eq!((p.start_time, p.video.start_time), (None, None));
}

#[test]
fn video_only_file_has_no_audio() {
    let json = r#"{"streams": [{"index": 0, "codec_type": "video", "width": 64,
        "height": 48, "avg_frame_rate": "25/1", "color_space": "bt709"}]}"#;
    let p = parse_probe(json).unwrap();
    assert_eq!(p.audio, None);
    assert_eq!(p.duration, None);
    assert_eq!(p.video.color_space.as_deref(), Some("bt709"));
}

#[test]
fn skips_cover_art_and_takes_the_real_video_stream() {
    let json = r#"{"streams": [
        {"index": 0, "codec_type": "video", "width": 600, "height": 600,
         "avg_frame_rate": "0/0", "r_frame_rate": "90000/1",
         "disposition": {"attached_pic": 1}},
        {"index": 1, "codec_type": "audio", "sample_rate": "44100", "channels": 1},
        {"index": 2, "codec_type": "video", "width": 1920, "height": 1080,
         "avg_frame_rate": "30000/1001"}
    ]}"#;
    let p = parse_probe(json).unwrap();
    assert_eq!(p.video.index, 2);
    assert_eq!(p.video.frame_rate, FrameRate::new(30000, 1001).unwrap());
}

#[test]
fn falls_back_to_r_frame_rate() {
    let json = r#"{"streams": [{"index": 0, "codec_type": "video", "width": 8,
        "height": 8, "avg_frame_rate": "0/0", "r_frame_rate": "24/1"}]}"#;
    assert_eq!(
        parse_probe(json).unwrap().video.frame_rate,
        FrameRate::new(24, 1).unwrap()
    );
}

#[test]
fn reads_rotation_from_display_matrix_or_tag() {
    let matrix = r#"{"streams": [{"index": 0, "codec_type": "video", "width": 1920,
        "height": 1080, "avg_frame_rate": "30/1",
        "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}]}]}"#;
    let v = parse_probe(matrix).unwrap().video;
    assert_eq!(v.rotation, 90);
    assert_eq!(v.display_size(), (1080, 1920));
    let tag = r#"{"streams": [{"index": 0, "codec_type": "video", "width": 1920,
        "height": 1080, "avg_frame_rate": "30/1", "tags": {"rotate": "180"}}]}"#;
    let v = parse_probe(tag).unwrap().video;
    assert_eq!(v.rotation, 180);
    assert_eq!(v.display_size(), (1920, 1080));
}

#[test]
fn rejects_unusable_files() {
    let cases = [
        ("not json", "unreadable"),
        (r#"{"streams": []}"#, "no video stream"),
        (
            r#"{"streams": [{"codec_type": "audio", "sample_rate": "48000", "channels": 2}]}"#,
            "no video stream",
        ),
        (
            r#"{"streams": [{"codec_type": "video", "width": 0, "height": 8, "avg_frame_rate": "30/1"}]}"#,
            "picture size",
        ),
        (
            r#"{"streams": [{"codec_type": "video", "width": 8, "height": 8, "avg_frame_rate": "0/0"}]}"#,
            "frame rate",
        ),
        (
            r#"{"streams": [{"codec_type": "video", "width": 8, "height": 8, "avg_frame_rate": "30/1"},
                {"codec_type": "audio", "sample_rate": "0", "channels": 2}]}"#,
            "sample rate",
        ),
    ];
    for (json, needle) in cases {
        match parse_probe(json) {
            Err(MediaError::Open(msg)) => assert!(msg.contains(needle), "{msg}"),
            other => panic!("{json}: {other:?}"),
        }
    }
}

#[test]
fn file_urls_protect_odd_names() {
    assert_eq!(
        file_url(Path::new("/a/-x.mp4")),
        OsString::from("file:/a/-x.mp4")
    );
}

#[test]
fn missing_ffprobe_is_an_open_error() {
    let tools = FfmpegTools {
        ffmpeg: "/nonexistent/ffmpeg".into(),
        ffprobe: "/nonexistent/ffprobe".into(),
    };
    assert!(!tools.is_available());
    let err = probe(&tools, Path::new("/tmp/x.mp4")).unwrap_err();
    assert!(matches!(err, MediaError::Open(m) if m.contains("ffprobe")));
}

/// A directory of this test's own, removed when the test ends.
#[cfg(unix)]
struct Scratch(PathBuf);

#[cfg(unix)]
impl Scratch {
    /// A new empty directory for test `name`.
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ac-sources-probe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Tools whose ffprobe is a shell script with this `body`.
    fn ffprobe(&self, body: &str) -> FfmpegTools {
        use std::os::unix::fs::PermissionsExt;
        let script = self.0.join("ffprobe-stand-in");
        std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        FfmpegTools {
            ffmpeg: "/nonexistent/ffmpeg".into(),
            ffprobe: script,
        }
    }

    /// The text the stand-in wrote to the file `suffix` beside itself.
    fn note(&self, suffix: &str) -> String {
        let file = self.0.join(format!("ffprobe-stand-in.{suffix}"));
        std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
    }
}

#[cfg(unix)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `run`, again while the stand-in is briefly busy: a script a test has
/// just written can be held open for writing by a process another test
/// thread is forking, which makes running it fail with "Text file busy".
/// That is a property of the test harness, not of the probe.
#[cfg(unix)]
fn retried<T>(mut run: impl FnMut() -> Result<T, MediaError>) -> Result<T, MediaError> {
    for _ in 0..50 {
        match run() {
            Err(MediaError::Open(m)) if m.contains("Text file busy") => {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
    run()
}

/// True while a process with this id exists (signal 0 probes without
/// delivering anything; a reaped child no longer exists).
#[cfg(unix)]
fn process_exists(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .finish()
        .is_ok_and(|s| s.success())
}

#[cfg(unix)]
#[test]
fn ffprobe_is_asked_for_json_about_the_file_and_its_answer_is_parsed() {
    let scratch = Scratch::new("answers");
    // Says what it was asked, then answers like ffprobe.
    let body = format!("printf '%s\\n' \"$@\" > \"$0.args\"\ncat <<'JSON'\n{CLIP}\nJSON");
    let tools = scratch.ffprobe(&body);
    let clip = Path::new("/media/-odd name.mkv");
    let p = retried(|| probe(&tools, clip)).unwrap();
    assert_eq!((p.video.width, p.video.height), (160, 120));
    assert_eq!(p.audio.map(|a| a.sample_rate), Some(48_000));
    assert_eq!(
        scratch.note("args"),
        "-v\nerror\n-print_format\njson\n-show_streams\n-show_format\nfile:/media/-odd name.mkv\n"
    );
    let audio = retried(|| probe_audio(&tools, clip)).unwrap();
    assert_eq!((audio.index, audio.channels), (1, 2));
}

#[cfg(unix)]
#[test]
fn an_ffprobe_that_fails_is_reported_with_what_it_said() {
    let scratch = Scratch::new("fails");
    let tools = scratch.ffprobe("echo 'x.mp4: No such file or directory' >&2\nexit 1");
    let e = retried(|| probe(&tools, Path::new("/media/x.mp4")))
        .unwrap_err()
        .to_string();
    assert!(e.contains("ffprobe failed on /media/x.mp4"), "{e}");
    assert!(e.contains("No such file or directory"), "{e}");
    // An answer that is not a description is the file's fault, by name.
    let tools = scratch.ffprobe("echo '{\"streams\": []}'");
    let e = retried(|| probe_audio(&tools, Path::new("/media/x.mp4")))
        .unwrap_err()
        .to_string();
    assert!(e.contains("/media/x.mp4: no audio stream"), "{e}");
}

#[cfg(unix)]
#[test]
fn an_ffprobe_that_hangs_is_killed_at_the_limit() {
    let scratch = Scratch::new("hangs");
    // Notes its process id, then becomes a sleeper: a stalled disk.
    let tools = scratch.ffprobe("echo $$ > \"$0.pid\"\nexec sleep 30");
    let limit = Duration::from_secs(1);
    let clip = Path::new("/Volumes/show/intro.mp4");
    let mut started = Instant::now();
    let e = retried(|| {
        started = Instant::now();
        run_ffprobe(&tools, clip, limit)
    })
    .unwrap_err()
    .to_string();
    let waited = started.elapsed();
    assert!(waited >= limit, "ffprobe got its time: {waited:?}");
    assert!(waited < Duration::from_secs(10), "and no more: {waited:?}");
    assert!(
        e.contains("/Volumes/show/intro.mp4 could not be read within 1 s"),
        "{e}"
    );
    assert!(e.contains("still connected"), "says what to check: {e}");
    assert!(!e.contains("install ffmpeg"), "ffprobe itself ran: {e}");
    let pid = scratch.note("pid");
    assert!(
        !process_exists(pid.trim()),
        "the sleeper was killed and reaped"
    );
}

#[cfg(unix)]
#[test]
fn the_tools_are_available_only_when_both_run_and_succeed() {
    // `true` and `false` take any argument and say nothing: a tool that
    // answers `-version`, and one that fails at it.
    let tools = |ffmpeg: &str, ffprobe: &str| FfmpegTools {
        ffmpeg: ffmpeg.into(),
        ffprobe: ffprobe.into(),
    };
    assert!(tools("true", "true").is_available());
    assert!(!tools("true", "false").is_available(), "ffprobe fails");
    assert!(!tools("false", "true").is_available(), "ffmpeg fails");
    let missing = "/nonexistent/tool-for-ac-sources-tests";
    assert!(!tools("true", missing).is_available(), "no ffprobe");
    assert!(!tools(missing, "true").is_available(), "no ffmpeg");
}

#[test]
fn a_missing_ffprobe_says_what_to_install_at_once() {
    let tools = FfmpegTools {
        ffmpeg: "/nonexistent/ffmpeg".into(),
        ffprobe: "/nonexistent/ffprobe".into(),
    };
    let started = Instant::now();
    let e = probe_audio(&tools, Path::new("/tmp/x.wav"))
        .unwrap_err()
        .to_string();
    assert!(
        started.elapsed() < PROBE_TIMEOUT,
        "no waiting for a tool that is not there"
    );
    assert!(
        e.contains("cannot run /nonexistent/ffprobe (install ffmpeg or set AC_FFPROBE)"),
        "{e}"
    );
}

#[test]
fn a_probe_may_take_ten_seconds() {
    assert_eq!(PROBE_TIMEOUT, Duration::from_secs(10));
}
