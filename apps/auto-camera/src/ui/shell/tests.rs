//! Tests of the window's shell: the picker before a studio, and a change
//! of sources or settings while one runs, with what the operator did in
//! the window carried across the restart. A window whose studio did not
//! open is tested in [`trouble`], the saved show that comes back on
//! the next launch in [`saved_show`], the notice a frame ahead of a
//! restart in [`busy`], a change asked of an engine that does not answer
//! in [`unanswered`], one asked while the output is live in [`live`], one
//! that leaves no studio running in [`stopped`], leaving a form that
//! holds changes in [`unsaved`], the notice a frame ahead of the
//! shutdown of a window that closes in [`closing`], the card such a
//! window stays up on when its show's end needs a look in [`farewell`],
//! a close request that reaches a window which is not drawn in
//! [`unseen`], a muted program across a restart in [`muted`], and areas
//! to ignore marked in the window in [`marked`].

mod busy;
mod closing;
mod farewell;
mod live;
mod marked;
mod muted;
mod owed;
mod recalled;
mod saved_show;
mod stopped;
mod trouble;
mod unanswered;
mod unsaved;
mod unseen;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::setup::{self, AudioDevices, Camera, Detector, Sound};
use crate::testing::temp_path;
use crate::ui::panels;
use crate::ui::picker::{CANCEL, OPEN};
use ac_director::DirectorMode;
use ac_engine::{EngineCommand, EngineSnapshot, LoadedConfig, MonitorSettings, QuerySettings};
use ac_sources::SourceConfig;
use ac_switcher::{Transition, TransitionKind};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use open::{DEMO_LOCKED, JSON_LOCKED};

/// No cameras.
fn none() -> Result<Vec<Camera>, String> {
    Ok(Vec::new())
}

/// No audio inputs.
fn no_audio() -> AudioDevices {
    Ok(Vec::new())
}

/// A shell harness on `shell` at the window's size.
fn harness(shell: Shell) -> Harness<'static, Shell> {
    Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui_state(|ui, shell: &mut Shell| shell.frame(ui), shell)
}

/// A folder of its own for one test's studio file, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    /// A new folder named after `name`.
    fn new(name: &str) -> Self {
        let dir = temp_path(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// How the shell opens studios in these tests: a plain launch whose studio
/// file would be `default.toml` in `dir`, which no test that opens another
/// studio may write, with shows saved in a folder of `dir`.
fn setup(dir: &Path) -> Setup {
    Setup {
        launch: Launch {
            config: dir.join("default.toml"),
            demo: false,
            plain: true,
        },
        save_show: None,
        shows: Ok(dir.join("shows")),
        lost: None,
        options: None,
        lister: none,
        audio: no_audio,
    }
}

/// [`setup`] for a launch that named the studio file `config`, as
/// `--config` does.
fn named(dir: &Path, config: &Path) -> Setup {
    Setup {
        launch: Launch {
            config: config.to_owned(),
            demo: false,
            plain: false,
        },
        ..setup(dir)
    }
}

/// The comment the hall's studio file opens with, which the window keeps.
const COMMENT: &str = "# The hall's studio.\n";

/// Writes a small studio file, `hall.toml`, into `dir`: one test pattern,
/// one prompt, no detector, opening with [`COMMENT`]. Returns its path.
fn studio_file(dir: &Path) -> PathBuf {
    let mut config = StudioConfig::with_source(
        "stage",
        SourceConfig::Synthetic {
            width: 160,
            height: 90,
            fps: 30.0,
            subjects: 0,
        },
    );
    config.output.width = 160;
    config.output.height = 90;
    config.monitors = MonitorSettings::disabled();
    config
        .queries
        .push(QuerySettings::new("Speaker", "a person"));
    let path = dir.join("hall.toml");
    let text = format!("{COMMENT}{}", toml::to_string(&config).unwrap());
    std::fs::write(&path, text).unwrap();
    path
}

/// The studio file at `path` as a launch opens it, with no show target;
/// the demo when `demo`.
fn opened(path: &Path, demo: bool) -> Start {
    let loaded = StudioConfig::load_with_warnings(path).unwrap();
    Start::Studio(Box::new(Opened::new(loaded, Err("no target".into()), demo)))
}

/// A window on the studio file `hall.toml` written into `dir`, with its
/// path.
fn hall(dir: &Path) -> (Harness<'static, Shell>, PathBuf) {
    let path = studio_file(dir);
    let shell = Shell::new(opened(&path, false), named(dir, &path), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    (h, path)
}

/// The running studio's app.
fn app<'a>(h: &'a mut Harness<'_, Shell>) -> &'a mut OperatorApp {
    &mut h.state_mut().studio.as_mut().expect("a studio runs").app
}

/// Does in the window what no studio file holds: a second prompt, the
/// director on Auto, a dip of a second and a half, and a stream address
/// typed into the Output panel.
fn operate(h: &mut Harness<'_, Shell>) {
    let handle = app(h).handle();
    for command in [
        EngineCommand::AddQuery {
            name: "Drummer".into(),
            prompt: "a drummer".into(),
            presets: None,
            literal: false,
        },
        EngineCommand::SetDirectorMode {
            mode: DirectorMode::Auto,
        },
        EngineCommand::SetTransition {
            transition: Transition {
                kind: TransitionKind::Dip,
                duration: 1.5,
            },
        },
    ] {
        handle.send(command).unwrap();
    }
    app(h).console_mut().output_form().rtmp_url = TYPED.into();
    app(h).console_mut().query_form().prompt = "half a prom".into();
    h.run_steps(2);
}

/// The stream address [`operate`] types into the Output panel.
const TYPED: &str = "rtmp://typed.example/app/typed-key";

/// The running studio's snapshot once it shows what [`operate`] did;
/// panics when it never does.
fn operated(h: &mut Harness<'_, Shell>) -> Arc<EngineSnapshot> {
    let handle = app(h).handle();
    // The commands reach the engine one by one, and a tick can fall
    // between any two of them: a snapshot with the first one's mark need
    // not have the last one's yet.
    let snap = handle.wait_until(Duration::from_secs(10), |s| {
        s.queries.len() == 2
            && s.director.mode == DirectorMode::Auto
            && s.switcher.transition.kind == TransitionKind::Dip
    });
    let snap = snap.unwrap_or_else(|| {
        let now = handle.snapshot();
        let (mode, transition) = (now.director.mode, now.switcher.transition);
        panic!("{:?} {mode:?} {transition:?}", now.queries)
    });
    let names: Vec<&str> = snap.queries.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["Speaker", "Drummer"]);
    assert_eq!(snap.director.mode, DirectorMode::Auto);
    assert_eq!(snap.switcher.transition.kind, TransitionKind::Dip);
    assert_eq!(snap.switcher.transition.duration, 1.5);
    assert_eq!(app(h).console_mut().query_form().prompt, "half a prom");
    snap
}

/// The Mac's Cmd key held, as egui reports it there.
const CMD: egui::Modifiers = egui::Modifiers {
    alt: false,
    ctrl: false,
    shift: false,
    mac_cmd: true,
    command: true,
};

/// Draws one frame in which `key` is pressed with `modifiers` held, and
/// returns what that frame asked of the window.
fn press(
    h: &mut Harness<'_, Shell>,
    key: egui::Key,
    modifiers: egui::Modifiers,
) -> Vec<egui::ViewportCommand> {
    h.input_mut().events.push(egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    });
    h.step();
    asked(h)
}

/// What the last frame asked of the window.
fn asked(h: &Harness<'_, Shell>) -> Vec<egui::ViewportCommand> {
    h.output().viewport_output[&egui::ViewportId::ROOT]
        .commands
        .clone()
}

/// The window's close button, or the close request that the window's own
/// `Close` command comes back as: seen by the next frame.
fn request_close(h: &mut Harness<'_, Shell>) {
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
}

#[test]
fn the_macs_quit_and_close_keys_ask_the_window_to_close() {
    let dir = Folder::new("shell-cmd-q");
    let (mut h, _) = hall(&dir.0);
    for key in [egui::Key::Q, egui::Key::W] {
        let sent = press(&mut h, key, CMD);
        assert!(
            sent.contains(&egui::ViewportCommand::Close),
            "{key:?}: {sent:?}"
        );
    }
    // The keys alone ask nothing, nor does Ctrl-W, which elsewhere than on
    // a Mac deletes a word in a text field; Ctrl-Q is the quit key there.
    let ctrl = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    for (key, modifiers) in [
        (egui::Key::Q, egui::Modifiers::NONE),
        (egui::Key::W, egui::Modifiers::NONE),
        (egui::Key::W, ctrl),
    ] {
        let sent = press(&mut h, key, modifiers);
        assert!(
            !sent.contains(&egui::ViewportCommand::Close),
            "{key:?} with {modifiers:?}: {sent:?}"
        );
    }
    let sent = press(&mut h, egui::Key::Q, ctrl);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    // With a form open over the studio they still ask: the way out of the
    // app is never behind a dialog.
    h.get_by_label(header::SOURCES).click();
    h.run_steps(2);
    assert!(h.state().picking());
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    // The key itself stopped nothing: closing is the window's to do.
    assert!(h.state().running());
    h.state_mut().shutdown();
}

#[test]
fn the_quit_key_closes_a_window_without_a_studio_too() {
    let dir = Folder::new("shell-cmd-q-picker");
    let shell = Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    // Nothing is live, so the close request it comes back as is let
    // through: no frame cancels it.
    request_close(&mut h);
    h.step();
    assert!(!asked(&h).contains(&egui::ViewportCommand::CancelClose));
    assert!(!dir.0.join("default.toml").exists(), "nothing was written");
}

#[test]
fn the_quit_key_during_a_recording_is_asked_about_like_the_close_button() {
    use super::busy::{CLOSING, painted};
    use crate::ui::close_guard::{KEEP_RUNNING, Question};
    if !(crate::testing::have("ffmpeg") && crate::testing::have("ffprobe")) {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let dir = Folder::new("shell-cmd-q-live");
    let (mut h, _) = hall(&dir.0);
    let handle = app(&mut h).handle();
    handle
        .wait_until(Duration::from_secs(10), |s| {
            s.shots.first().is_some_and(|w| w.available)
        })
        .expect("the source delivers frames");
    let recording = dir.0.join("show.mp4");
    handle
        .send(EngineCommand::StartOutput {
            rtmp_url: None,
            record_path: Some(recording.clone()),
        })
        .unwrap();
    handle
        .wait_until(Duration::from_secs(20), |s| {
            s.output.state == ac_engine::OutputState::Running
        })
        .expect("the recording runs");
    h.run_steps(2);
    // Cmd-Q asks the window to close; the request comes back with the
    // next frame, which cancels it and asks the operator.
    let sent = press(&mut h, egui::Key::Q, CMD);
    assert!(sent.contains(&egui::ViewportCommand::Close), "{sent:?}");
    request_close(&mut h);
    h.step();
    assert!(asked(&h).contains(&egui::ViewportCommand::CancelClose));
    h.run_steps(2);
    h.get_by_label(Question::Close.title());
    // "Keep running" keeps the show: the engine records on.
    h.get_by_label(KEEP_RUNNING).click();
    h.run_steps(2);
    assert!(h.query_by_label(Question::Close.title()).is_none());
    let before = handle.snapshot();
    handle
        .wait_until(Duration::from_secs(10), |s| {
            s.output.frames_pushed > before.output.frames_pushed
        })
        .expect("the recording goes on");
    // Asked again and confirmed, the window closes itself, and its own
    // request is not asked about again. Nothing said that the window was
    // closing while the question was open.
    press(&mut h, egui::Key::Q, CMD);
    request_close(&mut h);
    h.run_steps(3);
    assert!(!painted(&h.output().shapes, CLOSING));
    h.get_by_label(Question::Close.confirm()).click();
    h.step();
    assert!(asked(&h).contains(&egui::ViewportCommand::Close));
    request_close(&mut h);
    h.step();
    assert!(h.query_by_label(Question::Close.title()).is_none());
    // That request is held back for the one frame that says the window is
    // closing, while the recording still runs.
    assert!(asked(&h).contains(&egui::ViewportCommand::CancelClose));
    assert!(painted(&h.output().shapes, CLOSING));
    assert!(handle.snapshot().running);
    // The next frame shuts the engine down, which finishes the recording,
    // and asks the window to close; that request goes through.
    h.step();
    assert!(!handle.snapshot().running, "the engine was shut down");
    assert!(asked(&h).contains(&egui::ViewportCommand::Close));
    let size = std::fs::metadata(&recording).map_or(0, |m| m.len());
    assert!(size > 0, "the recording was finished");
    request_close(&mut h);
    h.step();
    assert!(!asked(&h).contains(&egui::ViewportCommand::CancelClose));
}

#[test]
fn leaving_the_window_stops_the_engine_and_lets_the_studio_go() {
    // What eframe calls on every way out, the Dock's Quit included, after
    // which the process may end without dropping the shell.
    let dir = Folder::new("shell-exit");
    let (mut h, _) = hall(&dir.0);
    let handle = app(&mut h).handle();
    assert!(handle.snapshot().running);
    eframe::App::on_exit(h.state_mut(), None);
    assert!(!handle.snapshot().running, "the engine was shut down");
    assert!(!h.state().running(), "nothing is left to the shell's drop");
    // Again changes nothing (the usual way out drops the shell next).
    eframe::App::on_exit(h.state_mut(), None);
    assert!(!h.state().running());
}

#[test]
fn without_a_studio_the_picker_writes_one_and_opens_it() {
    let dir = Folder::new("shell-first-run");
    let studio = dir.0.join("default.toml");
    let shell = Shell::new(Start::Picker, setup(&dir.0), QuitSignal::new());
    assert!(shell.picking() && !shell.running());
    assert_eq!(shell.title(), "Auto Camera · Sources");
    let mut h = harness(shell);
    h.run_steps(2);
    assert!(h.query_by_label(CANCEL).is_none());
    // A file that is not a video: the source starts offline and is
    // retried, the engine runs.
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(!h.state().picking());
    assert_eq!(h.state().title(), "Auto Camera · clip");
    assert!(
        std::fs::read_to_string(&studio)
            .unwrap()
            .contains("clip.mp4")
    );
    // No model is installed beside this studio, so its detector was left
    // off: the window says so once, and the Prompts panel for as long as
    // none runs.
    let once = "The detector is off, so prompts will not find anyone yet.";
    h.get_by_label_contains(once);
    h.get_by_label(panels::NO_DETECTOR);
    let steps = (crate::ui::notices::NOTICE_FOR.as_secs_f64() / 0.25) as usize;
    h.run_steps(steps + 2);
    assert!(h.query_by_label_contains(once).is_none());
    h.get_by_label(panels::NO_DETECTOR);
    h.state_mut().shutdown();
}

#[test]
fn a_window_without_a_home_says_so_above_its_first_picker_only() {
    let dir = Folder::new("shell-lost");
    let lost = "Auto Camera cannot find its own folder.";
    let setup = Setup {
        lost: Some(lost.into()),
        ..setup(&dir.0)
    };
    let shell = Shell::new(Start::Picker, setup, QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    h.get_by_label(lost);
    // The picker under it works as ever.
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    assert!(h.query_by_label(lost).is_none());
    // Over the running studio the picker is about its sources, not about
    // where the studio is kept.
    h.get_by_label(header::SOURCES).click();
    h.run_steps(2);
    assert!(h.state().picking());
    assert!(h.query_by_label(lost).is_none());
    h.state_mut().shutdown();
}

#[test]
fn sources_opens_the_picker_over_a_running_studio_and_cancel_keeps_it() {
    let dir = Folder::new("shell-sources");
    let (mut h, path) = hall(&dir.0);
    let before = std::fs::read_to_string(&path).unwrap();
    assert!(h.state().running() && !h.state().picking());
    h.get_by_label(header::SOURCES).click();
    h.run_steps(2);
    assert!(h.state().picking());
    h.get_by_label(CANCEL).click();
    h.run_steps(2);
    assert!(!h.state().picking());
    assert!(h.state().running());
    // Nothing was written.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(!dir.0.join("default.toml").exists());
    h.state_mut().shutdown();
}

#[test]
fn settings_change_the_open_studio_and_keep_what_the_operator_did() {
    let dir = Folder::new("shell-settings");
    let (mut h, path) = hall(&dir.0);
    operate(&mut h);
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    assert!(h.state().settings.is_some());
    h.get_by_label(settings::UNCHANGED);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none(), "{:?}", h.state());
    assert!(h.state().running());
    // The open studio's file was written, not the window's default one, and
    // only where it changed.
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with(COMMENT), "{text}");
    assert!(text.contains("fps = 25"), "{text}");
    assert!(
        !text.contains("Drummer"),
        "the window's prompts stay its own"
    );
    assert!(!dir.0.join("default.toml").exists());
    // The restarted studio has what the operator did, and what they typed.
    operated(&mut h);
    assert_eq!(app(&mut h).console_mut().output_form().rtmp_url, TYPED);

    // A stream address stored in Settings is the one the Output panel shows
    // from then on.
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    let stored = "rtmp://stored.example/app/stored-key";
    h.state_mut().settings.as_mut().unwrap().output.stream = stored.into();
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none(), "{:?}", h.state());
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("rtmp_url = \"{stored}\"")), "{text}");
    operated(&mut h);
    assert_eq!(app(&mut h).console_mut().output_form().rtmp_url, stored);
    h.state_mut().shutdown();
}

#[test]
fn sources_write_the_open_studio_and_keep_what_the_operator_did() {
    let dir = Folder::new("shell-named-sources");
    let (mut h, path) = hall(&dir.0);
    operate(&mut h);
    h.get_by_label(header::SOURCES).click();
    h.run_steps(2);
    let video = dir.0.join("clip.mp4");
    std::fs::write(&video, b"x").unwrap();
    h.state_mut().picker.as_mut().unwrap().path = video.display().to_string();
    h.run_steps(2);
    h.get_by_label(OPEN).click();
    h.run_steps(2);
    assert!(!h.state().picking(), "{:?}", h.state());
    // The new source runs, in the studio file that was open.
    assert_eq!(h.state().title(), "Auto Camera · clip");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with(COMMENT), "{text}");
    assert!(text.contains("clip.mp4"), "{text}");
    assert!(!dir.0.join("default.toml").exists());
    let snap = operated(&mut h);
    assert_eq!(snap.sources.len(), 1);
    assert_eq!(app(&mut h).console_mut().output_form().rtmp_url, TYPED);
    h.state_mut().shutdown();
}

#[test]
fn a_change_that_does_not_load_or_start_leaves_everything_as_it_was() {
    let dir = Folder::new("shell-failed-apply");
    let (mut h, path) = hall(&dir.0);
    operate(&mut h);
    let before = std::fs::read_to_string(&path).unwrap();
    let ctx = h.ctx.clone();
    let now = setup::current_settings(&before, &dir.0);

    // Settings that do not fit the studio are refused before anything
    // stops: a test pattern has no video sound.
    let wanted = setup::Settings {
        sound: Sound::Video,
        ..now.clone()
    };
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(why.contains("no video file"), "{why}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    operated(&mut h);

    // A detector whose program is not installed loads as a config but does
    // not start: the file is put back and the studio runs again as it was.
    let wanted = setup::Settings {
        detector: Detector::Sam,
        ..now
    };
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(why.starts_with("the studio did not start"), "{why}");
    assert!(why.ends_with("the studio runs as it was."), "{why}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    assert!(h.state().running());
    h.run_steps(2);
    operated(&mut h);
    assert_eq!(app(&mut h).console_mut().output_form().rtmp_url, TYPED);
    h.state_mut().shutdown();
}

#[test]
fn a_studio_that_stopped_restarts_on_a_change_and_says_what_it_lost() {
    let dir = Folder::new("shell-stopped");
    let (mut h, path) = hall(&dir.0);
    operate(&mut h);
    operated(&mut h);
    // The engine stops behind the window, as after a failure it cannot
    // recover from: it no longer answers, so its show cannot be asked for.
    h.state_mut().shutdown();
    let before = std::fs::read_to_string(&path).unwrap();
    let mut wanted = setup::current_settings(&before, &dir.0);
    wanted.output.fps = 25;
    let ctx = h.ctx.clone();
    h.state_mut().open(&Change::Settings(wanted), &ctx).unwrap();
    h.run_steps(2);
    // The change is applied and a new engine runs, on the file's own
    // prompts; the window says what was not kept, and still has what was
    // typed, which no engine held.
    let handle = app(&mut h).handle();
    let snap = handle
        .wait_until(Duration::from_secs(10), |s| s.running)
        .expect("the new engine runs");
    let names: Vec<&str> = snap.queries.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["Speaker"]);
    assert_eq!(snap.director.mode, DirectorMode::Suggest);
    h.get_by_label_contains(restart::NOT_CARRIED);
    assert_eq!(app(&mut h).console_mut().output_form().rtmp_url, TYPED);
    assert!(std::fs::read_to_string(&path).unwrap().contains("fps = 25"));
    h.state_mut().shutdown();
}

#[test]
fn a_failed_apply_stays_in_the_form_with_the_reason() {
    let dir = Folder::new("shell-form-error");
    let (mut h, path) = hall(&dir.0);
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = 25;
    // The file is spoilt behind the form's back.
    let spoilt = "this is = = not a studio\n";
    std::fs::write(&path, spoilt).unwrap();
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    // The form grows by the reason's line and is centred again: let it
    // settle before the next click.
    h.run_steps(4);
    assert!(h.state().settings.is_some(), "the form stays open");
    h.get_by_label_contains("not valid TOML");
    h.get_by_label(settings::CANCEL);
    assert!(h.state().running(), "the studio behind it runs on");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), spoilt);
    h.get_by_label(settings::CANCEL).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none());
    h.state_mut().shutdown();
}

#[test]
fn the_demo_and_a_json_studio_are_not_changed_from_the_window() {
    let dir = Folder::new("shell-locked");
    let path = studio_file(&dir.0);
    let loaded = StudioConfig::load_with_warnings(&path).unwrap();
    let file =
        |loaded: &LoadedConfig, demo| Opened::new(loaded.clone(), Err("-".into()), demo).file;
    assert_eq!(file(&loaded, false), Ok(path.clone()));
    assert_eq!(file(&loaded, true), Err(DEMO_LOCKED.into()));
    let json = LoadedConfig {
        studio: dir.0.join("hall.json"),
        ..loaded
    };
    assert_eq!(file(&json, false), Err(JSON_LOCKED.into()));

    let demo = Setup {
        launch: Launch {
            config: path.clone(),
            demo: true,
            plain: false,
        },
        ..setup(&dir.0)
    };
    let shell = Shell::new(opened(&path, true), demo, QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    for button in [header::SOURCES, header::SETTINGS] {
        assert!(h.get_by_label(button).accesskit_node().is_disabled());
    }
    assert!(h.state_mut().new_picker(false).is_none());
    assert_eq!(
        h.state_mut().new_settings().unwrap_err(),
        DEMO_LOCKED.to_owned()
    );
    h.state_mut().shutdown();
}
