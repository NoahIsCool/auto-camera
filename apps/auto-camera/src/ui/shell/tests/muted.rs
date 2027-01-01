//! A muted program stays muted across a restart of the engine: a change
//! applied in Settings, and a change that did not start, after which the
//! old studio runs again. The mute is the operator's, and a restart that
//! dropped it would put a microphone back on the stream that they had
//! taken off it.

use super::*;
use ac_engine::AudioInputEntry;
use ac_sources::AudioInputConfig;
use ac_sources::{WavEncoding, write_fake_wav};

/// A window on a studio whose program sound is a looping sound file
/// written into `dir`, with the studio file's path.
fn hall_with_sound(dir: &Path) -> (Harness<'static, Shell>, PathBuf) {
    let path = studio_file(dir);
    let wav = dir.join("board.wav");
    write_fake_wav(&wav, 48_000, 2, 4800, WavEncoding::Pcm16, false).unwrap();
    let mut config = StudioConfig::load_with_warnings(&path).unwrap().config;
    config.audio_inputs.push(AudioInputEntry {
        id: "board".into(),
        name: Some("Board".into()),
        channels: None,
        channel_count: None,
        input: AudioInputConfig::File {
            path: wav,
            loop_playback: true,
        },
    });
    config.output.audio_source = Some("board".into());
    let text = format!("{COMMENT}{}", toml::to_string(&config).unwrap());
    std::fs::write(&path, text).unwrap();
    let shell = Shell::new(opened(&path, false), named(dir, &path), QuitSignal::new());
    let mut h = harness(shell);
    h.run_steps(2);
    (h, path)
}

/// Waits until the running studio's snapshot shows its program sound
/// `muted`; panics when it never does.
fn shows(h: &mut Harness<'_, Shell>, muted: bool) {
    let handle = app(h).handle();
    let seen = handle.wait_until(Duration::from_secs(10), |s| {
        s.output.has_sound && s.output.muted == muted
    });
    assert!(seen.is_some(), "{:?}", handle.snapshot().output);
    h.run_steps(2);
}

/// Applies a frame rate of `fps` in the Settings panel.
pub(super) fn apply_fps(h: &mut Harness<'_, Shell>, fps: u32) {
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(2);
    h.state_mut().settings.as_mut().unwrap().output.fps = fps;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().settings.is_none(), "{:?}", h.state());
    assert!(h.state().running());
}

#[test]
fn a_muted_program_is_still_muted_after_settings_are_applied() {
    use crate::ui::sound::{MUTE, MUTED_KEY};
    let dir = Folder::new("shell-muted");
    let (mut h, _path) = hall_with_sound(&dir.0);
    shows(&mut h, false);
    // Not muted, a restart leaves it so.
    apply_fps(&mut h, 25);
    shows(&mut h, false);
    h.get_by_label(MUTE);
    // Muted by the header's button, as the operator does it.
    h.get_by_label(MUTE).click();
    h.run_steps(2);
    shows(&mut h, true);
    let before = app(&mut h).handle();
    apply_fps(&mut h, 30);
    // Another engine, and it is muted once it has run its first tick
    // (the command is the first thing it is sent).
    assert!(!before.snapshot().running, "the old engine was stopped");
    shows(&mut h, true);
    h.get_by_label(MUTED_KEY);
    assert!(h.query_by_label(MUTE).is_none());
    // Taken back, the next restart leaves it off again.
    h.get_by_label(MUTED_KEY).click();
    h.run_steps(2);
    shows(&mut h, false);
    apply_fps(&mut h, 25);
    shows(&mut h, false);
    h.state_mut().shutdown();
}

#[test]
fn a_change_that_does_not_start_leaves_the_old_studio_muted_as_it_was() {
    let dir = Folder::new("shell-muted-failed");
    let (mut h, path) = hall_with_sound(&dir.0);
    let old = app(&mut h).handle();
    old.send(EngineCommand::MuteProgram { muted: true })
        .unwrap();
    shows(&mut h, true);
    let before = std::fs::read_to_string(&path).unwrap();
    let ctx = h.ctx.clone();
    // A detector whose program is not installed loads as a config but
    // does not start: the old studio is started again.
    let wanted = setup::Settings {
        detector: Detector::Sam,
        ..setup::current_settings(&before, &dir.0)
    };
    let why = h
        .state_mut()
        .open(&Change::Settings(wanted), &ctx)
        .unwrap_err();
    assert!(why.ends_with("the studio runs as it was."), "{why}");
    assert!(!old.snapshot().running, "the old engine was stopped");
    assert!(h.state().running());
    shows(&mut h, true);
    h.state_mut().shutdown();
}

#[test]
fn a_studio_left_without_program_sound_has_nothing_muted() {
    let dir = Folder::new("shell-muted-no-sound");
    let (mut h, path) = hall_with_sound(&dir.0);
    app(&mut h)
        .handle()
        .send(EngineCommand::MuteProgram { muted: true })
        .unwrap();
    shows(&mut h, true);
    assert!(app(&mut h).muted());
    // Settings take the program's sound away.
    let before = std::fs::read_to_string(&path).unwrap();
    let ctx = h.ctx.clone();
    let wanted = setup::Settings {
        sound: Sound::Silent,
        ..setup::current_settings(&before, &dir.0)
    };
    h.state_mut().open(&Change::Settings(wanted), &ctx).unwrap();
    h.run_steps(2);
    let handle = app(&mut h).handle();
    let snap = handle
        .wait_until(Duration::from_secs(10), |s| s.tick > 3)
        .expect("the new engine ticks");
    assert!(!snap.output.has_sound);
    assert!(!snap.output.muted, "nothing was carried to mute");
    assert!(!app(&mut h).muted());
    h.state_mut().shutdown();
}
