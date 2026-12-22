//! Tests of OWLv2's "look closer" switch as the studio file holds it: the
//! `tiles` key of its `[detector]` table, read, written as one key with the
//! rest of the table kept, and loading as the engine loads it.

use ac_vision::owl::tiles::Tiling;

use super::*;

/// The `tiles` key of the OWLv2 detector that `text` loads with.
fn tiles(text: &str) -> Option<Tiling> {
    match loaded(text).detector {
        DetectorSettings::Owl { tiles, .. } => tiles,
        other => panic!("not OWLv2: {other:?}"),
    }
}

/// [`STUDIO`] with `line` added to its OWLv2 table, after its `kind`.
fn studio_with(line: &str) -> String {
    let kind = "kind = \"owl\"\n";
    assert_eq!(STUDIO.matches(kind).count(), 1);
    STUDIO.replace(kind, &format!("{kind}{line}\n"))
}

#[test]
fn looking_closer_is_on_unless_the_file_turns_it_off() {
    // A table written before the key existed, as the engine reads it.
    assert!(read(STUDIO).look_closer);
    assert_eq!(tiles(STUDIO), None);
    assert!(read(&studio_with("tiles = \"auto\"")).look_closer);
    let off = studio_with("tiles = \"off\" # the laptop is slow");
    assert!(!read(&off).look_closer);
    assert_eq!(tiles(&off), Some(Tiling::Off));
    // The example a new studio starts from says it in so many words.
    assert!(read(TEMPLATE).look_closer);
    assert_eq!(tiles(TEMPLATE), Some(Tiling::Auto));
    // A value the engine refuses is not "off"; the engine says what is
    // wrong with it when the studio is opened.
    for bad in ["tiles = \"on\"", "tiles = false", "tiles = 0"] {
        assert!(read(&studio_with(bad)).look_closer, "{bad}");
    }
    // Only OWLv2 has the switch: any other detector, none at all, and a
    // file that is not TOML read as on, whatever they hold.
    let demo = include_str!("../../../../../../config/demo.toml");
    let capture = include_str!("../../../../../../config/capture.example.toml");
    let stray = "[detector]\nkind = \"none\"\ntiles = \"off\"\n";
    for text in [SAM_EXAMPLE, demo, capture, stray, "", "not = [toml"] {
        assert!(read(text).look_closer, "{text}");
    }
    // An inline table is a table too.
    let inline =
        "detector = { kind = \"owl\", model = \"m\", tokenizer = \"t\", tiles = \"off\" }\n";
    assert!(!read(inline).look_closer);
}

#[test]
fn the_switch_writes_one_key_and_keeps_the_rest_of_the_table() {
    // Into a table from before the key existed, it goes last.
    let off = write(STUDIO, |s| s.look_closer = false);
    assert_diff(STUDIO, &off, &[], &["tiles = \"off\""]);
    assert!(
        off.contains("score_threshold = 0.25 # tuned\ntiles = \"off\"\n\n[director]"),
        "{off}"
    );
    assert_eq!(tiles(&off), Some(Tiling::Off));
    assert!(matches!(
        loaded(&off).detector,
        DetectorSettings::Owl { score_threshold: Some(t), .. } if t == 0.25
    ));
    // Turned on again, the key stays where it is and says so.
    let on = write(&off, |s| s.look_closer = true);
    assert_diff(&off, &on, &["tiles = \"off\""], &["tiles = \"auto\""]);
    assert_eq!(tiles(&on), Some(Tiling::Auto));
    // A key the operator wrote keeps its place and its comment.
    let own = studio_with("tiles = \"auto\" # the stage is deep");
    let out = write(&own, |s| s.look_closer = false);
    assert_diff(
        &own,
        &out,
        &["tiles = \"auto\" # the stage is deep"],
        &["tiles = \"off\" # the stage is deep"],
    );
    assert!(
        out.contains("kind = \"owl\"\ntiles = \"off\" # the stage is deep\nmodel = "),
        "{out}"
    );
    // The switch left as it is rewrites nothing, with the key or without.
    for text in [STUDIO, off.as_str(), own.as_str()] {
        let out = write(text, |s| s.output.fps = 60);
        assert_diff(text, &out, &["fps = 30"], &["fps = 60"]);
        let same = settings_text(text, &read(text), Path::new(DIR), Path::new(HOME)).unwrap();
        assert_eq!(same, text);
    }
    // An inline table takes the key as well.
    let inline = "detector = { kind = \"owl\", model = \"m\", tokenizer = \"t\" }\n";
    let mut wanted = read(inline);
    wanted.look_closer = false;
    let out = settings_text(inline, &wanted, Path::new(DIR), Path::new(HOME)).unwrap();
    assert!(!read(&out).look_closer, "{out}");
    assert!(out.contains("tiles = \"off\""), "{out}");
}

#[test]
fn a_detector_turned_on_looks_closer_unless_told_not_to() {
    let none = write(STUDIO, |s| s.detector = Detector::Off);
    assert!(read(&none).look_closer);
    // Turned on, OWLv2 gets the example's table, whose key says auto.
    let owl = write(&none, |s| s.detector = Detector::Owl);
    assert!(owl.contains("# same switch.\ntiles = \"auto\"\n"), "{owl}");
    assert_eq!(tiles(&owl), Some(Tiling::Auto));
    // Turned on with the switch off, in one Apply: the same table with its
    // key turned, the example's comment still above it.
    let quick = write(&none, |s| {
        s.detector = Detector::Owl;
        s.look_closer = false;
    });
    assert_diff(&owl, &quick, &["tiles = \"auto\""], &["tiles = \"off\""]);
    assert!(
        quick.contains("# same switch.\ntiles = \"off\"\n"),
        "{quick}"
    );
    assert_eq!(tiles(&quick), Some(Tiling::Off));
    // Another detector, as the panel gives it (on, having no switch):
    // OWLv2's table goes, and its key with it.
    let sam = write(&quick, |s| {
        s.detector = Detector::Sam;
        s.look_closer = true;
    });
    assert!(!sam.contains("tiles"), "{sam}");
    let off = write(&quick, |s| {
        s.detector = Detector::Off;
        s.look_closer = true;
    });
    assert!(!off.contains("tiles"), "{off}");
}

#[test]
fn a_detector_without_the_switch_is_never_given_the_key() {
    // Whatever is asked of a studio whose detector is not OWLv2, no
    // `tiles` is written: the engine would refuse the file for it.
    let demo = include_str!("../../../../../../config/demo.toml");
    let capture = include_str!("../../../../../../config/capture.example.toml");
    for text in [SAM_EXAMPLE, demo, capture] {
        let mut wanted = read(text);
        wanted.look_closer = false;
        let out = settings_text(text, &wanted, Path::new(DIR), Path::new(HOME)).unwrap();
        assert_eq!(out, text);
        wanted.output.fps = 25;
        let out = settings_text(text, &wanted, Path::new(DIR), Path::new(HOME)).unwrap();
        assert!(!out.contains("tiles"), "{out}");
        assert!(read(&out).look_closer);
    }
    // Nor when the studio changes to such a detector with the switch off.
    let mut wanted = read(STUDIO);
    wanted.look_closer = false;
    wanted.detector = Detector::Sam;
    let sam = settings_text(STUDIO, &wanted, Path::new(DIR), Path::new(HOME)).unwrap();
    assert!(!sam.contains("tiles"), "{sam}");
    loaded(&sam);
    // A studio with no detector table at all has nothing to write into.
    let bare = "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n";
    let mut wanted = read(bare);
    wanted.look_closer = false;
    let out = settings_text(bare, &wanted, Path::new(DIR), Path::new(HOME)).unwrap();
    assert_eq!(out, bare);
}
