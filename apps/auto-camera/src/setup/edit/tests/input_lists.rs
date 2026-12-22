//! Tests of the Sound setting against the three ways a studio file holds
//! its audio inputs: one inline list (`audio_inputs = [ { .. } ]`),
//! `[[audio_inputs]]` headers, and no list at all. In each, a new input
//! joins what is there, the other inputs stay with their comments, and the
//! result loads as the engine loads it.

use super::*;
use crate::setup::Camera;

/// A studio written by hand: its audio inputs are one inline list with a
/// comment above and beside its entries, and the desk is program sound.
const INLINE: &str = r#"# My church.
schema = 1
# Sound comes in here.
audio_inputs = [
  # A second feed nobody listens to.
  { id = "spare", kind = "file", path = "spare.wav" },
  # The desk.
  { id = "board", name = "FOH desk", kind = "device", uid = "USB:Desk:1", channels = [3, 4] }, # never retype me
]

# The hall.
[[sources]]
id = "hall"
kind = "file"
path = "sermon.mp4"

[output]
# Sound from the desk.
audio_source = "board"
"#;

/// The desk's line of [`INLINE`].
const BOARD: &str = "  { id = \"board\", name = \"FOH desk\", kind = \"device\", uid = \
                     \"USB:Desk:1\", channels = [3, 4] }, # never retype me";

/// A studio whose inline list is on one line; the video's own sound is
/// program sound.
const ONE_LINE: &str = r#"audio_inputs = [{ id = "spare", kind = "file", path = "spare.wav" }]

[[sources]]
id = "hall"
kind = "file"
path = "sermon.mp4"

[output]
audio_source = "hall"
"#;

/// A device that no input of the studios here names.
fn microphone() -> Device {
    Device {
        uid: "BuiltInMicrophoneDevice".into(),
        name: "MacBook Pro Microphone".into(),
        channels: None,
    }
}

/// The ids of the audio inputs `text` loads with, in order.
fn input_ids(text: &str) -> Vec<String> {
    let inputs = loaded(text).audio_inputs;
    inputs.iter().map(|i| i.id.to_string()).collect()
}

/// `text` with program sound taken from the video `hall` instead of the
/// desk.
fn from_the_video(text: &str) -> String {
    let key = "audio_source = \"board\"";
    assert_eq!(text.matches(key).count(), 1);
    text.replace(key, "audio_source = \"hall\"")
}

#[test]
fn an_inline_list_is_read_like_headers() {
    assert_eq!(read(INLINE).sound, Sound::Device(desk()));
    let spare = INLINE.replace("audio_source = \"board\"", "audio_source = \"spare\"");
    assert_eq!(read(&spare).sound, Sound::File("/s/spare.wav".into()));
    assert_eq!(read(&from_the_video(INLINE)).sound, Sound::Video);
    assert_eq!(input_ids(INLINE), ["spare", "board"]);
    // Written back as read, the file is the same text.
    let same = settings_text(INLINE, &read(INLINE), Path::new(DIR), Path::new(HOME));
    assert_eq!(same.unwrap(), INLINE);
}

#[test]
fn a_new_input_joins_an_inline_list_and_the_others_stay() {
    let video = from_the_video(INLINE);
    let out = write(&video, |s| s.sound = Sound::Device(microphone()));
    // One new line in the list and the key that names it: nothing else.
    let new = "  { id = \"sound\", name = \"MacBook Pro Microphone\", kind = \"device\", uid = \
               \"BuiltInMicrophoneDevice\" },";
    assert_diff(
        &video,
        &out,
        &["audio_source = \"hall\""],
        &[new, "audio_source = \"sound\""],
    );
    // It follows the last entry, whose comment stays on that entry's line.
    assert!(out.contains(&format!("{BOARD}\n{new}\n]\n")), "{out}");
    assert_eq!(input_ids(&out), ["spare", "board", "sound"]);
    assert_eq!(loaded(&out).output.audio_source.as_deref(), Some("sound"));
    // Back to the video's own sound: the file is as it was.
    assert_eq!(write(&out, |s| s.sound = Sound::Video), video);

    // A list on one line stays on one line.
    let out = write(ONE_LINE, |s| s.sound = Sound::Device(microphone()));
    assert!(
        out.starts_with(
            "audio_inputs = [{ id = \"spare\", kind = \"file\", path = \"spare.wav\" }, { id = \
             \"sound\", name = \"MacBook Pro Microphone\", kind = \"device\", uid = \
             \"BuiltInMicrophoneDevice\" }]\n\n[[sources]]\n"
        ),
        "{out}"
    );
    assert_eq!(input_ids(&out), ["spare", "sound"]);
    assert_eq!(write(&out, |s| s.sound = Sound::Video), ONE_LINE);

    // An id an inline input has is taken.
    let taken = ONE_LINE.replace("id = \"spare\"", "id = \"sound\"");
    let out = write(&taken, |s| s.sound = Sound::Device(microphone()));
    assert_eq!(input_ids(&out), ["sound", "sound-2"]);
    assert_eq!(loaded(&out).output.audio_source.as_deref(), Some("sound-2"));
}

#[test]
fn the_program_input_of_an_inline_list_is_rewritten_where_it_is() {
    // Other channels of the same desk: its line, and on it one value.
    let out = write(INLINE, |s| {
        s.sound = Sound::Device(Device {
            channels: Some((7, 8)),
            ..desk()
        });
    });
    let other = BOARD.replace("[3, 4]", "[7, 8]");
    assert_diff(INLINE, &out, &[BOARD], &[&other]);

    // The first two channels: the pick, the entry's last key, goes.
    let out = write(INLINE, |s| {
        s.sound = Sound::Device(Device {
            channels: None,
            ..desk()
        });
    });
    let first_two = BOARD.replace(", channels = [3, 4] }", " }");
    assert_diff(INLINE, &out, &[BOARD], &[&first_two]);

    // A microphone instead: the entry keeps its id, its place and the
    // comments around it.
    let out = write(INLINE, |s| s.sound = Sound::Device(microphone()));
    let entry = "  # The desk.\n  { id = \"board\", name = \"MacBook Pro Microphone\", kind = \
                 \"device\", uid = \"BuiltInMicrophoneDevice\" }, # never retype me\n]\n";
    assert!(out.contains(entry), "{out}");
    assert_eq!(input_ids(&out), ["spare", "board"]);
    assert_eq!(loaded(&out).output.audio_source.as_deref(), Some("board"));

    // An audio file instead: a file input's keys, looped.
    let out = write(INLINE, |s| {
        s.sound = Sound::File("/media/Sunday mix.wav".into())
    });
    let entry = "  { id = \"board\", name = \"Sunday mix\", kind = \"file\", path = \
                 \"/media/Sunday mix.wav\", loop_playback = true }, # never retype me\n]\n";
    assert!(out.contains(entry), "{out}");
    assert_eq!(input_ids(&out), ["spare", "board"]);
}

#[test]
fn sound_that_moves_away_takes_only_its_own_inline_entry() {
    // The desk's entry goes with the comment above it and the one beside
    // it; the other input and its comment stay.
    let out = write(INLINE, |s| s.sound = Sound::Video);
    assert_diff(
        INLINE,
        &out,
        &["  # The desk.", BOARD, "audio_source = \"board\""],
        &["audio_source = \"hall\""],
    );
    assert_eq!(input_ids(&out), ["spare"]);
    let silent = write(INLINE, |s| s.sound = Sound::Silent);
    assert!(!silent.contains("audio_source"), "{silent}");
    assert_eq!(input_ids(&silent), ["spare"]);

    // The file the other entry plays: that entry is pointed at, as it is
    // written, and the desk's goes.
    let out = write(INLINE, |s| s.sound = Sound::File("/s/spare.wav".into()));
    assert_diff(
        INLINE,
        &out,
        &["  # The desk.", BOARD, "audio_source = \"board\""],
        &["audio_source = \"spare\""],
    );

    // The last entry leaves the key, and the comment above it, in place,
    // and the next input goes into that list.
    let one = "# Sound comes in here.\naudio_inputs = [{ id = \"board\", kind = \"device\", uid = \
               \"USB:Desk:1\" }]\n\n[[sources]]\nid = \"hall\"\nkind = \"file\"\npath = \
               \"sermon.mp4\"\n\n[output]\naudio_source = \"board\"\n";
    let out = write(one, |s| s.sound = Sound::Video);
    assert!(
        out.starts_with("# Sound comes in here.\naudio_inputs = []\n\n[[sources]]\n"),
        "{out}"
    );
    assert!(loaded(&out).audio_inputs.is_empty());
    let out = write(&out, |s| s.sound = Sound::Device(desk()));
    assert!(
        out.starts_with(
            "# Sound comes in here.\naudio_inputs = [{ id = \"sound\", name = \"FOH desk\", kind \
             = \"device\", uid = \"USB:Desk:1\", channels = [3, 4] }]\n\n[[sources]]\n"
        ),
        "{out}"
    );
    assert!(!out.contains("[[audio_inputs]]"), "{out}");
}

#[test]
fn a_new_input_joins_the_headers_and_the_others_stay() {
    // The studio of the other tests, its sound taken from the video: both
    // inputs are ones the operator wrote and the program does not use.
    let video = from_the_video(STUDIO).replace("audio = false", "audio = true");
    assert_eq!(read(&video).sound, Sound::Video);
    let out = write(&video, |s| s.sound = Sound::Device(microphone()));
    assert_diff(
        &video,
        &out,
        &["audio_source = \"hall\""],
        &[
            "[[audio_inputs]]",
            "id = \"sound\"",
            "name = \"MacBook Pro Microphone\"",
            "kind = \"device\"",
            "uid = \"BuiltInMicrophoneDevice\"",
            "",
            "audio_source = \"sound\"",
        ],
    );
    // After the last input, before the next paragraph and its comment.
    let entry = "channel_count = 32\n\n[[audio_inputs]]\nid = \"sound\"\nname = \"MacBook Pro \
                 Microphone\"\nkind = \"device\"\nuid = \"BuiltInMicrophoneDevice\"\n\n# Keep \
                 this query.\n[[queries]]";
    assert!(out.contains(entry), "{out}");
    assert_eq!(input_ids(&out), ["spare", "board", "sound"]);
    // Back to the video's own sound: the file is as it was.
    assert_eq!(write(&out, |s| s.sound = Sound::Video), video);
}

#[test]
fn a_file_without_the_list_gets_headers_and_keeps_its_comments() {
    let before = "\
# My studio.
[[sources]]
id = \"hall\" # the main room
kind = \"file\"
path = \"sermon.mp4\"
# start_s = 10.0

# Where it goes.
[output]
audio_source = \"hall\" # the video's own track
";
    let out = write(before, |s| s.sound = Sound::Device(desk()));
    assert_eq!(
        out,
        "\
# My studio.
[[sources]]
id = \"hall\" # the main room
kind = \"file\"
path = \"sermon.mp4\"
# start_s = 10.0

[[audio_inputs]]
id = \"sound\"
name = \"FOH desk\"
kind = \"device\"
uid = \"USB:Desk:1\"
channels = [3, 4]

# Where it goes.
[output]
audio_source = \"sound\" # the video's own track
"
    );
    assert_eq!(input_ids(&out), ["sound"]);
    assert_eq!(write(&out, |s| s.sound = Sound::Video), before);
}

#[test]
fn a_stray_value_in_an_inline_list_is_left_where_it_is() {
    // The engine refuses this file; the entries are still found by their
    // place, and the value that is no table is not edited away.
    let stray = INLINE.replace(
        "  # A second feed nobody listens to.\n",
        "  7,\n  # A second feed nobody listens to.\n",
    );
    assert_eq!(read(&stray).sound, Sound::Device(desk()));
    let mut wanted = read(&stray);
    wanted.sound = Sound::Silent;
    let out = settings_text(&stray, &wanted, Path::new(DIR), Path::new(HOME)).unwrap();
    // The key goes with the comment above it, as under headers.
    assert_diff(
        &stray,
        &out,
        &[
            "  # The desk.",
            BOARD,
            "# Sound from the desk.",
            "audio_source = \"board\"",
        ],
        &[],
    );
    assert!(out.contains("  7,\n"), "{out}");
}

#[test]
fn other_sources_keep_program_sound_on_an_inline_input() {
    let list =
        &INLINE[INLINE.find("audio_inputs = [").unwrap()..INLINE.find("# The hall.").unwrap()];
    let cameras = Choice::Cameras {
        cameras: vec![Camera {
            name: "Cam".into(),
            unique_id: "0x1".into(),
        }],
        mode: MODES[1],
    };
    for choice in [cameras, Choice::File("/m/other.mp4".into())] {
        let out = studio_text(INLINE, &choice, false, Path::new(DIR)).unwrap();
        // The desk is an input, however the list is spelled: the key is
        // neither removed nor pointed at the new video.
        assert!(
            out.contains("# Sound from the desk.\naudio_source = \"board\"\n"),
            "{out}"
        );
        assert!(out.contains(list), "{out}");
        assert_eq!(loaded(&out).output.audio_source.as_deref(), Some("board"));
        assert_eq!(read(&out).sound, Sound::Device(desk()));
    }
}
