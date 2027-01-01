//! The encoder against ffmpegs that differ in what their command line
//! takes.
//!
//! ffmpeg 9.1 refuses a queue length before an input
//! (`-thread_queue_size`), which every ffmpeg before it took there: an
//! encode whose command line has it ends before it has opened anything,
//! and the show has neither recording nor stream. The encoder therefore
//! asks first ([`ac_output::input_queues_supported`]) and leaves the
//! option out where it is refused. These tests run real encodes through
//! wrappers around the ffmpeg on the `PATH`, each of which writes down the
//! command line of the encode it is given:
//!
//! * one refuses the option wherever it stands, in ffmpeg 9.1's words and
//!   with its exit code, and is the real ffmpeg otherwise: the encode must
//!   record everything pushed, picture and sound, with a command line that
//!   does not have the option;
//! * one is the real ffmpeg as it is: the encode's command line must have
//!   the option exactly when this ffmpeg takes it, which the test asks
//!   ffmpeg in its own words, so that the encoder's question cannot turn
//!   into a no for every ffmpeg without a test failing.
//!
//! Both hold whatever ffmpeg is installed, a 6.1 or a 9.1. Unix only: the
//! wrappers are `/bin/sh` scripts. Like the other end-to-end tests these
//! return early (passing) without ffmpeg.

#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ac_output::{AudioFormat, Encoder, EncoderChoice, OutputConfig};
use ac_proc::Guarded;

/// What ffmpeg 9.1 prints when a queue length stands before an input.
const REFUSAL: &str = "Option thread_queue_size (set the maximum number of queued packets \
    per stream on the muxer) cannot be applied to input url pipe:0 -- you are trying to apply \
    an input option to an output file or vice versa. Move this option before the file it \
    belongs to.";

/// Writes a wrapper around the ffmpeg on the `PATH` to `dir/name` and
/// returns its path once it can be run. The wrapper first runs `first`
/// (shell text), then writes the arguments of an encode (a run that reads
/// `pipe:0`) to `dir/name.args`, one a line, and becomes ffmpeg.
///
/// A file just written can still be open for writing in a process that
/// another test's thread forked meanwhile, and running it then fails with
/// "Text file busy", which the encoder's questions would take for a no:
/// the wrapper is run once here, until it runs.
fn wrapper(dir: &Path, name: &str, first: &str) -> PathBuf {
    let script = dir.join(name);
    let args = dir.join(format!("{name}.args"));
    let args = args.to_str().unwrap();
    assert!(!args.contains('\''), "the script quotes the path: {args}");
    let body = format!(
        "#!/bin/sh\n{first}\ncase \" $* \" in *\" -i pipe:0 \"*) \
         printf '%s\\n' \"$@\" > '{args}';; esac\nexec ffmpeg \"$@\"\n"
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match Command::new(&script).arg("-version").answer() {
            Ok(out) if out.status.success() => return script,
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {}
            other => panic!("the wrapper does not run: {other:?}"),
        }
        assert!(Instant::now() < deadline, "the wrapper stays busy");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The command line of the encode that the wrapper `name` in `dir` was
/// given.
fn encode_args(dir: &Path, name: &str) -> Vec<String> {
    let said = std::fs::read_to_string(dir.join(format!("{name}.args"))).unwrap();
    said.lines().map(str::to_owned).collect()
}

/// A second of picture and sound, recorded to `dir/program.mp4` through
/// `ffmpeg`: 30 frames at 320x180 and a 48 kHz stereo tone. Everything
/// pushed must be in the file, and ffmpeg must have ended well.
fn records_a_second(ffmpeg: &Path, dir: &Path) {
    let path = dir.join("program.mp4");
    let config = OutputConfig {
        ffmpeg: ffmpeg.to_path_buf(),
        width: 320,
        height: 180,
        fps: 30,
        video_bitrate_kbps: 800,
        keyframe_seconds: 1,
        encoder: Encoder::Libx264,
        record_path: Some(path.clone()),
        audio: Some(AudioFormat {
            sample_rate: 48_000,
            channels: 2,
        }),
        ..OutputConfig::default()
    };
    let enc = common::start(&config).unwrap();
    assert_eq!(enc.encoder(), EncoderChoice::Libx264);
    let tone = common::sine(48_000, 2, 440.0, 1.0);
    let per_frame = 48_000 / 30 * 2;
    for i in 0..30u32 {
        enc.push_video(&common::frame(320, 180, i)).unwrap();
        let from = i as usize * per_frame;
        enc.push_audio(&tone[from..from + per_frame]).unwrap();
    }
    let stats = enc.finish().unwrap();
    assert_eq!(stats.exit_code, Some(0), "{stats:?}");
    assert_eq!(stats.last_error, None, "{stats:?}");
    assert_eq!(stats.frames_written, 30, "{stats:?}");
    assert_eq!(stats.audio_samples_written, 96_000, "{stats:?}");
    assert!(stats.audio_connected, "{stats:?}");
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
    assert_eq!(video["nb_read_frames"], "30");
    let sound = common::probe(
        &path,
        &[
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,duration",
        ],
    );
    assert_eq!(sound["codec_name"], "aac");
    let seconds = common::num(&sound, "duration");
    assert!((0.95..1.1).contains(&seconds), "sound of {seconds} s");
}

/// True when the ffmpeg on the `PATH` runs one frame of a test picture to
/// its end with `before` standing before the input.
fn test_run(before: &[&str]) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(before)
        .args(["-f", "lavfi", "-i", "color=c=gray:s=16x16:r=1"])
        .args(["-frames:v", "1", "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .finish()
        .is_ok_and(|s| s.success())
}

#[test]
fn an_ffmpeg_that_refuses_a_queue_length_before_an_input_still_records() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("refuses-queues");
    // As ffmpeg 9.1 ends when the option stands before an input (the
    // encoder never writes it anywhere else).
    let refuse = format!(
        "case \" $* \" in *\" -thread_queue_size \"*)\n  echo '{REFUSAL}' >&2\n  \
         echo 'Error opening input files: Invalid argument' >&2\n  exit 234;;\nesac"
    );
    let ffmpeg = wrapper(&dir, "ffmpeg-refuses", &refuse);
    assert!(!ac_output::input_queues_supported(&ffmpeg));
    records_a_second(&ffmpeg, &dir);
    let args = encode_args(&dir, "ffmpeg-refuses");
    assert!(!args.contains(&"-thread_queue_size".to_owned()), "{args:?}");
    // Both inputs are there, and each still skips its probing.
    let inputs = args.iter().filter(|a| *a == "-i").count();
    assert_eq!(inputs, 2, "{args:?}");
    let probes = args.iter().filter(|a| *a == "-probesize").count();
    assert_eq!(probes, 2, "{args:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_installed_ffmpeg_is_given_a_queue_length_exactly_when_it_takes_one() {
    if !common::have_ffmpeg() {
        return;
    }
    // The question in the test's own words. Without the option the run
    // must succeed, or its failing with the option says nothing.
    if !test_run(&[]) {
        let required =
            std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
        assert!(!required, "this ffmpeg makes no lavfi test picture");
        eprintln!("skipping: needs an ffmpeg with the lavfi test pictures");
        return;
    }
    let takes = test_run(&["-thread_queue_size", "4"]);
    assert_eq!(
        ac_output::input_queues_supported(Path::new("ffmpeg")),
        takes
    );
    let dir = common::scratch_dir("installed-queues");
    let ffmpeg = wrapper(&dir, "ffmpeg-listens", ":");
    assert_eq!(ac_output::input_queues_supported(&ffmpeg), takes);
    records_a_second(&ffmpeg, &dir);
    let args = encode_args(&dir, "ffmpeg-listens");
    let queues: Vec<&str> = args
        .windows(2)
        .filter(|w| w[0] == "-thread_queue_size")
        .map(|w| w[1].as_str())
        .collect();
    if takes {
        // One before each input: the picture's, then the sound's.
        assert_eq!(queues, ["4", "128"], "{args:?}");
    } else {
        assert!(queues.is_empty(), "{args:?}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
