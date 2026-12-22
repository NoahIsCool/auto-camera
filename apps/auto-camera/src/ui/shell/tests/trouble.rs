//! Tests of a window whose studio did not open: the trouble card instead
//! of no window, and each way out of it to a running studio.

use std::sync::mpsc::{channel, sync_channel};

use super::*;
use crate::ui::shell::trouble::{FRESH, NOT_OPENED, NOT_STARTED, STILL, TRY_AGAIN};

/// Text that is no studio file, nor TOML at all.
const SPOILT: &str = "this is = = not a studio\n";

/// A window on the launch `setup` describes, whose config did not load.
fn unloaded(setup: Setup) -> Harness<'static, Shell> {
    let error = load(&setup.launch, None, setup.shows.clone()).expect_err("it does not load");
    let shell = Shell::new(Start::Unloaded(error), setup, QuitSignal::new());
    assert!(!shell.running() && !shell.picking());
    let mut h = harness(shell);
    h.run_steps(2);
    h
}

/// The text of the file at `path`.
fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// Makes the studio file at `path`, in `dir`, ask for the SAM 3.1
/// detector, whose program is not installed where the tests run: the file
/// loads, and its engine does not start.
pub(super) fn ask_for_sam(path: &Path, dir: &Path) {
    let now = setup::current_settings(&text(path), dir);
    let wanted = setup::Settings {
        detector: Detector::Sam,
        ..now
    };
    setup::save(path, &Change::Settings(wanted), None).unwrap();
}

#[test]
fn a_studio_file_that_does_not_load_opens_the_window_on_its_card() {
    let dir = Folder::new("shell-unloaded");
    let path = dir.0.join("hall.toml");
    std::fs::write(&path, SPOILT).unwrap();
    let mut h = unloaded(named(&dir.0, &path));
    assert_eq!(h.state().title(), "Auto Camera");
    h.get_by_label(NOT_OPENED);
    h.get_by_label_contains("cannot parse");
    // The file is no TOML, so no form can open on it: a fresh studio and
    // another try are what there is.
    for absent in [header::SOURCES, header::SETTINGS] {
        assert!(h.query_by_label(absent).is_none(), "{absent}");
    }
    h.get_by_label(FRESH);
    h.get_by_label(TRY_AGAIN);
    // Showing the card writes nothing, and the quit key closes the window
    // as it closes any other.
    assert_eq!(text(&path), SPOILT);
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    request_close(&mut h);
    h.step();
    assert!(!asked(&h).contains(&egui::ViewportCommand::CancelClose));
}

#[test]
fn another_try_says_when_nothing_changed_and_opens_the_studio_once_it_loads() {
    let dir = Folder::new("shell-retry");
    let path = dir.0.join("hall.toml");
    std::fs::write(&path, SPOILT).unwrap();
    let mut h = unloaded(named(&dir.0, &path));
    assert!(h.query_by_label(STILL).is_none());
    h.get_by_label(TRY_AGAIN).click();
    h.run_steps(3);
    h.get_by_label(STILL);
    h.get_by_label(NOT_OPENED);
    assert!(!h.state().running());
    // The file is put right behind the window (a copy brought back, a
    // drive plugged in): the next try opens it, with what its loader has
    // to say in the status bar, raised now and not at the launch.
    let steps = (crate::ui::notices::NOTICE_FOR.as_secs_f64() / 0.25) as usize;
    h.run_steps(steps + 2);
    studio_file(&dir.0);
    let unversioned: String = text(&path)
        .lines()
        .filter(|line| !line.starts_with("schema"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(&path, unversioned).unwrap();
    h.get_by_label(TRY_AGAIN).click();
    h.run_steps(3);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(h.state().trouble.is_none());
    assert_eq!(h.state().title(), "Auto Camera · stage");
    h.get_by_label_contains("no `schema` key");
    assert!(h.query_by_label(NOT_OPENED).is_none());
    // Its Sources and Settings write the file that was read.
    assert_eq!(h.state().file, Ok(path));
    h.state_mut().shutdown();
}

#[test]
fn a_fresh_studio_takes_the_broken_files_place_and_keeps_it_beside_it() {
    let dir = Folder::new("shell-fresh");
    let path = dir.0.join("hall.toml");
    std::fs::write(&path, SPOILT).unwrap();
    let mut h = unloaded(named(&dir.0, &path));
    h.get_by_label(FRESH).click();
    h.run_steps(3);
    assert!(h.state().picking() && h.state().fresh);
    assert_eq!(h.state().title(), "Auto Camera · Sources");
    // Nothing is touched until the picker's own button, and its Cancel
    // leads back to the card.
    assert_eq!(text(&path), SPOILT);
    h.get_by_label(CANCEL).click();
    h.run_steps(3);
    assert!(!h.state().picking() && !h.state().fresh);
    h.get_by_label(NOT_OPENED);
    assert_eq!(text(&path), SPOILT);
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);

    h.get_by_label(FRESH).click();
    h.run_steps(3);
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(h.state().trouble.is_none() && !h.state().fresh);
    // The new studio is where the old one was, and the old one beside it,
    // byte for byte, which the window says once.
    let kept = dir.0.join("hall.kept.toml");
    assert_eq!(text(&kept), SPOILT);
    assert!(text(&path).contains("clip.mp4"));
    h.get_by_label_contains("is kept as");
    h.get_by_label_contains("hall.kept.toml");
    // From here on the picker is the running studio's, and keeps nothing.
    h.get_by_label(header::SOURCES).click();
    h.run_steps(2);
    assert!(h.state().picking() && !h.state().fresh);
    h.state_mut().shutdown();
}

#[test]
fn a_fresh_studio_that_cannot_be_made_puts_the_old_file_back() {
    let dir = Folder::new("shell-fresh-failed");
    let path = dir.0.join("hall.toml");
    std::fs::write(&path, SPOILT).unwrap();
    let mut h = unloaded(named(&dir.0, &path));
    h.get_by_label(FRESH).click();
    h.run_steps(3);
    assert!(h.state().fresh);
    // A change no fresh studio can be written from (settings need a
    // studio file to change): the old file was moved aside for it, and is
    // back.
    let ctx = h.ctx.clone();
    let settings = setup::current_settings("", &dir.0);
    let why = h
        .state_mut()
        .open(&Change::Settings(settings), &ctx)
        .unwrap_err();
    assert!(why.contains("choose the sources first"), "{why}");
    assert_eq!(text(&path), SPOILT);
    assert!(!dir.0.join("hall.kept.toml").exists());
    assert!(!h.state().running());
    assert!(h.state().trouble.is_some(), "the card is still behind it");
}

#[test]
fn an_engine_that_does_not_start_opens_the_window_on_its_card_and_settings_put_it_right() {
    let dir = Folder::new("shell-unstartable");
    let path = studio_file(&dir.0);
    ask_for_sam(&path, &dir.0);
    let before = text(&path);
    // The run's trace goes to the first engine that starts.
    let (trace, traced) = sync_channel(4096);
    let setup = Setup {
        options: Some(EngineOptions {
            trace: Some(trace),
            ..EngineOptions::default()
        }),
        ..named(&dir.0, &path)
    };
    let shell = Shell::new(opened(&path, false), setup, QuitSignal::new());
    assert!(!shell.running(), "the engine did not start");
    assert!(shell.setup.options.is_some(), "its options are kept");
    let mut h = harness(shell);
    h.run_steps(2);
    assert_eq!(h.state().title(), "Auto Camera");
    h.get_by_label(NOT_STARTED);
    h.get_by_label_contains("program not found");
    for way in [header::SOURCES, header::SETTINGS, FRESH, TRY_AGAIN] {
        h.get_by_label(way);
    }
    // Another try comes to the same, and says so.
    h.get_by_label(TRY_AGAIN).click();
    h.run_steps(3);
    h.get_by_label(STILL);
    assert!(h.state().setup.options.is_some());

    // Settings… opens the panel the console opens, with a Cancel that
    // leads back to the card.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(3);
    assert!(h.state().settings.is_some());
    assert_eq!(h.state().title(), "Auto Camera · Settings");
    h.get_by_label(settings::CANCEL).click();
    h.run_steps(3);
    assert!(h.state().settings.is_none());
    h.get_by_label(NOT_STARTED);
    assert_eq!(text(&path), before);

    // With the detector turned off the studio starts, the card is gone,
    // and the file says what the form said.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(3);
    h.state_mut().settings.as_mut().unwrap().detector.choice = Detector::Off;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(h.state().trouble.is_none() && h.state().settings.is_none());
    assert_eq!(h.state().title(), "Auto Camera · stage");
    let now = setup::current_settings(&text(&path), &dir.0);
    assert_eq!(now.detector, Detector::Off);
    assert!(h.query_by_label(NOT_STARTED).is_none());
    // That engine, the first to start, has the run's trace; the shell
    // has let go of it, so the file closes when this engine stops.
    assert!(h.state().setup.options.is_none());
    traced
        .recv_timeout(Duration::from_secs(10))
        .expect("the engine that started is traced");
    h.state_mut().shutdown();
    h.state_mut().studio = None;
    assert!(
        traced.iter().count() < 4096,
        "the channel closed with its engine"
    );
}

#[test]
fn a_form_that_cannot_repair_the_studio_says_why_and_leads_back_to_the_card() {
    let dir = Folder::new("shell-unrepaired");
    // A TOML document whose fault is in a part no form writes.
    let path = dir.0.join("hall.toml");
    let unfit = format!("{}\n[tuning]\nno_such_key = 1\n", {
        studio_file(&dir.0);
        text(&path)
    });
    std::fs::write(&path, &unfit).unwrap();
    let mut h = unloaded(named(&dir.0, &path));
    h.get_by_label(NOT_OPENED);
    // Sources… opens on what the file reads, and its Open is refused,
    // since the result would still not load: the file stays as it was.
    h.get_by_label(header::SOURCES).click();
    h.run_steps(3);
    assert!(h.state().picking() && !h.state().fresh);
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.run_steps(4);
    assert!(h.state().picking(), "the form stays open");
    h.get_by_label_contains("was not changed");
    assert_eq!(text(&path), unfit);
    assert!(!h.state().running());
    // Its Cancel is still there, and leads back to the card, from where a
    // fresh studio is one press away.
    h.get_by_label(CANCEL).click();
    h.run_steps(3);
    assert!(!h.state().picking());
    h.get_by_label(NOT_OPENED);
    h.get_by_label(FRESH);
}

#[test]
fn a_show_the_launch_named_is_laid_over_the_studio_once_it_is_repaired() {
    let dir = Folder::new("shell-show-repaired");
    let path = studio_file(&dir.0);
    ask_for_sam(&path, &dir.0);
    let show = dir.0.join("sunday.show.toml");
    std::fs::write(
        &show,
        "show = 1\nstudio = \"hall.toml\"\n\n[[queries]]\nname = \"Pastor\"\n\
         prompt = \"a pastor\"\n\n[director]\nmode = \"auto\"\n",
    )
    .unwrap();
    let setup = named(&dir.0, &show);
    let found = load(&setup.launch, None, setup.shows.clone()).unwrap();
    let start = Start::Studio(Box::new(Opened::found(found, false)));
    let shell = Shell::new(start, setup, QuitSignal::new());
    assert!(!shell.running());
    // The studio file under the show is the one the forms write.
    assert_eq!(shell.file.as_deref(), Ok(path.as_path()));
    let mut h = harness(shell);
    h.run_steps(2);
    h.get_by_label(NOT_STARTED);
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(3);
    h.state_mut().settings.as_mut().unwrap().detector.choice = Detector::Off;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    // What opened is what the launch asked for: the show's prompt and
    // director over the repaired studio, saving back to the show.
    let snap = app(&mut h).handle().snapshot();
    let names: Vec<&str> = snap.queries.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["Pastor"]);
    assert_eq!(snap.director.mode, DirectorMode::Auto);
    let target = h.state().studio.as_ref().unwrap().parts.show.clone();
    assert!(
        crate::show::same_file(&target.unwrap().path, &show),
        "Save show writes the show that was opened"
    );
    assert!(
        !text(&path).contains("Pastor"),
        "the studio file is its own"
    );
    h.state_mut().shutdown();
}

#[test]
fn a_demo_that_does_not_load_offers_only_another_try() {
    let dir = Folder::new("shell-demo-unloaded");
    let path = dir.0.join("demo.toml");
    std::fs::write(&path, SPOILT).unwrap();
    let demo = Setup {
        launch: Launch {
            config: path.clone(),
            demo: true,
            plain: false,
        },
        ..setup(&dir.0)
    };
    let h = unloaded(demo);
    h.get_by_label(NOT_OPENED);
    for absent in [header::SOURCES, header::SETTINGS, FRESH] {
        assert!(h.query_by_label(absent).is_none(), "{absent}");
    }
    h.get_by_label(TRY_AGAIN);
    h.get_by_label(DEMO_LOCKED);
    assert_eq!(text(&path), SPOILT);
}

#[test]
fn the_window_says_how_it_ended() {
    // Closed on the card of a config that did not load.
    let dir = Folder::new("shell-ended");
    let path = dir.0.join("hall.toml");
    std::fs::write(&path, SPOILT).unwrap();
    let setup = named(&dir.0, &path);
    let error = load(&setup.launch, None, setup.shows.clone()).unwrap_err();
    let (tx, ended) = channel();
    let mut shell = Shell::new(Start::Unloaded(error), setup, QuitSignal::new()).reporting(tx);
    eframe::App::on_exit(&mut shell, None);
    let unloaded = Ended {
        trouble: Some(Kind::Config),
        started: false,
    };
    assert_eq!(ended.try_recv(), Ok(unloaded));
    // Once: a second call has nothing more to say.
    eframe::App::on_exit(&mut shell, None);
    assert!(ended.try_recv().is_err());

    // Closed on the card of an engine that did not start, with a form
    // open over it.
    let path = studio_file(&dir.0);
    ask_for_sam(&path, &dir.0);
    let (tx, ended) = channel();
    let shell = Shell::new(
        opened(&path, false),
        named(&dir.0, &path),
        QuitSignal::new(),
    );
    let mut h = harness(shell.reporting(tx));
    h.run_steps(2);
    h.get_by_label(header::SOURCES).click();
    h.run_steps(3);
    assert!(h.state().picking());
    eframe::App::on_exit(h.state_mut(), None);
    let unstarted = Ended {
        trouble: Some(Kind::Engine),
        started: false,
    };
    assert_eq!(ended.try_recv(), Ok(unstarted));

    // Closed on a studio that ran.
    let run = Folder::new("shell-ended-ran");
    let path = studio_file(&run.0);
    let (tx, ended) = channel();
    let shell = Shell::new(
        opened(&path, false),
        named(&run.0, &path),
        QuitSignal::new(),
    );
    let mut h = harness(shell.reporting(tx));
    h.run_steps(2);
    eframe::App::on_exit(h.state_mut(), None);
    let ran = Ended {
        trouble: None,
        started: true,
    };
    assert_eq!(ended.try_recv(), Ok(ran));
}
