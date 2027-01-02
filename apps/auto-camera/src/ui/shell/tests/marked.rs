//! Areas to ignore marked in the window: the form opens over the running
//! studio, also while its output is live; Apply puts the areas to use
//! and writes them into the studio file beside their camera; a studio
//! whose file is not the window's to change runs with them unsaved and
//! is told so beforehand; and a restart of the engine leaves every
//! camera that stayed ignoring what it ignored, saved or not.

use super::*;
use crate::ui::areas::lines::{marked_line, remove_name, unsaved_line};
use crate::ui::areas::{self, Ask};
use crate::ui::shell::marking::{KEPT, NOT_KEPT, OWN_CAMERAS, not_saved};
use ac_core::{Rect, SourceId};
use ac_engine::OutputState;

/// Part of the accessible name of the form's picture.
const PICTURE: &str = "drag to mark an area";

/// Opens the form from the button by the console's Subjects heading,
/// and lets it settle: a form is centred again, a point off, once the
/// frame after its first has measured it.
pub(super) fn open_form(h: &mut Harness<'_, Shell>) {
    h.get_by_label(areas::OPEN).click();
    h.run_steps(4);
    assert!(h.state().areas.is_some(), "{:?}", h.state());
}

/// Drags on the form's picture from `from` to `to`, each a place on it
/// as fractions of its width and height, as a mouse does: every event on
/// a frame of its own.
pub(super) fn drag(h: &mut Harness<'_, Shell>, from: (f32, f32), to: (f32, f32)) {
    let p = h.get_by_label_contains(PICTURE).rect();
    let place = |(x, y): (f32, f32)| egui::pos2(p.left() + p.width() * x, p.top() + p.height() * y);
    let (a, b) = (place(from), place(to));
    h.hover_at(a);
    h.step();
    h.drag_at(a);
    h.step();
    h.hover_at(a + (b - a) * 0.5);
    h.step();
    h.hover_at(b);
    h.step();
    h.drop_at(b);
    h.step();
    h.run_steps(2);
}

/// Marks the middle band of the lower half of the picture in the open
/// form and presses Apply.
fn mark_and_apply(h: &mut Harness<'_, Shell>) {
    drag(h, (0.25, 0.5), (0.75, 0.75));
    h.get_by_label(&remove_name(0));
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(h.state().areas.is_none(), "{:?}", h.state());
}

/// The area [`mark_and_apply`] drags.
pub(super) const BAND: Rect = Rect {
    x: 0.25,
    y: 0.5,
    w: 0.5,
    h: 0.25,
};

/// True when `a` is `b` to within two thousandths of the picture: the
/// form's picture is set on whole pixels of the window.
pub(super) fn near(a: &Rect, b: &Rect) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(p, q)| (p - q).abs() <= 0.002)
}

/// Waits until the running studio's engine ignores `count` areas on its
/// first camera, and returns them; panics when it never does.
fn ignoring(h: &mut Harness<'_, Shell>, count: usize) -> Vec<Rect> {
    ignoring_on(h, 0, count)
}

/// Waits until the running studio's engine ignores `count` areas on the
/// camera at `index`, and returns them; panics when it never does. The
/// engine has run a few ticks by then, so the commands it was sent as it
/// started are in what it shows.
pub(super) fn ignoring_on(h: &mut Harness<'_, Shell>, index: usize, count: usize) -> Vec<Rect> {
    let handle = app(h).handle();
    let seen = handle.wait_until(Duration::from_secs(10), |s| {
        s.tick > 3
            && s.sources
                .get(index)
                .is_some_and(|c| c.ignore.len() == count)
    });
    let Some(snap) = seen else {
        panic!("{:?}", handle.snapshot().sources)
    };
    h.run_steps(2);
    snap.sources[index].ignore.clone()
}

/// The areas the studio file at `path` gives its camera at `index`.
pub(super) fn filed_on(path: &Path, index: usize) -> Vec<Rect> {
    let loaded = StudioConfig::load_with_warnings(path).unwrap();
    loaded.config.sources[index].ignore.clone()
}

/// A window on the hall's studio file after `change` was made to its
/// config, with that file's path.
pub(super) fn hall_with(
    dir: &Path,
    change: impl FnOnce(&mut StudioConfig),
) -> (Harness<'static, Shell>, PathBuf) {
    let path = studio_file(dir);
    let mut config = StudioConfig::load_with_warnings(&path).unwrap().config;
    change(&mut config);
    let text = format!("{COMMENT}{}", toml::to_string(&config).unwrap());
    std::fs::write(&path, text).unwrap();
    let shell = Shell::new(opened(&path, false), named(dir, &path), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    (h, path)
}

/// The text of the file at `path`.
pub(super) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The areas the studio file at `path` gives its first camera.
fn filed(path: &Path) -> Vec<Rect> {
    let loaded = StudioConfig::load_with_warnings(path).unwrap();
    loaded.config.sources[0].ignore.clone()
}

/// Whether the status bar says `said`.
pub(super) fn says(h: &Harness<'_, Shell>, said: &str) -> bool {
    h.query_by_label_contains(said).is_some()
}

#[test]
fn apply_puts_the_areas_to_use_and_writes_them_beside_their_camera() {
    let dir = Folder::new("shell-marked");
    let (mut h, path) = hall(&dir.0);
    let before = read(&path);
    let engine = app(&mut h).handle();
    assert_eq!(h.state().unsaved(), None);
    assert!(h.query_by_label(&marked_line(1)).is_none());
    open_form(&mut h);
    h.get_by_label(areas::SAVED);
    // Drawn, and nothing done with it yet: the engine and the file are
    // as they were until Apply.
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    assert!(h.state().areas.as_ref().unwrap().edited());
    h.get_by_label(&remove_name(0));
    h.run_steps(8);
    assert!(engine.snapshot().sources[0].ignore.is_empty());
    assert_eq!(read(&path), before);
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(h.state().areas.is_none(), "{:?}", h.state());
    assert!(says(&h, KEPT));
    let marked = ignoring(&mut h, 1);
    assert!(near(&marked[0], &BAND), "{marked:?}");
    // The same engine: marking restarts nothing.
    assert!(engine.snapshot().running);
    assert_eq!(engine.snapshot().sources[0].ignore, marked);
    // The file holds exactly what the engine was sent, on a line of its
    // own beside the camera, and is otherwise as it was, comment and all.
    assert_eq!(filed(&path), marked);
    let text = read(&path);
    assert!(text.starts_with(COMMENT), "{text}");
    let (keys, rest): (Vec<&str>, Vec<&str>) =
        text.lines().partition(|l| l.starts_with("ignore = "));
    assert_eq!(keys.len(), 1, "{text}");
    assert_eq!(rest.join("\n") + "\n", before);
    // The console counts it beside the button.
    h.get_by_label(&marked_line(1));

    // The form opens again on what is in use, with nothing to apply; the
    // area removed and applied, the key is gone from the file, which is
    // byte for byte what it was before anything was marked.
    open_form(&mut h);
    assert!(!h.state().areas.as_ref().unwrap().edited());
    h.get_by_label(&remove_name(0)).click();
    h.run_steps(2);
    assert!(h.state().areas.as_ref().unwrap().edited());
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(says(&h, KEPT));
    assert!(ignoring(&mut h, 0).is_empty());
    assert_eq!(read(&path), before);
    assert!(h.query_by_label(&marked_line(1)).is_none());
    assert!(engine.snapshot().running);
    h.state_mut().shutdown();
}

#[test]
fn a_form_opened_for_a_subject_applies_the_area_around_it() {
    let dir = Folder::new("shell-marked-around");
    let (mut h, path) = hall(&dir.0);
    // What a subject tile's menu asks for (the console's tests press
    // it): the form on that camera, an area drawn around the box.
    let ask = Ask {
        source: SourceId("stage".into()),
        around: Some(Rect::new(0.4, 0.2, 0.2, 0.5)),
    };
    h.state_mut().asked(Some(ask));
    h.run_steps(2);
    let form = h.state().areas.as_ref().expect("the form is open");
    assert!(form.edited(), "the area is there to apply or to cancel");
    h.get_by_label(&remove_name(0));
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    let marked = ignoring(&mut h, 1);
    // A tenth of the box more on every side.
    let wanted = Rect::new(0.38, 0.15, 0.24, 0.6);
    assert!(near(&marked[0], &wanted), "{marked:?}");
    assert_eq!(filed(&path), marked);
    h.state_mut().shutdown();
}

#[test]
fn a_studio_the_window_cannot_change_runs_with_the_areas_unsaved() {
    for (name, demo, why) in [("demo", true, DEMO_LOCKED), ("json", false, JSON_LOCKED)] {
        let dir = Folder::new(&format!("shell-marked-{name}"));
        let path = studio_file(&dir.0);
        let before = read(&path);
        let mut loaded = StudioConfig::load_with_warnings(&path).unwrap();
        if !demo {
            // A studio written as JSON, which the window reads and never
            // writes.
            loaded.studio = dir.0.join("hall.json");
        }
        let start = Start::Studio(Box::new(Opened::new(loaded, Err("-".into()), demo)));
        let launched = Setup {
            launch: Launch {
                config: path.clone(),
                demo,
                plain: false,
            },
            ..setup(&dir.0)
        };
        let mut h = harness(Shell::new(start, launched, QuitSignal::new()));
        h.run_steps(2);
        assert_eq!(h.state().unsaved().as_deref(), Some(why), "{name}");
        // The form says so before anything is drawn.
        open_form(&mut h);
        h.get_by_label(&unsaved_line(why));
        assert!(h.query_by_label(areas::SAVED).is_none(), "{name}");
        mark_and_apply(&mut h);
        assert!(says(&h, NOT_KEPT), "{name}");
        assert!(!says(&h, KEPT), "{name}");
        let marked = ignoring(&mut h, 1);
        assert!(near(&marked[0], &BAND), "{name}: {marked:?}");
        // No file was written: not the one read, not one beside it.
        assert_eq!(read(&path), before, "{name}");
        let files = std::fs::read_dir(&dir.0).unwrap().count();
        assert_eq!(files, 1, "{name}: only the studio file is in its folder");
        h.state_mut().shutdown();
    }
}

#[test]
fn under_a_show_with_cameras_of_its_own_the_areas_outlast_a_restart_unsaved() {
    let dir = Folder::new("shell-marked-own");
    let path = studio_file(&dir.0);
    let before = read(&path);
    // The show that is open brings its camera: the studio file's under
    // another name.
    let mut loaded = StudioConfig::load_with_warnings(&path).unwrap();
    loaded.config.sources[0].name = Some("Balcony".into());
    let start = Start::Studio(Box::new(Opened::new(loaded, Err("-".into()), false)));
    let mut h = harness(Shell::new(start, named(&dir.0, &path), QuitSignal::new()));
    h.run_steps(2);
    assert_eq!(h.state().unsaved().as_deref(), Some(OWN_CAMERAS));
    open_form(&mut h);
    h.get_by_label(&unsaved_line(OWN_CAMERAS));
    mark_and_apply(&mut h);
    assert!(says(&h, NOT_KEPT));
    let marked = ignoring(&mut h, 1);
    assert_eq!(
        read(&path),
        before,
        "the studio file's camera is not the one marked"
    );

    // A change of settings starts another engine, which is told the
    // areas: no file holds them.
    let old = app(&mut h).handle();
    muted::apply_fps(&mut h, 25);
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert_eq!(ignoring(&mut h, 1), marked);
    let snap = app(&mut h).handle().snapshot();
    assert_eq!(snap.sources[0].name, "Balcony", "still the show's camera");
    let text = read(&path);
    assert!(text.contains("fps = 25"), "{text}");
    assert!(!text.contains("ignore"), "{text}");
    assert_eq!(h.state().unsaved().as_deref(), Some(OWN_CAMERAS));
    h.state_mut().shutdown();
}

#[test]
fn areas_that_could_not_be_saved_are_in_use_and_a_restart_keeps_them() {
    let dir = Folder::new("shell-marked-unwritten");
    let (mut h, path) = hall(&dir.0);
    let before = read(&path);
    // The studio file goes from under the window, which cannot know:
    // the form promises to save.
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    h.get_by_label(areas::SAVED);
    mark_and_apply(&mut h);
    let said = not_saved(&format!("cannot read {}", path.display()));
    assert!(says(&h, &said), "the failure is said");
    assert!(!says(&h, KEPT) && !says(&h, NOT_KEPT));
    let marked = ignoring(&mut h, 1);
    assert!(near(&marked[0], &BAND), "{marked:?}");
    assert!(!path.exists(), "nothing was written in its place");

    // The file is back as it was. A restart reads it, without the areas,
    // and the engine that starts is sent them: the camera stayed.
    std::fs::write(&path, &before).unwrap();
    let old = app(&mut h).handle();
    muted::apply_fps(&mut h, 25);
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert_eq!(ignoring(&mut h, 1), marked);
    assert!(filed(&path).is_empty(), "the restart wrote no areas");

    // The camera changes behind the window's back: what was drawn on
    // the old picture is not put on the new one.
    let mut config = StudioConfig::load_with_warnings(&path).unwrap().config;
    config.sources[0].input = SourceConfig::Synthetic {
        width: 320,
        height: 180,
        fps: 30.0,
        subjects: 0,
    };
    let text = format!("{COMMENT}{}", toml::to_string(&config).unwrap());
    std::fs::write(&path, text).unwrap();
    let old = app(&mut h).handle();
    muted::apply_fps(&mut h, 30);
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert!(ignoring(&mut h, 0).is_empty());
    let snap = app(&mut h).handle().snapshot();
    assert_eq!((snap.sources[0].width, snap.sources[0].height), (320, 180));
    h.state_mut().shutdown();
}

#[test]
fn a_restart_reads_saved_areas_from_the_studio_file() {
    let dir = Folder::new("shell-marked-restart");
    let (mut h, path) = hall(&dir.0);
    open_form(&mut h);
    mark_and_apply(&mut h);
    let marked = ignoring(&mut h, 1);
    assert_eq!(filed(&path), marked);
    let old = app(&mut h).handle();
    muted::apply_fps(&mut h, 25);
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert_eq!(ignoring(&mut h, 1), marked);
    // The change of settings kept the key, and the form still saves.
    assert_eq!(filed(&path), marked);
    assert!(read(&path).contains("fps = 25"));
    assert_eq!(h.state().unsaved(), None);
    // A second area, on the restarted studio, joins the first in the
    // file.
    open_form(&mut h);
    drag(&mut h, (0.05, 0.05), (0.2, 0.3));
    h.get_by_label(&remove_name(1));
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    let two = ignoring(&mut h, 2);
    assert_eq!(two[0], marked[0]);
    assert!(near(&two[1], &Rect::new(0.05, 0.05, 0.15, 0.25)), "{two:?}");
    assert_eq!(filed(&path), two);
    h.get_by_label(&marked_line(2));
    h.state_mut().shutdown();
}

#[test]
fn a_change_that_does_not_start_leaves_the_old_studio_ignoring_what_it_ignored() {
    let dir = Folder::new("shell-marked-failed");
    let (mut h, path) = hall(&dir.0);
    open_form(&mut h);
    mark_and_apply(&mut h);
    let marked = ignoring(&mut h, 1);
    let with_areas = read(&path);
    let old = app(&mut h).handle();
    let ctx = h.ctx.clone();
    // A detector whose program is not installed loads as a config but
    // does not start: the old studio is started again, from the config
    // it had read before the areas were marked.
    let wanted = setup::Settings {
        detector: Detector::Sam,
        ..setup::current_settings(&with_areas, &dir.0)
    };
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(why.ends_with("the studio runs as it was."), "{why}");
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert!(h.state().running());
    assert_eq!(ignoring(&mut h, 1), marked);
    assert_eq!(read(&path), with_areas, "the file is as before the change");
    h.state_mut().shutdown();
}

#[test]
fn a_list_taken_off_stays_off_the_old_studio_started_again() {
    let dir = Folder::new("shell-marked-failed-emptied");
    // At the launch the studio file gives the first camera the floor,
    // and a second camera nothing.
    let floor = Rect::new(0.0, 0.8, 1.0, 0.2);
    let (mut h, path) = hall_with(&dir.0, |config| {
        config.sources[0].ignore = vec![floor];
        let mut side = config.sources[0].clone();
        side.id = "side".into();
        side.name = Some("Side".into());
        side.ignore = Vec::new();
        config.sources.push(side);
    });
    assert_eq!(ignoring_on(&mut h, 0, 1), [floor]);
    // The floor is taken off in the form, and that is saved.
    open_form(&mut h);
    h.get_by_label(&remove_name(0)).click();
    h.run_steps(2);
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(says(&h, KEPT));
    assert!(ignoring_on(&mut h, 0, 0).is_empty());
    let without = read(&path);
    assert!(filed_on(&path, 0).is_empty());
    // A change that does not start. The old studio starts again from
    // the config it read at its launch, which has the floor, and is
    // told that the floor was taken off: a list with nothing in it is
    // a list to hand on.
    let ctx = h.ctx.clone();
    let wanted = setup::Settings {
        detector: Detector::Sam,
        ..setup::current_settings(&without, &dir.0)
    };
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(why.ends_with("the studio runs as it was."), "{why}");
    assert!(h.state().running());
    assert!(ignoring_on(&mut h, 0, 0).is_empty());
    assert!(ignoring_on(&mut h, 1, 0).is_empty());
    assert_eq!(read(&path), without, "the file is as before the change");
    h.state_mut().shutdown();
}

#[test]
fn the_form_opens_and_applies_while_the_output_is_live() {
    if !live::can_record() {
        return;
    }
    let dir = Folder::new("shell-marked-live");
    let (mut h, path) = hall(&dir.0);
    let handle = app(&mut h).handle();
    live::delivering(&handle);
    live::recording(&handle, &dir.0);
    h.run_steps(2);
    // Sources and Settings are held while the output is live; marking
    // restarts nothing, so its form is not.
    open_form(&mut h);
    mark_and_apply(&mut h);
    assert!(says(&h, KEPT));
    let marked = ignoring(&mut h, 1);
    let snap = handle.snapshot();
    assert_eq!(snap.output.state, OutputState::Running);
    assert_eq!(snap.sources[0].ignore, marked, "the engine that records");
    assert_eq!(filed(&path), marked);
    live::stopped(&handle);
    h.state_mut().shutdown();
}

#[test]
fn the_form_is_left_like_the_other_forms() {
    use unsaved::{BESIDE, click_at, escape};
    let dir = Folder::new("shell-marked-left");
    let (mut h, path) = hall(&dir.0);
    let before = read(&path);
    // Only looked at, Escape closes it, and so does a click beside it.
    open_form(&mut h);
    escape(&mut h);
    assert!(h.state().areas.is_none(), "Escape closes it");
    open_form(&mut h);
    click_at(&mut h, BESIDE);
    assert!(h.state().areas.is_none(), "a click beside it closes it");
    // With an area drawn, neither throws it away, however often.
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    for _ in 0..2 {
        escape(&mut h);
        click_at(&mut h, BESIDE);
    }
    let form = h.state().areas.as_ref().expect("the form stays open");
    assert!(form.edited());
    let drawn = form.changes();
    h.get_by_label(&remove_name(0));
    // No other form opens over it, nor a second one of its own with
    // what another press asked for.
    let ctx = h.ctx.clone();
    h.state_mut().pressed(true, true, &ctx);
    let other = Ask {
        source: SourceId("stage".into()),
        around: Some(Rect::new(0.0, 0.0, 0.1, 0.1)),
    };
    h.state_mut().asked(Some(other.clone()));
    h.run_steps(2);
    assert!(!h.state().picking() && h.state().settings.is_none());
    assert!(h.query_by_label(&remove_name(1)).is_none());
    let form = h
        .state()
        .areas
        .as_ref()
        .expect("the form is the one that was open");
    assert_eq!(form.changes(), drawn, "and it holds what was drawn in it");
    // Its own Cancel gives the drawing up: nothing was sent or written.
    h.get_by_label(areas::CANCEL).click();
    h.run_steps(2);
    assert!(h.state().areas.is_none());
    h.run_steps(8);
    assert!(app(&mut h).handle().snapshot().sources[0].ignore.is_empty());
    assert_eq!(read(&path), before);
    // Opened again, nothing of the drawing is left.
    open_form(&mut h);
    assert!(!h.state().areas.as_ref().unwrap().edited());
    assert!(h.query_by_label(&remove_name(0)).is_none());
    escape(&mut h);
    assert!(h.state().areas.is_none());
    // It does not open over another form.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    assert!(h.state().settings.is_some());
    h.state_mut().asked(Some(other.clone()));
    h.run_steps(2);
    assert!(h.state().areas.is_none());
    h.get_by_label(settings::CANCEL).click();
    h.run_steps(2);
    h.state_mut().shutdown();
    // Nor without a studio to draw it over.
    let mut empty = Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new());
    assert!(!empty.running());
    empty.picker = None;
    empty.asked(Some(other));
    assert!(empty.areas.is_none());
    assert_eq!(empty.unsaved(), None);
}

/// Where the last frame painted pictures, in the order it painted them:
/// the bounds of every mesh with a texture of its own (text is no mesh,
/// and a thumbnail is one). A form over the console paints after it.
fn pictures(h: &Harness<'_, Shell>) -> Vec<egui::Rect> {
    /// Collects them from `shape` and the shapes inside it.
    fn walk(shape: &egui::Shape, found: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, found)),
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                found.push(mesh.calc_bounds());
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

#[test]
fn a_camera_of_another_shape_than_the_program_is_marked_where_it_is_dragged() {
    let dir = Folder::new("shell-marked-shape");
    // A 4 by 3 camera under the hall's 16 by 9 program, with the
    // window's pictures on: the engine's wide shot of it is the middle
    // three quarters of what the camera sees.
    let (mut h, path) = hall_with(&dir.0, |config| {
        config.sources[0].input = SourceConfig::Synthetic {
            width: 160,
            height: 120,
            fps: 30.0,
            subjects: 0,
        };
        config.monitors = MonitorSettings::default();
    });
    let handle = app(&mut h).handle();
    let seen = handle.wait_until(Duration::from_secs(10), |s| {
        s.shots.first().is_some_and(|wide| wide.thumbnail.is_some())
    });
    let snap = seen.expect("a picture of the wide shot");
    let middle = Rect::new(0.0, 0.125, 1.0, 0.75);
    assert!(near(&snap.shots[0].crop, &middle), "{:?}", snap.shots[0]);
    h.run_steps(2);
    open_form(&mut h);
    // The form's picture has the camera's shape, and the wide shot lies
    // on the middle three quarters of it, with the rest said to be dark.
    let picture = h.get_by_label_contains(PICTURE).rect();
    assert!(
        (picture.width() / picture.height() - 4.0 / 3.0).abs() < 0.01,
        "{picture:?}"
    );
    let shown = *pictures(&h).last().expect("the form paints a picture");
    let expected = egui::Rect::from_min_max(
        egui::pos2(picture.left(), picture.top() + picture.height() * 0.125),
        egui::pos2(picture.right(), picture.top() + picture.height() * 0.875),
    );
    assert!(
        (shown.min - expected.min).length() < 1.0 && (shown.max - expected.max).length() < 1.0,
        "{shown:?} for {expected:?}"
    );
    h.get_by_label(areas::BANDS);
    // The lower fifth of that picture, dark band and all, is the lower
    // fifth of what the camera sees: in the engine and in the file.
    drag(&mut h, (0.0, 0.8), (1.0, 1.0));
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(says(&h, KEPT));
    let marked = ignoring(&mut h, 1);
    assert!(
        near(&marked[0], &Rect::new(0.0, 0.8, 1.0, 0.2)),
        "{marked:?}"
    );
    assert_eq!(filed(&path), marked);
    h.state_mut().shutdown();
}

#[test]
fn the_form_fits_the_smallest_window_with_the_most_it_holds() {
    use crate::ui::MIN_SIZE;
    let dir = Folder::new("shell-marked-small");
    // Two cameras to choose from, in the demo, whose form says at length
    // why it will not save.
    let path = studio_file(&dir.0);
    let mut loaded = StudioConfig::load_with_warnings(&path).unwrap();
    let mut side = loaded.config.sources[0].clone();
    side.id = "side".into();
    side.name = Some("Side".into());
    loaded.config.sources.push(side);
    let start = Start::Studio(Box::new(Opened::new(loaded, Err("-".into()), true)));
    let launched = Setup {
        launch: Launch {
            config: path.clone(),
            demo: true,
            plain: false,
        },
        ..setup(&dir.0)
    };
    let mut h = harness(Shell::new(start, launched, QuitSignal::new()));
    h.set_size(MIN_SIZE.into());
    h.run_steps(2);
    // Opened as a wide tile's menu opens it: in a window this low the
    // Subjects heading and its button are further down the panel's
    // scroll.
    h.state_mut().asked(Some(Ask {
        source: SourceId("stage".into()),
        around: None,
    }));
    h.run_steps(4);
    h.get_by_label(&unsaved_line(DEMO_LOCKED));
    h.get_by_label("Side");
    // Eight areas, the most a camera takes, each drawn where the picture
    // is at that moment.
    for i in 0..8_u8 {
        let left = 0.1 * f32::from(i) + 0.01;
        drag(&mut h, (left, 0.1), (left + 0.08, 0.6));
    }
    h.run_steps(3);
    h.get_by_label(&remove_name(7));
    h.get_by_label(&areas::lines::full_line());
    // All of the form is inside the window: its title at the top, its
    // picture, and the two buttons at the bottom.
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, MIN_SIZE.into());
    let parts = [
        h.get_by_label_contains("AREAS TO IGNORE").rect(),
        h.get_by_label_contains(PICTURE).rect(),
        h.get_by_label(areas::APPLY).rect(),
        h.get_by_label(areas::CANCEL).rect(),
    ];
    for part in parts {
        assert!(window.shrink(4.0).contains_rect(part), "{part:?}");
    }
    assert!(parts[1].height() >= 150.0, "a picture to aim at: {parts:?}");
    // And its Apply does what it says.
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(h.state().areas.is_none());
    assert_eq!(ignoring(&mut h, 8).len(), 8);
    h.state_mut().shutdown();
}

#[test]
fn each_camera_keeps_its_own_areas() {
    let dir = Folder::new("shell-marked-two");
    let (mut h, path) = hall_with(&dir.0, |config| {
        let mut side = config.sources[0].clone();
        side.id = "side".into();
        side.name = Some("Side".into());
        config.sources.push(side);
    });
    // One Apply for both cameras: the band on the first, a corner on the
    // second, chosen by its name above the picture.
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    h.get_by_label("Side").click();
    h.run_steps(2);
    assert!(
        h.query_by_label(&remove_name(0)).is_none(),
        "the second camera has no area yet"
    );
    drag(&mut h, (0.1, 0.1), (0.3, 0.4));
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(says(&h, KEPT));
    let stage = ignoring_on(&mut h, 0, 1);
    let side = ignoring_on(&mut h, 1, 1);
    assert!(near(&stage[0], &BAND), "{stage:?}");
    assert!(near(&side[0], &Rect::new(0.1, 0.1, 0.2, 0.3)), "{side:?}");
    assert_eq!(filed_on(&path, 0), stage);
    assert_eq!(filed_on(&path, 1), side);
    h.get_by_label(&marked_line(2));

    // The second camera's area taken off again: the first keeps its own,
    // in the engine and in the file.
    open_form(&mut h);
    h.get_by_label("Side").click();
    h.run_steps(2);
    h.get_by_label(&remove_name(0)).click();
    h.run_steps(2);
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    assert!(ignoring_on(&mut h, 1, 0).is_empty());
    assert_eq!(ignoring_on(&mut h, 0, 1), stage);
    assert_eq!(filed_on(&path, 0), stage);
    assert!(filed_on(&path, 1).is_empty());
    h.get_by_label(&marked_line(1));

    // A restart sends or reads each camera its own.
    let old = app(&mut h).handle();
    muted::apply_fps(&mut h, 25);
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert_eq!(ignoring_on(&mut h, 0, 1), stage);
    assert!(ignoring_on(&mut h, 1, 0).is_empty());
    h.state_mut().shutdown();
}

#[test]
fn an_area_taken_off_a_camera_stays_off_it_across_a_restart() {
    let dir = Folder::new("shell-marked-cleared");
    // A studio whose file gives its camera an area.
    let (mut h, path) = hall_with(&dir.0, |config| config.sources[0].ignore = vec![BAND]);
    let with_area = read(&path);
    assert_eq!(ignoring(&mut h, 1), [BAND]);
    h.get_by_label(&marked_line(1));
    // The file goes from under the window, and the area is removed in
    // the form: the engine takes that, the file cannot.
    std::fs::remove_file(&path).unwrap();
    open_form(&mut h);
    h.get_by_label(&remove_name(0)).click();
    h.run_steps(2);
    h.get_by_label(areas::APPLY).click();
    h.run_steps(2);
    let said = not_saved(&format!("cannot read {}", path.display()));
    assert!(says(&h, &said), "the failure is said");
    assert!(ignoring(&mut h, 0).is_empty());
    // The file is back, with its area. A restart reads it, and the
    // engine that starts is told what the operator said last: nothing is
    // ignored on this camera.
    std::fs::write(&path, &with_area).unwrap();
    let old = app(&mut h).handle();
    muted::apply_fps(&mut h, 25);
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert!(ignoring(&mut h, 0).is_empty());
    assert_eq!(filed(&path), [BAND], "the file has what it had");
    h.state_mut().shutdown();
}

/// Presses and releases `key` as a finger does, each on a frame of its
/// own. (A key that is never released is a key held down, and its next
/// press a repeat, which no shortcut takes.)
fn tap(h: &mut Harness<'_, Shell>, key: egui::Key) {
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn a_key_typed_at_the_form_never_cuts() {
    let dir = Folder::new("shell-marked-keys");
    let (mut h, _path) = hall(&dir.0);
    let handle = app(&mut h).handle();
    live::delivering(&handle);
    h.run_steps(2);
    assert_eq!(handle.snapshot().switcher.program, None);
    // With the form open the console's shortcuts are off: Space and
    // Enter take nothing to program, however long the engine is given,
    // and they do not press the button again that opened the form (it
    // was the last thing clicked), which would open a new form over
    // what was drawn.
    open_form(&mut h);
    drag(&mut h, (0.25, 0.5), (0.75, 0.75));
    let drawn = h.state().areas.as_ref().expect("open").changes();
    assert_eq!(drawn.len(), 1, "{drawn:?}");
    tap(&mut h, egui::Key::Space);
    tap(&mut h, egui::Key::Enter);
    h.run_steps(4);
    let tick = handle.snapshot().tick;
    handle
        .wait_until(Duration::from_secs(10), |s| s.tick > tick + 5)
        .expect("the engine ticks");
    assert_eq!(handle.snapshot().switcher.program, None, "nothing was cut");
    let form = h.state().areas.as_ref().expect("the form is still open");
    assert_eq!(form.changes(), drawn, "with what was drawn in it");
    // The same key cuts once the form is closed.
    h.get_by_label(areas::CANCEL).click();
    h.run_steps(2);
    assert!(h.state().areas.is_none());
    tap(&mut h, egui::Key::Space);
    h.run_steps(2);
    let cut = handle.wait_until(Duration::from_secs(10), |s| s.switcher.program.is_some());
    assert!(cut.is_some(), "Space cuts once the form is closed");
    h.state_mut().shutdown();
}
