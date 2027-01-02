//! Tests of what the shell remembers of areas it could not save
//! ([`note`]), what it then writes ([`to_save`]), which areas an engine
//! that starts is sent ([`carried`]), and of the sentences
//! about keeping them. The form driven through the window, with a studio
//! file and an engine behind it, is tested with the shell's other forms
//! (`shell/tests/marked.rs`).

use super::*;
use ac_engine::SourceEntry;
use ac_sources::SourceConfig;

/// A test pattern `width` pixels wide as the camera `id`.
fn camera(id: &str, width: u32) -> SourceEntry {
    SourceEntry {
        id: id.into(),
        name: None,
        ignore: Vec::new(),
        input: SourceConfig::Synthetic {
            width,
            height: 90,
            fps: 30.0,
            subjects: 0,
        },
    }
}

/// A studio with `cameras`.
fn studio(cameras: Vec<SourceEntry>) -> StudioConfig {
    let mut config = StudioConfig::with_source("-", camera("-", 160).input);
    config.sources = cameras;
    config
}

/// `entry` ignoring `areas` as its config says.
fn ignoring(mut entry: SourceEntry, areas: &[Rect]) -> SourceEntry {
    entry.ignore = areas.to_vec();
    entry
}

/// What an engine's snapshot says the camera `id` ignores, which is
/// also how a form gives a camera's list.
fn had(id: &str, areas: &[Rect]) -> (SourceId, Vec<Rect>) {
    (SourceId(id.into()), areas.to_vec())
}

/// The camera `table` remembered with `areas` that are not in the file.
fn unkept(table: SourceEntry, areas: &[Rect]) -> Unkept {
    Unkept {
        camera: table,
        areas: areas.to_vec(),
    }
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

#[test]
fn what_could_not_be_saved_is_remembered_with_its_camera() {
    let config = studio(vec![
        ignoring(camera("stage", 160), &[SCREEN]),
        camera("side", 160),
    ]);
    let mut kept = Vec::new();
    note(&mut kept, &config, &[had("stage", &[FLOOR])]);
    // The camera's table without the areas its config gave it: those
    // are what the list replaces, and no part of which camera it is.
    assert_eq!(kept, [unkept(camera("stage", 160), &[FLOOR])]);
    // A second list for the same camera replaces the first, an emptied
    // one too; another camera's stands beside it.
    note(
        &mut kept,
        &config,
        &[had("side", &[SCREEN]), had("stage", &[])],
    );
    assert_eq!(
        kept,
        [
            unkept(camera("side", 160), &[SCREEN]),
            unkept(camera("stage", 160), &[]),
        ]
    );
    // Nothing to note, nothing changes; and a camera the studio does
    // not have (no form names one) is not remembered.
    note(&mut kept, &config, &[]);
    note(&mut kept, &config, &[had("balcony", &[FLOOR])]);
    assert_eq!(kept.len(), 2);
    assert_eq!(lists(&kept), [had("side", &[SCREEN]), had("stage", &[])]);
    assert!(lists(&[]).is_empty());
}

#[test]
fn an_apply_saves_its_lists_and_those_that_are_owed() {
    let owed = [
        unkept(camera("stage", 160), &[FLOOR]),
        unkept(camera("side", 160), &[]),
    ];
    // Nothing owed: the lists as given, in their order.
    let given = [had("side", &[SCREEN]), had("stage", &[FLOOR, SCREEN])];
    assert_eq!(to_save(&given, &[]), given);
    // A camera in both is written as this Apply has it, once.
    assert_eq!(to_save(&given, &owed), given);
    assert_eq!(
        to_save(&[had("side", &[SCREEN])], &owed),
        [had("side", &[SCREEN]), had("stage", &[FLOOR])]
    );
    // An Apply with nothing drawn writes what is owed, emptied lists
    // too (the file may still give that camera areas).
    assert_eq!(
        to_save(&[], &owed),
        [had("stage", &[FLOOR]), had("side", &[])]
    );
    assert!(to_save(&[], &[]).is_empty());
}

#[test]
fn a_studio_that_starts_is_sent_what_is_remembered_for_its_cameras() {
    let owed = [
        unkept(camera("stage", 160), &[FLOOR, SCREEN]),
        unkept(camera("side", 160), &[]),
    ];
    // The same cameras, and a studio that differs elsewhere (a frame
    // rate): each list whole and in its order. The emptied one is not
    // sent to a camera whose config gives it none.
    let same = studio(vec![camera("stage", 160), camera("side", 160)]);
    let mut paced = same.clone();
    paced.output.fps = 25;
    for config in [&same, &paced] {
        assert_eq!(carried(&owed, config), owed[..1]);
    }
    // The areas a config gives a camera do not make it another camera,
    // and an emptied list is sent where the config gives some: taken off
    // is taken off.
    let marked = studio(vec![
        ignoring(camera("stage", 160), &[SCREEN]),
        ignoring(camera("side", 160), &[FLOOR]),
    ]);
    assert_eq!(carried(&owed, &marked), owed);
    // What the config gives already is not sent, and is owed no more.
    let told = studio(vec![
        ignoring(camera("stage", 160), &[FLOOR, SCREEN]),
        camera("side", 160),
    ]);
    assert!(carried(&owed, &told).is_empty());
    // The same rectangles in another order are another list.
    let turned = studio(vec![ignoring(camera("stage", 160), &[SCREEN, FLOOR])]);
    assert_eq!(carried(&owed, &turned), owed[..1]);
    // The cameras in another order are the same cameras, and the answer
    // keeps the order of what was remembered.
    let swapped = studio(vec![
        ignoring(camera("side", 160), &[FLOOR]),
        camera("stage", 160),
    ]);
    assert_eq!(carried(&owed, &swapped), owed);
    assert!(carried(&[], &same).is_empty());
}

#[test]
fn a_camera_that_changed_or_went_is_sent_nothing() {
    let owed = [
        unkept(camera("stage", 160), &[FLOOR]),
        unkept(camera("side", 160), &[SCREEN]),
    ];
    // Another picture under the same id: the areas were drawn on the old
    // one.
    let resized = studio(vec![camera("stage", 320), camera("side", 160)]);
    assert_eq!(carried(&owed, &resized), owed[1..]);
    // Another kind of source under the same id.
    let mut filed = studio(vec![camera("stage", 160), camera("side", 160)]);
    filed.sources[0].input = SourceConfig::Capture {
        unique_id: "camera-1".into(),
        width: 160,
        height: 90,
        fps: 30.0,
        pixel_format: None,
    };
    assert_eq!(carried(&owed, &filed), owed[1..]);
    // Renamed by the operator: its table of the config is another, and
    // the window cannot tell a new name from a new camera.
    let mut renamed = studio(vec![camera("stage", 160), camera("side", 160)]);
    renamed.sources[1].name = Some("Balcony".into());
    assert_eq!(carried(&owed, &renamed), owed[..1]);
    // Gone from the studio, and a studio with other cameras only.
    let one = studio(vec![camera("side", 160)]);
    assert_eq!(carried(&owed, &one), owed[1..]);
    let other = studio(vec![camera("hall", 160)]);
    assert!(carried(&owed, &other).is_empty());
    assert!(carried(&owed, &studio(Vec::new())).is_empty());
}

#[test]
fn what_the_status_bar_says_names_what_happened_to_the_areas() {
    assert_eq!(KEPT, "The areas are in use and saved with the studio.");
    assert_eq!(
        NOT_KEPT,
        "The areas are in use until Auto Camera is closed."
    );
    assert_eq!(
        not_saved("cannot read hall.toml: no such file"),
        "The areas are in use, but they were not saved: cannot read hall.toml: no such file"
    );
    // The three say different things, and each says the areas are in
    // use: the engine has them whatever became of the file.
    for said in [KEPT, NOT_KEPT, &not_saved("-")] {
        assert!(said.starts_with("The areas are in use"), "{said}");
    }
    assert!(OWN_CAMERAS.ends_with('.'), "a sentence: {OWN_CAMERAS}");
    // A sentence broken over two lines of the source keeps one space
    // where it was broken.
    for said in [KEPT, NOT_KEPT, OWN_CAMERAS, &not_saved("-")] {
        assert!(!said.contains("  ") && said.trim() == said, "{said:?}");
    }
}
