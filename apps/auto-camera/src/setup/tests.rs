//! Tests of the window's studio file edits: the source picker's choice
//! written and saved, a change saved and put back, and what the operator
//! built in the window laid over the file as it restarts. The Settings
//! panel's sections are tested beside their code (`edit/tests.rs`).

use ac_engine::DetectorSettings;

use super::*;
use crate::testing::temp_path;

/// A studio with two cameras, an audio input and comments to keep.
const TWO_CAMERAS: &str = r#"# My church.
schema = 1

# The stage camera.
[[sources]]
id = "stage"
name = "Stage"
kind = "capture"
unique_id = "0xAA"
width = 1920 # tuned
height = 1080
fps = 30
pixel_format = "nv12"

[[sources]]
id = "cam-1"
name = "Side"
kind = "capture"
unique_id = "0xBB"
width = 1280
height = 720
fps = 30

[[audio_inputs]]
id = "board"
kind = "file"
path = "board.wav"

# Keep this query.
[[queries]]
name = "Speaker"
prompt = "a person"

[detector]
kind = "none"

[output]
audio_source = "board"
"#;

/// A camera named `name` with unique ID `id`.
fn camera(name: &str, id: &str) -> Camera {
    Camera {
        name: name.into(),
        unique_id: id.into(),
    }
}

/// [`studio_text`] parsed as the engine would (paths resolved in /tmp).
fn config_of(text: &str) -> StudioConfig {
    check(text, Path::new("/tmp/studio.toml"), None).unwrap_or_else(|e| panic!("{e}\n{text}"))
}

#[test]
fn a_video_file_replaces_the_sources_and_keeps_every_other_line() {
    let choice = Choice::File("/Users/me/Movies/Sermon 1.mp4".into());
    let text = studio_text(TWO_CAMERAS, &choice, false, Path::new("/s")).unwrap();
    assert!(text.starts_with("# My church.\nschema = 1\n"), "{text}");
    assert!(text.contains("# Keep this query.\n[[queries]]"), "{text}");
    assert!(!text.contains("0xAA"), "{text}");
    // The sources sit where the old ones were, before the audio input.
    assert!(text.find("[[sources]]") < text.find("[[audio_inputs]]"));
    let config = config_of(&text);
    assert_eq!(config.sources.len(), 1);
    let source = &config.sources[0];
    assert_eq!(source.id, "cam-1");
    assert_eq!(source.display_name(), "Sermon 1");
    match &source.input {
        ac_sources::SourceConfig::File { path, .. } => {
            assert_eq!(path, Path::new("/Users/me/Movies/Sermon 1.mp4"));
        }
        other => panic!("{other:?}"),
    }
    // Program audio from the board stays the board's.
    assert_eq!(config.output.audio_source.as_deref(), Some("board"));
    assert_eq!(config.queries.len(), 1);
}

#[test]
fn cameras_that_stay_keep_their_tables_and_new_ones_get_free_ids() {
    let choice = Choice::Cameras {
        cameras: vec![camera("New cam", "0xcc"), camera("Stage", "0xaa")],
        mode: MODES[0],
    };
    let text = studio_text(TWO_CAMERAS, &choice, false, Path::new("/s")).unwrap();
    let config = config_of(&text);
    let ids: Vec<&str> = config.sources.iter().map(|s| s.id.as_str()).collect();
    // "cam-1" was the dropped side camera's: free again, so taken.
    assert_eq!(ids, ["cam-1", "stage"]);
    assert_eq!(config.sources[0].display_name(), "New cam");
    // The kept table keeps its comments, name and pixel format; its mode
    // follows the picker, its trailing comment stays.
    assert!(text.contains("# The stage camera.\n[[sources]]\nid = \"stage\""));
    assert!(text.contains("width = 1280 # tuned"), "{text}");
    assert!(text.contains("pixel_format = \"nv12\""));
    assert!(!text.contains("0xBB"));
    match &config.sources[1].input {
        ac_sources::SourceConfig::Capture {
            width, height, fps, ..
        } => assert_eq!((*width, *height, *fps), (1280, 720, 30.0)),
        other => panic!("{other:?}"),
    }
}

#[test]
fn audio_from_a_source_that_is_gone_follows_the_file_or_goes_for_cameras() {
    let studio = r#"
[[sources]]
id = "old"
kind = "file"
path = "a.mp4"

[output]
audio_source = "old" # the video's own track
"#;
    let file = Choice::File("/m/b.mp4".into());
    let text = studio_text(studio, &file, false, Path::new("/s")).unwrap();
    assert!(text.contains("audio_source = \"cam-1\" # the video's own track"));
    assert_eq!(
        config_of(&text).output.audio_source.as_deref(),
        Some("cam-1")
    );
    let cameras = Choice::Cameras {
        cameras: vec![camera("Cam", "0x1")],
        mode: MODES[1],
    };
    let text = studio_text(studio, &cameras, false, Path::new("/s")).unwrap();
    assert!(!text.contains("audio_source"), "{text}");
    assert_eq!(config_of(&text).output.audio_source, None);
    // The same file again, as written or resolved, keeps its source.
    for again in ["a.mp4", "/s/a.mp4"] {
        let same = studio_text(studio, &Choice::File(again.into()), false, Path::new("/s"));
        let same = same.unwrap();
        assert!(same.contains("id = \"old\""), "{same}");
        assert!(same.contains("audio_source = \"old\""), "{same}");
    }
}

#[test]
fn the_template_becomes_a_studio_file_with_its_own_header() {
    let choice = Choice::Cameras {
        cameras: vec![
            camera("FaceTime HD Camera", "0x1"),
            camera("Cam Link", "0x2"),
        ],
        mode: MODES[3],
    };
    let text = studio_text(TEMPLATE, &choice, true, Path::new("/s")).unwrap();
    assert!(text.starts_with(edit_header()), "{text}");
    assert!(!text.contains("Copy this file"));
    let config = config_of(&text);
    assert_eq!(config.sources.len(), 2);
    assert_eq!(config.sources[1].id, "cam-2");
    assert_eq!(config.output.audio_source, None);
    // The example's queries come along.
    assert_eq!(config.queries.len(), 3);
    // Without the detector the file still loads, saying why it is off.
    let off = edit::without_detector(&text, "The model files are not installed.").unwrap();
    assert!(off.contains("[detector]\nkind = \"none\""), "{off}");
    assert!(off.contains("turned off when this file was made"));
    assert!(
        off.contains("# The model files are not installed.\n"),
        "{off}"
    );
    assert!(off.contains("Settings…"), "{off}");
    assert!(matches!(config_of(&off).detector, DetectorSettings::None));
    assert!(!off.contains("owlv2-split-onnx/detector.onnx\""));
}

/// The header a studio file made from the template starts with.
fn edit_header() -> &'static str {
    "# Your studio: what Auto Camera opens"
}

#[test]
fn current_reads_the_file_or_the_cameras_and_their_mode() {
    let now = current(TWO_CAMERAS);
    assert_eq!(now.file, None);
    assert_eq!(
        now.cameras,
        [camera("Stage", "0xAA"), camera("Side", "0xBB")]
    );
    assert_eq!(now.mode, Some(MODES[1]));
    let now = current(TEMPLATE);
    assert_eq!(now.file, Some("../media/rehearsal.mp4".into()));
    assert!(now.cameras.is_empty());
    assert_eq!(current("not = [toml"), Current::default());
    assert_eq!(current(""), Current::default());
}

#[test]
fn invalid_input_is_refused_and_says_why() {
    let none = Choice::Cameras {
        cameras: Vec::new(),
        mode: MODES[0],
    };
    assert_eq!(
        studio_text(TWO_CAMERAS, &none, false, Path::new("/s")).unwrap_err(),
        "pick at least one camera"
    );
    let broken = studio_text(
        "[[sources]\n",
        &Choice::File("/a.mp4".into()),
        false,
        Path::new("/s"),
    );
    assert!(broken.unwrap_err().contains("not valid TOML"));
}

#[test]
fn a_broken_stream_address_line_is_reported_without_its_key() {
    // The closing quote is missing; a parser's own message would quote the
    // whole line, stream key included.
    let studio =
        format!("{TWO_CAMERAS}rtmp_url = \"rtmp://live.example.com/app/sk-4242\nwidth = 1280\n");
    let choice = Choice::File("/a.mp4".into());
    let err = studio_text(&studio, &choice, false, Path::new("/s")).unwrap_err();
    assert!(err.contains("not valid TOML (line 39: "), "{err}");
    assert!(
        !err.contains("sk-4242") && !err.contains("live.example"),
        "{err}"
    );
    // The engine's loader, which checks a file before it is written and
    // loads it afterwards, does not quote it either.
    let studio = format!(
        "{TWO_CAMERAS}rtmp_url = \"rtmp://live.example.com/app/sk-4242\"\n\
         width = \"rtmp://live.example.com/app/sk-4242\"\n"
    );
    let err = check(&studio, Path::new("/s/studio.toml"), None).unwrap_err();
    assert!(err.contains("line 40"), "{err}");
    assert!(
        !err.contains("sk-4242") && !err.contains("live.example"),
        "{err}"
    );
}

#[test]
fn save_writes_a_new_studio_and_then_edits_it_in_place() {
    let dir = temp_path("picker-save");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("show.toml");
    let video = dir.join("clip.mp4");
    let saved = save(&path, &Change::Sources(Choice::File(video.clone())), None).unwrap();
    let made = std::fs::read_to_string(&path).unwrap();
    assert!(made.starts_with(edit_header()));
    let header: Vec<&str> = made.lines().take_while(|l| l.starts_with('#')).collect();
    let header = header.join(" ");
    assert!(
        header.contains("You never need to edit this file"),
        "{header}"
    );
    assert!(
        header.contains("Sources…") && header.contains("Settings…"),
        "{header}"
    );
    assert!(header.contains("Areas to ignore…"), "{header}");
    assert!(
        !header.contains("by hand"),
        "nobody is told to edit it: {header}"
    );
    let loaded = StudioConfig::load_with_warnings(&path).unwrap();
    assert_eq!(loaded.config.sources.len(), 1);
    // The example's model files are not beside this temp folder, so the
    // detector was turned off (and with no `onnx` it would be anyway); the
    // operator is told once, in plain words, and the file says it too.
    assert!(matches!(loaded.config.detector, DetectorSettings::None));
    assert_eq!(saved.before, None);
    let note = saved.note.expect("a note about the detector");
    assert!(note.starts_with("The detector is off, so prompts will not find anyone yet."));
    assert!(
        note.contains("installer") && note.ends_with("open Settings… and turn it on."),
        "{note}"
    );
    assert!(made.contains("# The detector was turned off when this file was made:\n"));
    // An edit keeps what the operator wrote.
    std::fs::write(&path, format!("# mine\n{made}")).unwrap();
    let cameras = Choice::Cameras {
        cameras: vec![camera("Cam", "0x1")],
        mode: MODES[0],
    };
    let saved = save(&path, &Change::Sources(cameras), None).unwrap();
    assert_eq!(
        saved.note, None,
        "an edit of an existing studio has nothing to add"
    );
    assert_eq!(
        saved.before.as_deref(),
        Some(format!("# mine\n{made}").as_str())
    );
    let edited = std::fs::read_to_string(&path).unwrap();
    assert!(edited.starts_with("# mine\n"));
    assert!(edited.contains("unique_id = \"0x1\""));
    // A choice that would not load leaves the file as it was.
    let bad = Choice::Cameras {
        cameras: vec![camera("Cam", "0x1\u{7}")],
        mode: MODES[0],
    };
    let err = save(&path, &Change::Sources(bad), None).unwrap_err();
    assert!(err.contains("was not changed"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn modes_have_labels_and_the_default_is_720p30() {
    assert_eq!(MODES[0].label(), "1280×720 at 30 fps");
    assert_eq!(MODES[3].label(), "1920×1080 at 60 fps");
}

#[test]
fn listing_cameras_off_macos_says_why() {
    if cfg!(target_os = "macos") {
        return;
    }
    let err = list_cameras().unwrap_err();
    assert!(err.contains("capture sources need macOS"), "{err}");
}

/// A show as a running engine exports it from `base`: one more query, the
/// director on auto, a mix, and the sources and recording file `base` has.
fn exported(base: &StudioConfig) -> Show {
    let text = "show = 1\n\n[[queries]]\nname = \"Speaker\"\nprompt = \"a person\"\n\n\
                [[queries]]\nname = \"Choir\"\nprompt = \"choir wide\"\n\n[director]\n\
                mode = \"auto\"\nprofile = \"music\"\n\n[switcher]\ntransition = \"mix\"\n\
                duration = 0.8\n";
    let (mut show, _) = Show::parse_with_warnings(text, false).unwrap();
    show.sources = Some(base.sources.clone());
    show.output.record_path.clone_from(&base.output.record_path);
    show
}

#[test]
fn settings_are_saved_into_the_studio_file_and_put_back() {
    let dir = temp_path("settings-save");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("studio.toml");
    std::fs::write(&path, TWO_CAMERAS).unwrap();
    let mut settings = current_settings(TWO_CAMERAS, &dir);
    assert_eq!(settings.sound, Sound::File(dir.join("board.wav")));
    settings.output.fps = 25;
    settings.output.stream = "rtmp://live.example.com/app/sk-4242".into();
    settings.sound = Sound::Silent;
    let saved = save(&path, &Change::Settings(settings.clone()), None).unwrap();
    assert_eq!(
        (saved.before.as_deref(), saved.note),
        (Some(TWO_CAMERAS), None)
    );
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(
        written.starts_with("# My church.\nschema = 1\n"),
        "{written}"
    );
    assert!(
        written.contains("# Keep this query.\n[[queries]]"),
        "{written}"
    );
    assert_eq!(current_settings(&written, &dir), settings);
    // The stream key is in there now: the file is its owner's alone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // It loads through the engine's own loader, as a launch reads it.
    let loaded = StudioConfig::load_with_warnings(&path).unwrap();
    assert_eq!(loaded.config.output.fps, 25);
    assert!(loaded.config.audio_inputs.is_empty());
    assert_eq!(loaded.config.sources.len(), 2);

    // Settings that would not load leave the file byte for byte, and the
    // reason never shows the stream key.
    let mut odd = settings.clone();
    odd.output.width = 1281;
    let err = save(&path, &Change::Settings(odd), None).unwrap_err();
    assert!(
        err.contains("was not changed") && err.contains("1281"),
        "{err}"
    );
    let mut bad = settings.clone();
    bad.output.stream = "http://live.example.com/app/sk-9999".into();
    let err = save(&path, &Change::Settings(bad), None).unwrap_err();
    assert!(
        err.contains("was not changed") && err.contains("rtmp://"),
        "{err}"
    );
    assert!(
        !err.contains("sk-9999") && !err.contains("live.example"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), written);

    // What the operator built in the window must load over it too.
    let base = loaded.base;
    let mut show = exported(&base);
    show.switcher.duration = Some(99.0);
    let carry = Carry {
        show: &show,
        base: &base,
    };
    settings.output.fps = 50;
    let err = save(&path, &Change::Settings(settings.clone()), Some(carry)).unwrap_err();
    assert!(
        err.contains("was not changed") && err.contains("switcher.duration"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), written);

    // A later change remembers the text with the stream key in it, to put
    // back, and does not print it.
    settings.output.fps = 30;
    let later = save(&path, &Change::Settings(settings.clone()), None).unwrap();
    assert_eq!(later.before.as_deref(), Some(written.as_str()));
    let printed = format!("{later:?}");
    assert!(
        !printed.contains("sk-4242") && !printed.contains("rtmp"),
        "{printed}"
    );

    // Putting back gives the first text again, and a file that was made
    // by the change goes.
    restore(&path, saved.before.as_deref()).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TWO_CAMERAS);
    restore(&path, None).unwrap();
    assert!(!path.exists());
    restore(&path, None).unwrap();

    // Settings need a studio to change: none is made from them.
    let err = save(&path, &Change::Settings(settings), None).unwrap_err();
    assert!(err.contains("choose the sources first"), "{err}");
    assert!(!path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn looking_closer_is_saved_as_one_key_and_loads_as_a_launch_reads_it() {
    use ac_vision::owl::tiles::Tiling;
    let dir = temp_path("look-closer-save");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("studio.toml");
    // A studio whose OWLv2 table was written before the key existed.
    let table = "kind = \"owl\"\nmodel = \"m.onnx\" # ours\ntokenizer = \"t.json\"\n";
    let studio = TWO_CAMERAS.replace("kind = \"none\"\n", table);
    assert_ne!(studio, TWO_CAMERAS);
    std::fs::write(&path, &studio).unwrap();
    let tiles_of = |path: &Path| match StudioConfig::load_with_warnings(path).unwrap().config {
        StudioConfig {
            detector: DetectorSettings::Owl { tiles, .. },
            ..
        } => tiles,
        other => panic!("not OWLv2: {:?}", other.detector),
    };
    assert_eq!(tiles_of(&path), None, "unset: the detector's default, auto");
    let mut settings = current_settings(&studio, &dir);
    assert_eq!(
        (settings.detector, settings.look_closer),
        (Detector::Owl, true)
    );

    // Turned off in the window: one line more, and the engine's own loader
    // reads it.
    settings.look_closer = false;
    save(&path, &Change::Settings(settings.clone()), None).unwrap();
    let off = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        off,
        studio.replace(table, &format!("{table}tiles = \"off\"\n"))
    );
    assert_eq!(tiles_of(&path), Some(Tiling::Off));
    assert_eq!(current_settings(&off, &dir), settings);

    // And on again: the key says so.
    settings.look_closer = true;
    let saved = save(&path, &Change::Settings(settings.clone()), None).unwrap();
    assert_eq!(saved.before.as_deref(), Some(off.as_str()));
    let on = std::fs::read_to_string(&path).unwrap();
    assert_eq!(on, off.replace("tiles = \"off\"", "tiles = \"auto\""));
    assert_eq!(tiles_of(&path), Some(Tiling::Auto));
    assert_eq!(current_settings(&on, &dir), settings);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_the_operator_built_is_laid_over_the_file_as_it_restarts() {
    let base = config_of(TWO_CAMERAS);
    let mut show = exported(&base);
    let names = |config: &StudioConfig| -> Vec<String> {
        config.queries.iter().map(|q| q.name.clone()).collect()
    };
    // No studio ran: the file as it is.
    assert_eq!(lay_over(&base, None), base);

    // Settings changed something else: the queries, the director and the
    // transition come back, on the file's own sources.
    let mut file = base.clone();
    file.output.fps = 25;
    let carry = Carry {
        show: &show,
        base: &base,
    };
    let next = lay_over(&file, Some(carry));
    assert_eq!(names(&next), ["Speaker", "Choir"]);
    assert_eq!(next.director.mode, ac_director::DirectorMode::Auto);
    assert_eq!(next.director.profile, ac_director::ContentProfile::Music);
    assert_eq!(next.switcher.duration, 0.8);
    assert_eq!((next.output.fps, &next.sources), (25, &base.sources));
    next.validate().unwrap();

    // The picker changed the sources: the new ones, not the carried.
    let picked = Choice::File("/m/b.mp4".into());
    let text = studio_text(TWO_CAMERAS, &picked, false, Path::new("/tmp")).unwrap();
    let file = config_of(&text);
    let next = lay_over(&file, Some(carry));
    assert_eq!(next.sources, file.sources);
    assert_eq!(names(&next), ["Speaker", "Choir"]);
    next.validate().unwrap();

    // A show opened with a recording file and sources of its own keeps
    // them over a file that did not change them...
    show.output.record_path = Some("/shows/sunday.mp4".into());
    let mut own = base.sources.clone();
    own.truncate(1);
    show.sources = Some(own.clone());
    let carry = Carry {
        show: &show,
        base: &base,
    };
    let next = lay_over(&base, Some(carry));
    assert_eq!(next.output.record_path, Some("/shows/sunday.mp4".into()));
    assert_eq!(next.sources, own);
    // ...and gives way to what Settings or the picker just wrote.
    let mut file = base.clone();
    file.output.record_path = Some("/new/place.mp4".into());
    file.sources.reverse();
    let next = lay_over(&file, Some(carry));
    assert_eq!(next.output.record_path, Some("/new/place.mp4".into()));
    assert_eq!(next.sources, file.sources);
}

/// The areas of the camera `id`, as [`save_areas`] takes them.
fn areas_of(id: &str, rects: &[Rect]) -> (SourceId, Vec<Rect>) {
    (SourceId(id.into()), rects.to_vec())
}

/// The lower fifth of a picture.
const FLOOR: Rect = Rect {
    x: 0.0,
    y: 0.8,
    w: 1.0,
    h: 0.2,
};

/// A screen at the top right of a picture.
const SCREEN: Rect = Rect {
    x: 0.6,
    y: 0.1,
    w: 0.3,
    h: 0.25,
};

/// The number the disk gives the file at `path`: another one once the
/// file was written anew, which is done by putting a new file in its
/// place.
#[cfg(unix)]
fn file_number(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).unwrap().ino()
}

#[test]
fn areas_are_saved_beside_their_camera_and_nothing_else_changes() {
    let dir = temp_path("areas-save");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("studio.toml");
    std::fs::write(&path, TWO_CAMERAS).unwrap();
    save_areas(&path, &[areas_of("cam-1", &[FLOOR, SCREEN])]).unwrap();
    // It loads as a launch reads it: the areas on the camera named, in
    // their order, and on no other.
    let loaded = StudioConfig::load_with_warnings(&path).unwrap();
    assert_eq!(loaded.config.sources[1].ignore, [FLOOR, SCREEN]);
    assert!(loaded.config.sources[0].ignore.is_empty());
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    // Every line of the file is still there, in its order, comments
    // included: the lines that came are the key's.
    let written = std::fs::read_to_string(&path).unwrap();
    let mut was = TWO_CAMERAS.lines().peekable();
    let mut came = Vec::new();
    for line in written.lines() {
        if was.peek() == Some(&line) {
            was.next();
        } else {
            came.push(line);
        }
    }
    assert_eq!(was.next(), None, "a line went missing:\n{written}");
    assert_eq!(
        came,
        [
            "ignore = [",
            "  { x = 0.0, y = 0.8, w = 1.0, h = 0.2 },",
            "  { x = 0.6, y = 0.1, w = 0.3, h = 0.25 },",
            "]"
        ],
        "{written}"
    );

    // The same lists saved again change nothing, so nothing is written:
    // the file on disk is the very same one.
    #[cfg(unix)]
    {
        let number = file_number(&path);
        save_areas(&path, &[areas_of("cam-1", &[FLOOR, SCREEN])]).unwrap();
        save_areas(&path, &[areas_of("stage", &[])]).unwrap();
        save_areas(&path, &[]).unwrap();
        assert_eq!(file_number(&path), number, "the file was written anew");
        save_areas(&path, &[areas_of("stage", &[SCREEN])]).unwrap();
        assert_ne!(file_number(&path), number, "a change is written");
        save_areas(&path, &[areas_of("stage", &[])]).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), written);

    // One camera's new list leaves the other's alone, and an emptied
    // list takes the key out: the file is byte for byte what it was.
    save_areas(&path, &[areas_of("stage", &[SCREEN])]).unwrap();
    let loaded = StudioConfig::load_with_warnings(&path).unwrap();
    assert_eq!(loaded.config.sources[0].ignore, [SCREEN]);
    assert_eq!(loaded.config.sources[1].ignore, [FLOOR, SCREEN]);
    let none = [areas_of("stage", &[]), areas_of("cam-1", &[])];
    save_areas(&path, &none).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), TWO_CAMERAS);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn areas_that_cannot_be_saved_leave_the_file_as_it_was_and_say_why() {
    let dir = temp_path("areas-refused");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("studio.toml");
    // A studio with a stream key, which no reason may show.
    let studio = format!("{TWO_CAMERAS}rtmp_url = \"rtmp://live.example.com/app/sk-4242\"\n");
    std::fs::write(&path, &studio).unwrap();
    let unchanged = |what: &str| {
        assert_eq!(std::fs::read_to_string(&path).unwrap(), studio, "{what}");
        let files = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(files, 1, "{what}: nothing is left beside the studio file");
    };
    // More areas than a camera takes, and an area that is none: the
    // engine would not load the file, so it is not written.
    let nine = vec![SCREEN; 9];
    let flat = Rect::new(0.1, 0.1, 0.0, 0.2);
    for (rects, word) in [
        (nine.as_slice(), "at most 8"),
        (&[FLOOR, flat][..], "area 2"),
    ] {
        let err = save_areas(&path, &[areas_of("stage", rects)]).unwrap_err();
        assert!(err.contains("was not changed"), "{err}");
        assert!(err.contains(word) && err.contains("stage"), "{err}");
        assert!(
            !err.contains("sk-4242") && !err.contains("live.example"),
            "{err}"
        );
        unchanged(word);
    }
    // A camera the file does not have: nothing is written, the list of
    // the camera it does have, given in the same call, included.
    let lists = [areas_of("cam-1", &[FLOOR]), areas_of("balcony", &[FLOOR])];
    let err = save_areas(&path, &lists).unwrap_err();
    assert_eq!(err, "the studio file has no source \"balcony\"");
    unchanged("balcony");
    // A file that is not there is not made.
    let absent = dir.join("absent.toml");
    let err = save_areas(&absent, &[areas_of("stage", &[FLOOR])]).unwrap_err();
    assert!(
        err.starts_with("cannot read ") && err.contains("absent.toml"),
        "{err}"
    );
    assert!(!absent.exists());
    // A file that does not parse is left alone, and its text (the key)
    // is not quoted.
    let spoilt = "rtmp_url = \"rtmp://live.example.com/app/sk-4242\n[[sources]]\n";
    std::fs::write(&path, spoilt).unwrap();
    let err = save_areas(&path, &[areas_of("stage", &[FLOOR])]).unwrap_err();
    assert!(err.contains("not valid TOML"), "{err}");
    assert!(
        !err.contains("sk-4242") && !err.contains("live.example"),
        "{err}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), spoilt);
    let _ = std::fs::remove_dir_all(&dir);
}
