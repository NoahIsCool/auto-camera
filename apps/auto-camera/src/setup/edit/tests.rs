//! Tests of the Settings panel's studio file edits: every section read,
//! written and read back, with the rest of the file untouched and every
//! result loading as the engine loads it.

use std::collections::BTreeMap;
use std::path::Path;

use ac_engine::{DetectorSettings, EncoderSetting, StudioConfig};

use super::*;
use crate::setup::{Device, Output, SAM_EXAMPLE, SOUND_DELAYS, Sound, TEMPLATE};

mod input_lists;
mod look_closer;

/// The studio's folder.
const DIR: &str = "/s";

/// The folder the examples' model paths are read against.
const HOME: &str = "/opt/ac/config";

/// A hand-tuned studio: a video file and a camera, two audio inputs (the
/// desk is program sound), a detector with tuning, and comments and tables
/// the Settings panel knows nothing about.
const STUDIO: &str = r#"# My church.
schema = 1

# The hall.
[[sources]]
id = "hall"
name = "Hall"
kind = "file"
path = "sermon.mp4"
audio = false # the desk is better

[[sources]]
id = "side"
kind = "capture"
unique_id = "0xBB"
width = 1280
height = 720
fps = 30

# A second feed nobody listens to.
[[audio_inputs]]
id = "spare"
kind = "file"
path = "spare.wav"

# The desk.
[[audio_inputs]]
id = "board"
name = "FOH desk"
kind = "device"
uid = "USB:Desk:1" # never retype me
channels = [3, 4]
channel_count = 32

# Keep this query.
[[queries]]
name = "Speaker"
prompt = "a person"

# Tuned by hand.
[subjects]
min_score = 0.4

# Our detector.
[detector]
kind = "owl"
model = "/models/detector.onnx"
tokenizer = "/models/tokenizer.json"
score_threshold = 0.25 # tuned

[director]
mode = "auto"

[output]
width = 1280
height = 720 # tall enough
fps = 30
# Sound from the desk.
audio_source = "board"
# Where it goes.
rtmp_url = "rtmp://live.example.com/app/sk-4242"
record_path = "recordings/show.mp4"
"#;

/// The desk of [`STUDIO`].
fn desk() -> Device {
    Device {
        uid: "USB:Desk:1".into(),
        name: "FOH desk".into(),
        channels: Some((3, 4)),
    }
}

/// What `text` gives, as a studio file in [`DIR`].
fn read(text: &str) -> Settings {
    current_settings(text, Path::new(DIR))
}

/// `text` as the engine loads it: parsed, its paths resolved and its
/// values validated.
fn loaded(text: &str) -> StudioConfig {
    let mut config = StudioConfig::parse(text, false).unwrap_or_else(|e| panic!("{e}\n{text}"));
    config.resolve_paths(Path::new(DIR));
    config.validate().unwrap_or_else(|e| panic!("{e}\n{text}"));
    config
}

/// `text` with `change` made to its settings. The result loads, and reads
/// back as the settings written.
fn write(text: &str, change: impl FnOnce(&mut Settings)) -> String {
    let mut wanted = read(text);
    change(&mut wanted);
    let out = settings_text(text, &wanted, Path::new(DIR), Path::new(HOME))
        .unwrap_or_else(|e| panic!("{e}"));
    loaded(&out);
    assert_eq!(read(&out), wanted, "{out}");
    out
}

/// The lines only `before` has and the lines only `after` has, each
/// sorted.
fn diff(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
    for line in before.lines() {
        *counts.entry(line).or_default() += 1;
    }
    for line in after.lines() {
        *counts.entry(line).or_default() -= 1;
    }
    let lines = |keep: fn(i64) -> bool| -> Vec<String> {
        let kept = counts.iter().filter(|(_, n)| keep(**n));
        kept.flat_map(|(line, n)| {
            std::iter::repeat_n((*line).to_owned(), n.unsigned_abs() as usize)
        })
        .collect()
    };
    (lines(|n| n > 0), lines(|n| n < 0))
}

/// Asserts that `after` is `before` without the lines `gone` and with the
/// lines `new`, whatever their order.
#[track_caller]
fn assert_diff(before: &str, after: &str, gone: &[&str], new: &[&str]) {
    let sorted = |lines: &[&str]| {
        let mut lines: Vec<String> = lines.iter().map(|l| (*l).to_owned()).collect();
        lines.sort();
        lines
    };
    assert_eq!(diff(before, after), (sorted(gone), sorted(new)), "{after}");
}

#[test]
fn reading_gives_what_the_file_says_and_the_engines_defaults_for_the_rest() {
    let now = read(STUDIO);
    assert_eq!(now.sound, Sound::Device(desk()));
    assert_eq!(now.detector, Detector::Owl);
    assert_eq!(
        now.output,
        Output {
            width: 1280,
            height: 720,
            fps: 30,
            video_bitrate_kbps: 6000,
            encoder: EncoderSetting::Auto,
            stream: "rtmp://live.example.com/app/sk-4242".into(),
            recording: "recordings/show.mp4".into(),
        }
    );
    // Printed, as a log or a failed check would, the stream key stays out.
    let printed = format!("{now:?}");
    assert!(!printed.contains("sk-4242"), "{}", printed.len());
    assert!(
        printed.contains("stream: \"<hidden>\""),
        "{}",
        printed.len()
    );
    // The values the engine itself would run this file with.
    let config = loaded(STUDIO);
    assert_eq!(
        config.output.video_bitrate_kbps,
        now.output.video_bitrate_kbps
    );
    assert_eq!(config.output.encoder, now.output.encoder);

    // No file, or one that is not TOML: silent, no detector, defaults.
    for text in ["", "not = [toml"] {
        let none = read(text);
        assert_eq!((none.sound, none.detector), (Sound::Silent, Detector::Off));
        assert_eq!((none.output.width, none.output.height), (1920, 1080));
        assert_eq!((none.output.stream.as_str(), none.output.fps), ("", 30));
    }
    // The examples: the video's own sound with OWLv2, and SAM 3.1.
    let example = read(TEMPLATE);
    assert_eq!(
        (example.sound, example.detector),
        (Sound::Video, Detector::Owl)
    );
    assert_eq!(read(SAM_EXAMPLE).detector, Detector::Sam);
    // An audio file is read against the studio's folder; one number for
    // `channels` is that channel on both sides.
    let file = STUDIO.replace("audio_source = \"board\"", "audio_source = \"spare\"");
    assert_eq!(read(&file).sound, Sound::File("/s/spare.wav".into()));
    let mono = STUDIO.replace("channels = [3, 4]", "channels = [5]");
    let Sound::Device(device) = read(&mono).sound else {
        panic!("a device");
    };
    assert_eq!(device.channels, Some((5, 5)));
}

#[test]
fn writing_back_what_was_read_changes_nothing() {
    let demo = include_str!("../../../../../config/demo.toml");
    let capture = include_str!("../../../../../config/capture.example.toml");
    for text in [
        STUDIO,
        TEMPLATE,
        SAM_EXAMPLE,
        demo,
        capture,
        "",
        "# only a comment\n",
    ] {
        let same = settings_text(text, &read(text), Path::new(DIR), Path::new(HOME)).unwrap();
        assert_eq!(same, text);
    }
    assert_eq!(read(demo).detector, Detector::Synthetic);
    // A change elsewhere keeps the test detector's table.
    let out = write(demo, |s| s.output.fps = 25);
    assert_diff(demo, &out, &["fps = 30"], &["fps = 25"]);
}

#[test]
fn the_videos_own_sound_takes_over_from_the_desk() {
    let out = write(STUDIO, |s| s.sound = Sound::Video);
    // The desk's entry goes with its comment, so it is not kept open; the
    // other input, the queries and every comment elsewhere stay.
    assert_diff(
        STUDIO,
        &out,
        &[
            "# The desk.",
            "[[audio_inputs]]",
            "id = \"board\"",
            "name = \"FOH desk\"",
            "kind = \"device\"",
            "uid = \"USB:Desk:1\" # never retype me",
            "channels = [3, 4]",
            "channel_count = 32",
            "",
            "audio = false # the desk is better",
            "audio_source = \"board\"",
        ],
        &[
            "audio = true # the desk is better",
            "audio_source = \"hall\"",
        ],
    );
    assert!(out.contains("# A second feed nobody listens to.\n[[audio_inputs]]\nid = \"spare\""));
    assert!(out.contains("# Sound from the desk.\naudio_source = \"hall\""));
    let config = loaded(&out);
    assert_eq!(config.audio_inputs.len(), 1);
    assert_eq!(config.output.audio_source.as_deref(), Some("hall"));
}

#[test]
fn another_device_or_other_channels_rewrite_the_entry_in_place() {
    // Other channels of the same desk: one line.
    let out = write(STUDIO, |s| {
        s.sound = Sound::Device(Device {
            channels: Some((7, 8)),
            ..desk()
        });
    });
    assert_diff(STUDIO, &out, &["channels = [3, 4]"], &["channels = [7, 8]"]);

    // The first two channels: the pick goes.
    let out = write(STUDIO, |s| {
        s.sound = Sound::Device(Device {
            channels: None,
            ..desk()
        });
    });
    assert_diff(STUDIO, &out, &["channels = [3, 4]"], &[]);

    // A microphone instead: the entry keeps its id (so the output's key
    // stays right) and its comments, and loses what described the desk.
    let microphone = Device {
        uid: "BuiltInMicrophoneDevice".into(),
        name: "MacBook Pro Microphone".into(),
        channels: None,
    };
    let out = write(STUDIO, |s| s.sound = Sound::Device(microphone.clone()));
    assert_diff(
        STUDIO,
        &out,
        &[
            "name = \"FOH desk\"",
            "uid = \"USB:Desk:1\" # never retype me",
            "channels = [3, 4]",
            "channel_count = 32",
        ],
        &[
            "name = \"MacBook Pro Microphone\"",
            "uid = \"BuiltInMicrophoneDevice\" # never retype me",
        ],
    );
    assert!(
        out.contains("# The desk.\n[[audio_inputs]]\nid = \"board\""),
        "{out}"
    );
    let config = loaded(&out);
    assert_eq!(
        config.audio_inputs[1].input.device_uid(),
        Some("BuiltInMicrophoneDevice")
    );
    assert_eq!(config.output.audio_source.as_deref(), Some("board"));
}

#[test]
fn an_audio_file_reuses_its_entry_or_rewrites_the_program_input() {
    // The spare input already plays this file: it becomes program sound and
    // the desk's entry goes.
    let out = write(STUDIO, |s| s.sound = Sound::File("/s/spare.wav".into()));
    assert!(out.contains("audio_source = \"spare\""), "{out}");
    assert!(
        !out.contains("USB:Desk:1") && out.contains("path = \"spare.wav\""),
        "{out}"
    );
    assert_eq!(loaded(&out).audio_inputs.len(), 1);

    // Another file: the desk's entry becomes a file input, looped.
    let out = write(STUDIO, |s| {
        s.sound = Sound::File("/media/Sunday mix.wav".into())
    });
    assert_diff(
        STUDIO,
        &out,
        &[
            "name = \"FOH desk\"",
            "kind = \"device\"",
            "uid = \"USB:Desk:1\" # never retype me",
            "channels = [3, 4]",
            "channel_count = 32",
        ],
        &[
            "name = \"Sunday mix\"",
            "kind = \"file\"",
            "path = \"/media/Sunday mix.wav\"",
            "loop_playback = true",
        ],
    );
    let config = loaded(&out);
    assert_eq!(config.output.audio_source.as_deref(), Some("board"));
    assert_eq!(
        config.audio_inputs[1].input.path(),
        Some(Path::new("/media/Sunday mix.wav"))
    );
    // From that file to a third: the path alone, the loop setting kept.
    let third = write(
        &out.replace("loop_playback = true", "loop_playback = false"),
        |s| {
            s.sound = Sound::File("/media/third.wav".into());
        },
    );
    assert!(
        third.contains("path = \"/media/third.wav\"\nloop_playback = false"),
        "{third}"
    );
    assert!(third.contains("name = \"third\""), "{third}");
}

#[test]
fn no_sound_removes_the_key_and_the_program_input() {
    let out = write(STUDIO, |s| s.sound = Sound::Silent);
    assert!(
        !out.contains("audio_source") && !out.contains("USB:Desk:1"),
        "{out}"
    );
    assert!(
        out.contains("id = \"spare\""),
        "an input nobody chose is left alone"
    );
    let config = loaded(&out);
    assert_eq!(config.output.audio_source, None);
    // Sound that moves away from one input leaves the other alone, and
    // the last input takes the list with it.
    let spare = STUDIO.replace("audio_source = \"board\"", "audio_source = \"spare\"");
    let out = write(&spare, |s| s.sound = Sound::Video);
    assert!(
        !out.contains("id = \"spare\"") && out.contains("id = \"board\""),
        "{out}"
    );
    let out = write(&out, |s| s.sound = Sound::Device(desk()));
    assert!(out.contains("audio_source = \"board\""), "{out}");
    let out = write(&out, |s| s.sound = Sound::Silent);
    assert!(!out.contains("audio_inputs"), "{out}");
    assert!(loaded(&out).audio_inputs.is_empty());
}

#[test]
fn a_first_device_goes_after_the_sources_and_leaves_as_it_came() {
    let desk = Sound::Device(desk());
    let out = write(TEMPLATE, |s| s.sound = desk.clone());
    // The lines under the video source stay under it; the new input sits
    // between them and the next paragraph.
    let entry = "# ignore = [{ x = 0.0, y = 0.8, w = 1.0, h = 0.2 }]\n\n[[audio_inputs]]\n\
                 id = \"sound\"\nname = \"FOH desk\"\nkind = \"device\"\nuid = \"USB:Desk:1\"\n\
                 channels = [3, 4]\n\n# Program audio from the soundboard";
    assert!(out.contains(entry), "{out}");
    assert_diff(
        TEMPLATE,
        &out,
        &["audio_source = \"cam-1\""],
        &[
            "[[audio_inputs]]",
            "id = \"sound\"",
            "name = \"FOH desk\"",
            "kind = \"device\"",
            "uid = \"USB:Desk:1\"",
            "channels = [3, 4]",
            "",
            "audio_source = \"sound\"",
        ],
    );
    assert_eq!(loaded(&out).output.audio_source.as_deref(), Some("sound"));
    // Back to the video's own sound: the file is the template again.
    assert_eq!(write(&out, |s| s.sound = Sound::Video), TEMPLATE);

    // A comment that runs on to the next table's header is that table's.
    let tight = "[[sources]]\nid = \"sound\"\nkind = \"file\"\npath = \"a.mp4\"\n# Ours.\n\
                 [[queries]]\nname = \"A\"\nprompt = \"a person\"\n";
    let out = write(tight, |s| s.sound = desk.clone());
    // "sound" is the source's id, so the input takes the next free one,
    // and a studio without an [output] table gets one.
    assert!(
        out.contains("path = \"a.mp4\"\n\n[[audio_inputs]]\nid = \"sound-2\""),
        "{out}"
    );
    assert!(out.contains("\n# Ours.\n[[queries]]"), "{out}");
    assert!(
        out.ends_with("\n[output]\naudio_source = \"sound-2\"\n"),
        "{out}"
    );
}

#[test]
fn sound_that_cannot_be_is_refused_and_says_why() {
    let capture = include_str!("../../../../../config/capture.example.toml");
    let mut wanted = read(capture);
    assert_eq!(wanted.sound, Sound::Silent);
    wanted.sound = Sound::Video;
    let err = settings_text(capture, &wanted, Path::new(DIR), Path::new(HOME)).unwrap_err();
    assert!(err.contains("plays no video file"), "{err}");
    wanted.sound = Sound::Device(Device {
        uid: " ".into(),
        name: String::new(),
        channels: None,
    });
    let err = settings_text(capture, &wanted, Path::new(DIR), Path::new(HOME)).unwrap_err();
    assert_eq!(err, "choose an audio device");
    wanted.sound = Sound::File("".into());
    assert!(settings_text(capture, &wanted, Path::new(DIR), Path::new(HOME)).is_err());
    // A file that is not TOML is not edited; the error does not quote it.
    let broken = format!("{STUDIO}rtmp_url = \"rtmp://live.example.com/app/sk-4242\n");
    let err = settings_text(&broken, &wanted, Path::new(DIR), Path::new(HOME)).unwrap_err();
    assert!(err.contains("not valid TOML"), "{err}");
    assert!(!err.contains("sk-4242"), "{err}");
}

#[test]
fn turning_the_detector_off_keeps_its_place_and_the_comment_above() {
    let out = write(STUDIO, |s| s.detector = Detector::Off);
    assert_diff(
        STUDIO,
        &out,
        &[
            "kind = \"owl\"",
            "model = \"/models/detector.onnx\"",
            "tokenizer = \"/models/tokenizer.json\"",
            "score_threshold = 0.25 # tuned",
        ],
        &["kind = \"none\""],
    );
    assert!(
        out.contains("# Our detector.\n[detector]\nkind = \"none\"\n\n[director]"),
        "{out}"
    );
    assert!(matches!(loaded(&out).detector, DetectorSettings::None));
}

#[test]
fn a_detector_turned_on_gets_the_examples_table() {
    let off = write(STUDIO, |s| s.detector = Detector::Off);
    // In a studio file elsewhere, the model paths are absolute: the
    // examples' own, read against their folder, without the `..`.
    let owl = write(&off, |s| s.detector = Detector::Owl);
    assert!(
        owl.contains("# Our detector.\n[detector]\nkind = \"owl\"\n"),
        "{owl}"
    );
    assert!(
        owl.contains("model = \"/opt/ac/models/owlv2-split-onnx/detector.onnx\""),
        "{owl}"
    );
    assert!(
        owl.contains("score_threshold = 0.3\n"),
        "the example's tuning: {owl}"
    );
    let DetectorSettings::Owl {
        text_encoder,
        tokenizer,
        use_coreml,
        ..
    } = loaded(&owl).detector
    else {
        panic!("OWLv2");
    };
    assert_eq!(
        text_encoder.as_deref(),
        Some(Path::new(
            "/opt/ac/models/owlv2-split-onnx/text_encoder.onnx"
        ))
    );
    assert_eq!(
        tokenizer,
        Path::new("/opt/ac/models/owlv2-split-onnx/tokenizer.json")
    );
    assert_eq!(use_coreml, Some(true));

    let sam = write(&owl, |s| s.detector = Detector::Sam);
    let DetectorSettings::Sidecar(sidecar) = loaded(&sam).detector else {
        panic!("SAM 3.1");
    };
    assert_eq!(
        sidecar.command,
        [
            "/opt/ac/models/sam3/.venv/bin/python",
            "/opt/ac/sidecars/sam3-mlx/server.py",
            "--backend",
            "mlx",
            "--model",
            "/opt/ac/models/sam31-mlx",
            "--side",
            "672",
        ]
    );
    assert!((sidecar.score_threshold - 0.3).abs() < 1e-6);
    assert!(
        sam.contains("# Our detector.\n[detector]\nkind = \"sidecar\"\n"),
        "{sam}"
    );
    assert!(!sam.contains("owlv2"), "{sam}");

    // In the examples' own folder the paths stay as the examples write
    // them, so the folder can move with its models.
    let mut wanted = read(&off);
    wanted.detector = Detector::Sam;
    let home = settings_text(&off, &wanted, Path::new(HOME), Path::new(HOME)).unwrap();
    assert!(
        home.contains("  \"../models/sam3/.venv/bin/python\",\n"),
        "{home}"
    );
    wanted.detector = Detector::Owl;
    let home = settings_text(&off, &wanted, Path::new(HOME), Path::new(HOME)).unwrap();
    assert!(home.contains("tokenizer = \"../models/owlv2-split-onnx/tokenizer.json\""));
}

#[test]
fn the_same_detector_keeps_the_operators_tuning() {
    // Everything else changes; the detector's table does not.
    let out = write(STUDIO, |s| {
        s.sound = Sound::Silent;
        s.output.fps = 60;
        s.output.encoder = EncoderSetting::Libx264;
    });
    let table = "# Our detector.\n[detector]\nkind = \"owl\"\nmodel = \"/models/detector.onnx\"\n\
                 tokenizer = \"/models/tokenizer.json\"\nscore_threshold = 0.25 # tuned\n";
    assert!(out.contains(table), "{out}");
    // The same holds for a hand-written sidecar.
    let own = STUDIO.replace(
        "kind = \"owl\"\nmodel = \"/models/detector.onnx\"\ntokenizer = \"/models/tokenizer.json\"\n\
         score_threshold = 0.25 # tuned\n",
        "kind = \"sidecar\"\ncommand = [\"/usr/bin/python3\", \"/opt/own/server.py\"] # mine\n",
    );
    assert_eq!(read(&own).detector, Detector::Sam);
    let out = write(&own, |s| s.output.width = 1920);
    assert!(out.contains("command = [\"/usr/bin/python3\", \"/opt/own/server.py\"] # mine"));
}

#[test]
fn the_note_of_a_detector_left_off_goes_when_one_is_chosen() {
    let why = "The OWLv2 model files are not installed.";
    let made = without_detector(TEMPLATE, why).unwrap();
    let note = "# person_words = [\"puppeteer\"]\n\n# The detector was turned off when this file \
                was made:\n# The OWLv2 model files are not installed.\n# Without a detector only \
                the wide shots exist. Turn one on in the window with\n# Settings… once it is \
                installed.\n[detector]\nkind = \"none\"\n";
    assert!(made.contains(note), "{made}");
    assert_eq!(read(&made).detector, Detector::Off);
    loaded(&made);
    // Chosen later in Settings, in the examples' folder: the template's
    // own table is back, and so the whole file is the template again.
    let mut wanted = read(&made);
    wanted.detector = Detector::Owl;
    let on = settings_text(&made, &wanted, Path::new(HOME), Path::new(HOME)).unwrap();
    assert_eq!(on, TEMPLATE);
    // The note of a build before this one goes too, and a comment of the
    // operator's above it stays.
    let old = "# Mine.\n# The example's OWLv2 detector was turned off when this file was made:\n\
               # this build lacks the `onnx` feature or the model files were missing.\n\
               [detector]\nkind = \"none\"\n";
    let studio = format!("[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n\n{old}");
    let on = write(&studio, |s| s.detector = Detector::Sam);
    assert!(
        on.contains("path = \"a.mp4\"\n\n# Mine.\n[detector]\nkind = \"sidecar\""),
        "{on}"
    );
}

#[test]
fn output_settings_change_one_key_each() {
    let out = write(STUDIO, |s| {
        s.output.width = 1920;
        s.output.height = 1080;
        s.output.fps = 25;
    });
    assert_diff(
        STUDIO,
        &out,
        &["width = 1280", "height = 720 # tall enough", "fps = 30"],
        &["width = 1920", "height = 1080 # tall enough", "fps = 25"],
    );
    // The camera's own `width`, `height` and `fps` are another table's.
    assert!(out.contains("unique_id = \"0xBB\"\nwidth = 1280\nheight = 720\nfps = 30\n"));

    // Keys the file did not have are added to the table.
    let out = write(STUDIO, |s| {
        s.output.video_bitrate_kbps = 4500;
        s.output.encoder = EncoderSetting::Videotoolbox;
    });
    assert_diff(
        STUDIO,
        &out,
        &[],
        &["video_bitrate_kbps = 4500", "encoder = \"videotoolbox\""],
    );
    let config = loaded(&out);
    assert_eq!(config.output.video_bitrate_kbps, 4500);
    assert_eq!(config.output.encoder, EncoderSetting::Videotoolbox);
    let auto = write(&out, |s| s.output.encoder = EncoderSetting::Auto);
    assert!(auto.contains("encoder = \"auto\""), "{auto}");
}

#[test]
fn destinations_are_stored_and_cleared_without_losing_their_comments() {
    let out = write(STUDIO, |s| {
        s.output.stream = "rtmps://a.example/live/new-key".into();
        s.output.recording = "/Users/me/Movies/sunday.mp4".into();
    });
    assert_diff(
        STUDIO,
        &out,
        &[
            "rtmp_url = \"rtmp://live.example.com/app/sk-4242\"",
            "record_path = \"recordings/show.mp4\"",
        ],
        &[
            "rtmp_url = \"rtmps://a.example/live/new-key\"",
            "record_path = \"/Users/me/Movies/sunday.mp4\"",
        ],
    );
    // Cleared: none, as the engine reads an empty one, and the comment
    // above the key stays.
    let out = write(STUDIO, |s| s.output.stream.clear());
    assert!(out.contains("# Where it goes.\nrtmp_url = \"\"\n"), "{out}");
    assert!(!out.contains("sk-4242"), "{out}");
    let config = loaded(&out);
    assert_eq!(config.output.rtmp_url.as_deref(), Some(""));

    // A studio with no destinations and no [output] table at all.
    let bare = "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n";
    assert_eq!(write(bare, |s| s.output.recording.clear()), bare);
    let out = write(bare, |s| {
        s.output.stream = "rtmp://a.example/live/key".into()
    });
    assert_eq!(
        out,
        format!("{bare}\n[output]\nrtmp_url = \"rtmp://a.example/live/key\"\n")
    );
    // An inline table is edited too, and takes a new key at its end.
    let inline = format!("output = {{ fps = 30 }}\n{bare}");
    let out = write(&inline, |s| s.output.fps = 50);
    assert!(out.starts_with("output = { fps = 50 }\n"), "{out}");
    let out = write(&inline, |s| {
        s.output.recording = "show.mp4".into();
        s.output.width = 1280;
    });
    let line = "output = { fps = 30, width = 1280, record_path = \"show.mp4\" }\n";
    assert!(out.starts_with(line), "{out}");
    // Written as closely as the operator wrote it, it stays so: what
    // stood before the closing brace stands there still, and a key that
    // was not written keeps its spacing.
    for (was, is) in [
        ("{fps = 30}", "{fps = 30, width = 1280}"),
        ("{ fps = 30  }", "{ fps = 30, width = 1280  }"),
        (
            "{ height = 720 , fps = 30 }",
            "{ height = 720 , fps = 30, width = 1280 }",
        ),
        ("{}", "{ width = 1280 }"),
    ] {
        let out = write(&format!("output = {was}\n{bare}"), |s| {
            s.output.width = 1280
        });
        assert_eq!(out, format!("output = {is}\n{bare}"), "{was}");
    }
    // A key that is there is changed where it stands, also the last one.
    let spaced = format!("output = {{ height = 720 , fps = 30  }}\n{bare}");
    let out = write(&spaced, |s| s.output.fps = 50);
    assert_eq!(
        out,
        format!("output = {{ height = 720 , fps = 50  }}\n{bare}")
    );
    // Braces around several lines keep their lines, the last brace its own.
    let lines = format!("output = {{\n  fps = 30,\n  height = 720\n}}\n{bare}");
    let out = write(&lines, |s| s.output.width = 1280);
    let after = "output = {\n  fps = 30,\n  height = 720, width = 1280\n}\n";
    assert_eq!(out, format!("{after}{bare}"));
}

#[test]
fn the_sound_delay_is_one_key_of_the_output_table() {
    // A file that does not name it has none, as the engine reads it.
    assert_eq!(read(STUDIO).sound_delay_ms, 0);
    assert_eq!(loaded(STUDIO).output.audio_delay_ms, 0);
    assert_eq!(read("").sound_delay_ms, 0);

    // Set, it is one new line of `[output]` and the engine runs with it.
    let out = write(STUDIO, |s| s.sound_delay_ms = 120);
    assert_diff(STUDIO, &out, &[], &["audio_delay_ms = 120"]);
    assert_eq!(loaded(&out).output.audio_delay_ms, 120);
    let output = out.split("[output]").nth(1).expect("the table");
    assert!(output.contains("audio_delay_ms = 120"), "{out}");

    // Changed, the line is rewritten where it stands and keeps its
    // comment; below zero (the picture later) is as good a value.
    let noted = out.replace(
        "audio_delay_ms = 120",
        "audio_delay_ms = 120 # clapped on Sunday",
    );
    assert_eq!(read(&noted).sound_delay_ms, 120);
    let back = write(&noted, |s| s.sound_delay_ms = -40);
    assert_diff(
        &noted,
        &back,
        &["audio_delay_ms = 120 # clapped on Sunday"],
        &["audio_delay_ms = -40 # clapped on Sunday"],
    );
    assert_eq!(loaded(&back).output.audio_delay_ms, -40);
    // Written back as read, nothing changes; neither does another
    // setting's change touch it.
    let same = settings_text(&noted, &read(&noted), Path::new(DIR), Path::new(HOME)).unwrap();
    assert_eq!(same, noted);
    let other = write(&noted, |s| s.output.fps = 25);
    assert_diff(&noted, &other, &["fps = 30"], &["fps = 25"]);

    // A studio with no `[output]` table gets one for it.
    let bare = "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n";
    assert_eq!(
        write(bare, |s| s.sound_delay_ms = 250),
        format!("{bare}\n[output]\naudio_delay_ms = 250\n")
    );
    // An inline table gets the key, read from it and changed in it.
    let inline = format!("output = {{ fps = 30 }}\n{bare}");
    assert_eq!(read(&inline).sound_delay_ms, 0);
    let set = write(&inline, |s| s.sound_delay_ms = 80);
    let line = "output = { fps = 30, audio_delay_ms = 80 }\n";
    assert_eq!(set, format!("{line}{bare}"));
    assert_eq!(read(&set).sound_delay_ms, 80);
    assert_eq!(loaded(&set).output.audio_delay_ms, 80);
    let changed = write(&set, |s| s.sound_delay_ms = -80);
    let line = "output = { fps = 30, audio_delay_ms = -80 }\n";
    assert_eq!(changed, format!("{line}{bare}"));
    // The ends of what the engine takes are written and load.
    for ms in [*SOUND_DELAYS.start(), *SOUND_DELAYS.end()] {
        let out = write(STUDIO, |s| s.sound_delay_ms = ms);
        assert_eq!(loaded(&out).output.audio_delay_ms, ms);
    }
}

#[test]
fn a_sound_delay_no_engine_takes_is_read_as_written_or_as_none() {
    // Out of range: read as it stands, so the panel shows what the file
    // says and the engine's own message names the trouble.
    let far = STUDIO.replace("fps = 30\n#", "fps = 30\naudio_delay_ms = 5000\n#");
    assert_ne!(far, STUDIO);
    assert_eq!(read(&far).sound_delay_ms, 5000);
    let config = StudioConfig::parse(&far, false).expect("it parses");
    let refused = config.validate().expect_err("out of range").to_string();
    assert!(
        refused.contains("output: audio_delay_ms = 5000 is outside -500..=2000"),
        "{refused}"
    );
    // No count of milliseconds at all: none, and the file does not load.
    for value in ["12.5", "\"late\"", "99999999999"] {
        let odd = far.replace(
            "audio_delay_ms = 5000",
            &format!("audio_delay_ms = {value}"),
        );
        assert_eq!(read(&odd).sound_delay_ms, 0, "{value}");
        assert!(StudioConfig::parse(&odd, false).is_err(), "{value}");
    }
}
