//! Window tests: the whole console, headless, driven like an operator would
//! (keys, clicks, drags) through egui's test harness, with widgets found in
//! the AccessKit tree. No renderer, GPU or display is involved, and the
//! snapshots come from a real engine core ([`crate::ui::fixtures`]), so
//! these run anywhere `cargo test` does. Here each test sets the snapshot
//! the window draws and checks the commands it sends; [`switching`] sends
//! them to a live core instead, to see what goes on air, [`marking`]
//! checks what the console asks of the form that marks areas to ignore,
//! and [`side_panel`] where the side panel's parts stand.

mod alarms;
mod in_sight;
mod marking;
mod operator;
mod places;
mod settle;
mod side_panel;
mod studio;
mod switching;

use super::*;
use crate::ui::close_guard::KEEP_RUNNING;
use crate::ui::fixtures::{self, nine_tiles, snapshot};
use crate::ui::multiview::tile_name;
use ac_director::DirectorMode;
use ac_engine::OutputState;
use ac_switcher::{SwitchError, TransitionKind};
use eframe::egui::accesskit::Role;
use eframe::egui::{
    Event, Key, Modifiers, PointerButton, ViewportCommand, ViewportEvent, ViewportId, pos2, vec2,
};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

/// The number keys, in tile order.
const DIGITS: [Key; 9] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

/// The window under test: a console, the snapshot it draws, and what it
/// sent.
struct Window {
    /// The console.
    console: Console,
    /// The snapshot drawn every frame.
    snap: EngineSnapshot,
    /// A termination signal came.
    quitting: bool,
    /// Every command the console returned, in order.
    sent: Vec<EngineCommand>,
}

/// A window the size of the app's default, drawing `snap`.
fn window(snap: EngineSnapshot) -> Harness<'static, Window> {
    let state = Window {
        console: Console::new(&fixtures::config(), &snap),
        snap,
        quitting: false,
        sent: Vec::new(),
    };
    Harness::builder()
        .with_size(vec2(1440.0, 900.0))
        .build_ui_state(
            |ui, w: &mut Window| {
                let sent = w.console.frame(ui, &w.snap, Vec::new(), w.quitting);
                w.sent.extend(sent);
            },
            state,
        )
}

/// Takes the commands sent so far.
fn sent(h: &mut Harness<'_, Window>) -> Vec<EngineCommand> {
    std::mem::take(&mut h.state_mut().sent)
}

/// Presses `key` and runs until the window settles.
fn press<S>(h: &mut Harness<'_, S>, key: Key) {
    h.key_press(key);
    h.run();
}

/// Double-clicks the centre of the node labelled `label` the way a mouse
/// does, two clicks 50 ms apart with each press and release on a frame of
/// its own, and runs until the window settles. (The harness's own clicks
/// are a step, 250 ms, apart: too slow for egui to count two as a double
/// click.)
fn double_click<S>(h: &mut Harness<'_, S>, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.input_mut().events.push(Event::PointerMoved(at));
    h.step();
    let start = h.ctx.input(|i| i.time);
    for (i, pressed) in [true, false, true, false].into_iter().enumerate() {
        h.input_mut().time = Some(start + 0.05 * (i + 1) as f64);
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    // Back to the harness's own clock, which goes on from here.
    h.input_mut().time = None;
    h.run();
}

/// Requests a close on the next frame, as the window's close button does.
fn request_close(h: &mut Harness<'_, Window>) {
    h.input_mut()
        .viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .events
        .push(ViewportEvent::Close);
}

/// The viewport commands of the last frame.
fn viewport_commands(h: &Harness<'_, Window>) -> Vec<ViewportCommand> {
    h.output().viewport_output[&ViewportId::ROOT]
        .commands
        .clone()
}

/// True when the shortcuts are paused, as the status bar says.
fn paused<S>(h: &Harness<'_, S>) -> bool {
    h.query_by_label(keys::PAUSED).is_some()
}

/// The text field on the row of the label `label`, as the forms of the
/// side panel lay their fields out.
fn field<'h, S>(h: &'h Harness<'_, S>, label: &str) -> egui_kittest::Node<'h> {
    let row = h.get_by_label(label).rect();
    h.get_all_by_role(Role::TextInput)
        .find(|field| field.rect().y_range().contains(row.center().y))
        .unwrap_or_else(|| panic!("no field beside {label}"))
}

/// [`snapshot`] with the output running.
fn on_air() -> EngineSnapshot {
    let mut snap = snapshot();
    snap.output.state = OutputState::Running;
    snap.output.record_path = Some("show.mp4".into());
    snap
}

#[test]
fn keys_1_to_9_stage_the_matching_tiles() {
    let snap = nine_tiles();
    let ids: Vec<ShotId> = snap.shots.iter().map(|s| s.id.clone()).collect();
    assert_eq!(ids.len(), 9);
    let mut h = window(snap.clone());
    // Every tile is in the accessibility tree under its name.
    for (i, shot) in snap.shots.iter().enumerate() {
        let name = tile_name(i, shot);
        let tile = h.get_by_label(&name);
        assert_eq!(tile.accesskit_node().role(), Role::Button);
    }
    for (key, id) in DIGITS.into_iter().zip(&ids) {
        press(&mut h, key);
        assert_eq!(
            sent(&mut h),
            [EngineCommand::SetPreview { shot: id.clone() }],
            "{key:?}"
        );
    }
    // Unbound keys and system combinations stage nothing.
    press(&mut h, Key::Num0);
    press(&mut h, Key::A);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Num2);
    h.key_press_modifiers(Modifiers::ALT, Key::Num3);
    h.run();
    assert_eq!(sent(&mut h), []);
    // A held key stages once: egui marks the presses after the first as
    // repeats.
    h.key_down(Key::Num4);
    h.key_down(Key::Num4);
    h.key_down(Key::Num4);
    h.key_up(Key::Num4);
    h.run();
    assert_eq!(
        sent(&mut h),
        [EngineCommand::SetPreview {
            shot: ids[3].clone()
        }]
    );
    assert!(!paused(&h));
}

#[test]
fn a_click_on_a_tile_stages_it() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    h.get_by_label(&tile_name(4, &snap.shots[4])).click();
    h.run();
    assert_eq!(
        sent(&mut h),
        [EngineCommand::SetPreview {
            shot: snap.shots[4].id.clone()
        }]
    );
}

#[test]
fn a_double_click_on_a_tile_cuts_it_now() {
    let snap = nine_tiles();
    let mut h = window(snap.clone());
    let shot = snap.shots[6].id.clone();
    double_click(&mut h, &tile_name(6, &snap.shots[6]));
    // The first click stages it, as egui reports it as a click too; the
    // second is one Cut now that names the shot, so nothing the engine
    // does between the two can make it cut something else.
    assert_eq!(
        sent(&mut h),
        [
            EngineCommand::SetPreview { shot: shot.clone() },
            EngineCommand::CutTo { shot }
        ]
    );
    // Two single clicks (a step apart) are two stagings, never a cut.
    let other = snap.shots[2].id.clone();
    let name = tile_name(2, &snap.shots[2]);
    h.get_by_label(&name).click();
    h.run();
    h.get_by_label(&name).click();
    h.run();
    let staged = EngineCommand::SetPreview { shot: other };
    assert_eq!(sent(&mut h), [staged.clone(), staged]);
}

/// The status bar's text for a take of `shot` the switcher dropped because
/// the shot was no longer available.
fn dropped_text(shot: &ShotId) -> String {
    format!("queued take: switcher: shot {shot:?} is not available")
}

#[test]
fn a_finish_that_had_to_stop_ffmpeg_is_said_on_the_output_card() {
    let note = "The recording is complete. ffmpeg did not finish within 8 s and was killed.";
    let mut snap = snapshot();
    snap.output.state = OutputState::Finished;
    let mut h = window(snap.clone());
    h.run();
    assert!(h.query_by_label(note).is_none());
    // The engine's words, whole, as text of their own under the state.
    snap.output.finish_note = Some(note.into());
    h.state_mut().snap = snap;
    h.run();
    assert_eq!(h.get_by_label(note).accesskit_node().role(), Role::Label);
    assert_eq!(sent(&mut h), []);
}

#[test]
fn the_files_of_a_show_that_was_started_again_are_listed_on_the_output_card() {
    use ac_engine::{PartEnd, RecordingPart};
    use ac_output::RecordingEnd;
    let part = |name: &str, end| RecordingPart {
        path: std::path::Path::new("/Volumes/Shows").join(name),
        end,
        lost: None,
    };
    let cut =
        "show.mp4: stops where the output stopped unexpectedly: its last moments may be missing";
    let heading = "Recorded in 2 files, with a gap between them:";
    let mut snap = snapshot();
    snap.output.state = OutputState::Running;
    // One file that is being written: the card says so already.
    snap.output.recordings = [part("show.mp4", PartEnd::Open)].into();
    let mut h = window(snap.clone());
    h.run();
    assert!(h.query_by_label("show.mp4: being written").is_none());
    // The output stopped by itself and runs again, in the next file.
    snap.output.recordings = [
        part("show.mp4", PartEnd::Interrupted(Some(RecordingEnd::Cut))),
        part("show-2.mp4", PartEnd::Open),
    ]
    .into();
    h.state_mut().snap = snap.clone();
    h.run();
    for line in [heading, cut, "show-2.mp4: being written"] {
        assert_eq!(h.get_by_label(line).accesskit_node().role(), Role::Label);
    }
    // The list stays after the Stop, with how the last file ended.
    snap.output.state = OutputState::Finished;
    snap.output.recordings = [
        part("show.mp4", PartEnd::Interrupted(Some(RecordingEnd::Cut))),
        part("show-2.mp4", PartEnd::Stopped(Some(RecordingEnd::Complete))),
    ]
    .into();
    h.state_mut().snap = snap;
    h.run();
    h.get_by_label(cut);
    h.get_by_label("show-2.mp4: complete");
    assert_eq!(sent(&mut h), []);
}

#[test]
fn a_dropped_take_raises_one_notice_until_it_expires() {
    let mut h = window(snapshot());
    let wide = h.state().snap.shots[0].id.clone();
    let text = dropped_text(&wide);
    assert!(h.query_by_label(&text).is_none());
    // The switcher dropped a queued take: the window says why, as it
    // would for a refused command, without any command of its own.
    h.state_mut().snap.switcher.dropped_takes = 1;
    h.state_mut().snap.switcher.last_dropped = Some(SwitchError::Unavailable(wide));
    h.run();
    assert_eq!(h.get_by_label(&text).accesskit_node().role(), Role::Label);
    assert_eq!(sent(&mut h), []);
    // It stays for NOTICE_FOR (egui's clock: a step is 250 ms), then goes,
    // and the same count does not raise it again.
    let steps = (crate::ui::notices::NOTICE_FOR.as_secs_f64() / 0.25) as usize;
    h.run_steps(steps - 2);
    h.get_by_label(&text);
    h.run_steps(4);
    assert!(h.query_by_label(&text).is_none());
    // The next drop raises it again.
    h.state_mut().snap.switcher.dropped_takes = 2;
    h.run();
    h.get_by_label(&text);
}

#[test]
fn drops_counted_before_the_window_opened_raise_no_notice() {
    let mut snap = snapshot();
    let wide = snap.shots[0].id.clone();
    snap.switcher.dropped_takes = 3;
    snap.switcher.last_dropped = Some(SwitchError::Unavailable(wide.clone()));
    let mut h = window(snap);
    h.run();
    assert!(h.query_by_label(&dropped_text(&wide)).is_none());
}

#[test]
fn space_cuts_and_enter_runs_the_transition() {
    let mut h = window(snapshot());
    // Both carry the preview the window shows: none here.
    press(&mut h, Key::Space);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: None }]);
    press(&mut h, Key::Enter);
    assert_eq!(sent(&mut h), [EngineCommand::Auto { preview: None }]);
    // The shortcut is the press: Shift does not change it, Ctrl takes it.
    h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    h.run();
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: None }]);
    h.key_press_modifiers(Modifiers::CTRL, Key::Enter);
    h.run();
    assert_eq!(sent(&mut h), []);
}

#[test]
fn a_focused_drag_value_pauses_space_and_enter() {
    let mut h = window(snapshot());
    assert!(!paused(&h));
    let kind = h.state().console.switch.transition.kind;
    assert_ne!(kind, TransitionKind::Cut, "the duration field is enabled");
    h.get_by_role(Role::SpinButton).focus();
    h.run();
    assert!(paused(&h), "the status bar says the shortcuts are paused");
    let status = h.get_by_label(keys::PAUSED);
    assert_eq!(status.accesskit_node().role(), Role::Label);
    press(&mut h, Key::Space);
    // Enter ends the edit; it is not also a take.
    press(&mut h, Key::Enter);
    let taken = sent(&mut h);
    assert!(
        !taken
            .iter()
            .any(|c| matches!(c, EngineCommand::Cut { .. } | EngineCommand::Auto { .. })),
        "{taken:?}"
    );
    // The edit is over, so the shortcuts are back.
    assert!(!paused(&h));
    press(&mut h, Key::Space);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: None }]);
}

#[test]
fn a_focused_text_field_pauses_every_shortcut_until_escape() {
    // The recording's field at the foot of the side panel, and the name
    // of a new query once its form is unfolded.
    for label in ["Record", "Name"] {
        let mut h = window(nine_tiles());
        if label == "Name" {
            h.get_by_label(crate::ui::panels::ADD).click();
            h.run();
        }
        // The field gets the keys, each as a press and as text, the way
        // a keyboard sends them.
        field(&h, label).focus();
        h.run();
        assert!(paused(&h), "{label}");
        for (key, text) in [(Key::Num1, "1"), (Key::Space, " "), (Key::Num9, "9")] {
            h.key_press(key);
            h.event(egui::Event::Text(text.into()));
            h.run();
        }
        let console = &h.state().console;
        let typed = [&console.output_form.record_path, &console.query_form.name];
        assert_eq!(typed[usize::from(label == "Name")], "1 9", "{label}");
        // Enter ends the edit, and is not also a take.
        press(&mut h, Key::Enter);
        assert_eq!(sent(&mut h), [], "{label}");
        assert!(!paused(&h), "{label}");
        // Back in the field, Escape gives the keyboard back.
        field(&h, label).focus();
        h.run();
        assert!(paused(&h), "{label}");
        press(&mut h, Key::Escape);
        assert!(!paused(&h), "{label}");
        assert!(!field(&h, label).is_focused(), "{label}");
        press(&mut h, Key::Num2);
        let second = h.state().snap.shots[1].id.clone();
        assert_eq!(sent(&mut h), [EngineCommand::SetPreview { shot: second }]);
    }
}

#[test]
fn escape_drops_the_focus_of_any_widget() {
    let mut h = window(snapshot());
    // Tab focuses a widget that does not edit text, a button: Space then
    // presses that button, not the switcher's Cut.
    press(&mut h, Key::Tab);
    assert!(h.ctx.memory(|m| m.focused()).is_some());
    assert!(paused(&h));
    press(&mut h, Key::Space);
    let taken = sent(&mut h);
    assert!(
        !taken.iter().any(|c| matches!(c, EngineCommand::Cut { .. })),
        "{taken:?}"
    );
    press(&mut h, Key::Escape);
    assert!(h.ctx.memory(|m| m.focused()).is_none());
    assert!(!paused(&h));
    press(&mut h, Key::Space);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: None }]);
    // egui alone keeps the focus on Escape with a modifier; the console
    // drops it all the same.
    h.get_all_by_role(Role::TextInput).next().unwrap().focus();
    h.run();
    assert!(paused(&h));
    h.key_press_modifiers(Modifiers::SHIFT, Key::Escape);
    h.run();
    assert!(!paused(&h));
}

#[test]
fn cut_and_auto_buttons_take_when_a_shot_is_staged() {
    // Nothing staged: the buttons are disabled.
    let mut h = window(snapshot());
    assert!(h.get_by_label("CUT").accesskit_node().is_disabled());
    h.get_by_label("CUT").click();
    h.run();
    assert_eq!(sent(&mut h), []);
    let mut snap = snapshot();
    let staged = Some(snap.shots[0].id.clone());
    snap.switcher.preview = staged.clone();
    let mut h = window(snap);
    h.get_by_label("CUT").click();
    h.run();
    assert_eq!(
        sent(&mut h),
        [EngineCommand::Cut {
            preview: staged.clone()
        }]
    );
    h.get_by_label("AUTO").click();
    h.run();
    assert_eq!(sent(&mut h), [EngineCommand::Auto { preview: staged }]);
    // Clicking leaves no widget holding the keyboard.
    assert!(!paused(&h));
}

#[test]
fn a_staged_shot_stays_seen_until_a_snapshot_shows_what_came_of_it() {
    let snap = nine_tiles();
    assert_eq!(snap.switcher.preview, None);
    let tile = |i: usize| Some(snap.shots[i].id.clone());
    let shown = |h: &Harness<'_, Window>| h.state().console.shown.clone();
    let mut h = window(snap.clone());
    // The snapshot never shows the shot key 2 staged: every frame draws one
    // from before the staging, so the shot stays the preview seen.
    press(&mut h, Key::Num2);
    let _ = sent(&mut h);
    h.run_steps(3);
    assert_eq!(shown(&h), tile(1));
    // The engine has answered, but the snapshots drawn are not that late.
    let tick = snap.tick;
    h.state_mut().console.answered(tick + 1);
    h.run_steps(3);
    assert_eq!(shown(&h), tile(1));
    // One that late shows what came of the staging: an empty preview here
    // (the engine refused it, say), and that is what Space now takes.
    h.state_mut().snap.tick = tick + 1;
    h.step();
    assert_eq!(shown(&h), None);
    press(&mut h, Key::Space);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: None }]);
    // An answer from before a staging does not count for it...
    h.state_mut().console.answered(tick + 2);
    press(&mut h, Key::Num3);
    let _ = sent(&mut h);
    h.state_mut().snap.tick = tick + 5;
    h.run_steps(2);
    assert_eq!(shown(&h), tile(2));
    // ...and a snapshot showing the shot on preview ends it at once: the
    // window follows the snapshots from there.
    h.state_mut().snap.switcher.preview = tile(2);
    h.step();
    h.state_mut().snap.switcher.preview = tile(3);
    h.step();
    assert_eq!(shown(&h), tile(3));
    press(&mut h, Key::Enter);
    assert_eq!(sent(&mut h), [EngineCommand::Auto { preview: tile(3) }]);
}

#[test]
fn accept_and_skip_name_the_suggestion_the_window_showed() {
    let mut snap = nine_tiles();
    let (first, second) = (snap.shots[1].id.clone(), snap.shots[2].id.clone());
    snap.director.mode = DirectorMode::Suggest;
    snap.director.suggestion = Some(first.clone());
    let mut h = window(snap);
    h.get_by_label("Accept").click();
    h.run();
    assert_eq!(
        sent(&mut h),
        [EngineCommand::AcceptSuggestion {
            shot: first.clone()
        }]
    );
    // The suggestion changes on the frame that handles a click (the
    // button's release), which was made looking at the frame before: the
    // click names the shot that frame showed (an Accept of it the engine
    // refuses).
    let at = h.get_by_label("Skip").rect().center();
    h.input_mut().events.push(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        if !pressed {
            h.state_mut().snap.director.suggestion = Some(second.clone());
        }
        h.input_mut().events.push(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    assert_eq!(sent(&mut h), [EngineCommand::Skip { shot: first }]);
    h.run();
    h.get_by_label("Accept").click();
    h.run();
    assert_eq!(
        sent(&mut h),
        [EngineCommand::AcceptSuggestion { shot: second }]
    );
}

/// The T-bar positions in `commands`.
fn tbar_positions(commands: &[EngineCommand]) -> Vec<f64> {
    commands
        .iter()
        .filter_map(|c| match c {
            EngineCommand::SetTBar { position } => Some(*position),
            _ => None,
        })
        .collect()
}

#[test]
fn dragging_the_tbar_sends_its_positions() {
    let mut h = window(snapshot());
    let rail = h.get_by_role(Role::Slider).rect();
    assert!(rail.height() > rail.width(), "vertical: {rail:?}");
    // From the rest end (bottom) halfway up.
    h.drag_at(pos2(rail.center().x, rail.bottom() - 1.0));
    h.hover_at(pos2(rail.center().x, rail.center().y + 10.0));
    h.hover_at(rail.center());
    h.drop_at(rail.center());
    h.run();
    let positions = tbar_positions(&sent(&mut h));
    let last = *positions.last().expect("positions were sent");
    assert!((last - 0.5).abs() < 0.1, "{positions:?}");
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "{positions:?}");
    assert_eq!(h.state().console.switch.tbar, last, "the lever stays put");
    // On to the far end, which completes the transition.
    h.drag_at(rail.center());
    h.hover_at(pos2(rail.center().x, rail.top()));
    h.drop_at(pos2(rail.center().x, rail.top()));
    h.run();
    assert_eq!(tbar_positions(&sent(&mut h)).last(), Some(&1.0));
}

#[test]
fn director_mode_buttons_switch_the_mode() {
    let snap = snapshot();
    assert_eq!(snap.director.mode, DirectorMode::Suggest);
    let mut h = window(snap);
    // The snapshot keeps saying Suggest: the console asks, the engine
    // decides, so only the other modes are asked for.
    for (label, mode) in [
        ("Off", Some(DirectorMode::Off)),
        ("Suggest", None),
        ("Auto", Some(DirectorMode::Auto)),
    ] {
        h.get_by_role_and_label(Role::Button, label).click();
        h.run();
        let expected: Vec<EngineCommand> = mode
            .map(|mode| EngineCommand::SetDirectorMode { mode })
            .into_iter()
            .collect();
        assert_eq!(sent(&mut h), expected, "{label}");
    }
}

#[test]
fn a_close_request_during_output_asks_first() {
    let mut h = window(on_air());
    request_close(&mut h);
    h.step();
    assert!(viewport_commands(&h).contains(&ViewportCommand::CancelClose));
    h.run();
    h.get_by_label(Question::Close.title());
    // While asking, Enter answers nothing and takes nothing.
    press(&mut h, Key::Enter);
    press(&mut h, Key::Space);
    assert_eq!(sent(&mut h), []);
    h.get_by_label(Question::Close.title());
    // Keep running: the dialog goes, the window stays.
    h.get_by_label(KEEP_RUNNING).click();
    h.step();
    assert!(!viewport_commands(&h).contains(&ViewportCommand::Close));
    h.run();
    assert!(h.query_by_label(Question::Close.title()).is_none());
    // Escape cancels too.
    request_close(&mut h);
    h.step();
    h.run();
    press(&mut h, Key::Escape);
    assert!(h.query_by_label(Question::Close.title()).is_none());
    // Confirmed, the window closes, and its own close request goes through.
    request_close(&mut h);
    h.step();
    h.run();
    h.get_by_label(Question::Close.confirm()).click();
    h.step();
    assert!(viewport_commands(&h).contains(&ViewportCommand::Close));
    request_close(&mut h);
    h.step();
    assert!(!viewport_commands(&h).contains(&ViewportCommand::CancelClose));
    assert_eq!(sent(&mut h), [], "closing sends no command itself");
}

#[test]
fn the_close_question_goes_when_the_output_ends_first() {
    let mut failed = on_air();
    failed.output.state = OutputState::Failed("rtmp gone".into());
    let mut finished = on_air();
    finished.output.state = OutputState::Finished;
    let mut dead = on_air();
    dead.running = false;
    for (end, ended) in [("failed", failed), ("finished", finished), ("dead", dead)] {
        let mut h = window(on_air());
        request_close(&mut h);
        h.step();
        h.run();
        h.get_by_label(Question::Close.title());
        // Nothing is live before the operator answers: the dialog would
        // say something untrue, so it goes, and the window stays open.
        h.state_mut().snap = ended;
        h.step();
        assert!(
            !viewport_commands(&h).contains(&ViewportCommand::Close),
            "{end}"
        );
        h.run();
        assert!(h.query_by_label(Question::Close.title()).is_none(), "{end}");
        assert!(!paused(&h), "{end}: the shortcuts are back");
        assert_eq!(sent(&mut h), [], "{end}");
        // Closing again acts at once.
        request_close(&mut h);
        h.step();
        assert!(
            !viewport_commands(&h).contains(&ViewportCommand::CancelClose),
            "{end}"
        );
    }
}

#[test]
fn without_live_output_or_after_a_signal_the_window_closes_at_once() {
    let mut h = window(snapshot());
    request_close(&mut h);
    h.step();
    assert!(!viewport_commands(&h).contains(&ViewportCommand::CancelClose));
    h.run();
    assert!(h.query_by_label(Question::Close.title()).is_none());
    // A termination signal closes even a live show without asking.
    let mut h = window(on_air());
    h.state_mut().quitting = true;
    request_close(&mut h);
    h.step();
    assert!(!viewport_commands(&h).contains(&ViewportCommand::CancelClose));
    h.run();
    assert!(h.query_by_label(Question::Close.title()).is_none());
}

#[test]
fn a_close_request_that_no_frame_sees_is_decided_as_a_frame_decides_it() {
    let new = || Console::new(&fixtures::config(), &snapshot());
    // On air: held back, with the question open for the next frame.
    let mut console = new();
    assert_eq!(console.unseen_close(&on_air(), false), Verdict::KeepOpen);
    assert_eq!(console.guard.question(), Some(Question::Close));
    // With nothing on air it goes through, and so it does past the
    // output of an engine that is down, which has nothing left to lose.
    let mut console = new();
    assert_eq!(console.unseen_close(&snapshot(), false), Verdict::Close);
    let mut down = on_air();
    down.running = false;
    assert_eq!(console.unseen_close(&down, false), Verdict::Close);
    assert_eq!(console.guard.question(), None);
    // And after a termination signal, whatever is on air.
    assert_eq!(console.unseen_close(&on_air(), true), Verdict::Close);
    assert_eq!(console.guard.question(), None);
}

#[test]
fn stop_asks_before_stopping_a_live_output() {
    let mut h = window(on_air());
    h.get_by_label("Stop").click();
    h.run();
    h.get_by_label(Question::Stop.title());
    assert_eq!(sent(&mut h), []);
    h.get_by_label(KEEP_RUNNING).click();
    h.run();
    assert!(h.query_by_label(Question::Stop.title()).is_none());
    assert_eq!(sent(&mut h), []);
    h.get_by_label("Stop").click();
    h.run();
    h.get_by_label(Question::Stop.confirm()).click();
    h.run();
    assert_eq!(sent(&mut h), [EngineCommand::StopOutput]);
    assert!(h.query_by_label(Question::Stop.title()).is_none());
    // Asked again, but the output ends on its own: the question goes.
    h.get_by_label("Stop").click();
    h.run();
    h.state_mut().snap.output.state = OutputState::Finished;
    h.run();
    assert!(h.query_by_label(Question::Stop.title()).is_none());
    assert_eq!(sent(&mut h), []);
}

#[test]
fn the_mute_button_is_a_click_and_no_key() {
    use crate::ui::sound::{MUTE, MUTED, MUTED_KEY};
    let mut snap = on_air();
    snap.output.has_sound = true;
    let staged = Some(snap.shots[0].id.clone());
    snap.switcher.preview = staged.clone();
    let mut h = window(snap);
    // It is in the header: in reach without scrolling, whatever the side
    // panel holds.
    let header = h.get_by_label(header::SETTINGS).rect();
    let button = h.get_by_label(MUTE).rect();
    assert!(
        button.top() >= header.top() - 4.0 && button.bottom() <= header.bottom() + 4.0,
        "{button:?} beside {header:?}"
    );
    h.get_by_label(MUTE).click();
    h.run();
    assert_eq!(sent(&mut h), [EngineCommand::MuteProgram { muted: true }]);
    // The click leaves no widget holding the keyboard: Space is still the
    // cut, and does not press the button again.
    assert!(!paused(&h));
    press(&mut h, Key::Space);
    assert_eq!(sent(&mut h), [EngineCommand::Cut { preview: staged }]);
    // No key mutes or brings the sound back, whichever is pressed. (Tab
    // is left for below: it hands the keyboard to a widget, on purpose.)
    for muted in [false, true] {
        h.state_mut().snap.output.muted = muted;
        h.run();
        let lit = h.query_by_label(MUTED_KEY).is_some();
        assert_eq!(lit, muted, "the button shows what the engine says");
        assert_eq!(h.query_by_label(MUTE).is_some(), !muted);
        assert_eq!(h.query_by_label(MUTED).is_some(), muted, "the card too");
        for key in Key::ALL.iter().filter(|k| **k != Key::Tab) {
            press(&mut h, *key);
            let asked = sent(&mut h);
            assert!(
                !asked
                    .iter()
                    .any(|c| matches!(c, EngineCommand::MuteProgram { .. })),
                "{key:?}: {asked:?}"
            );
        }
    }
    // Lit, the same button brings the sound back.
    h.get_by_label(MUTED_KEY).click();
    h.run();
    assert_eq!(sent(&mut h), [EngineCommand::MuteProgram { muted: false }]);
    // Tab hands the keyboard to the first widget that takes it, and Space
    // or Enter then press that widget: never the mute, which the header
    // draws first of all.
    for (muted, key) in [
        (false, Key::Space),
        (false, Key::Enter),
        (true, Key::Space),
        (true, Key::Enter),
    ] {
        let mut snap = on_air();
        snap.output.has_sound = true;
        snap.output.muted = muted;
        let mut h = window(snap);
        let label = if muted { MUTED_KEY } else { MUTE };
        press(&mut h, Key::Tab);
        assert!(paused(&h), "Tab gave the keyboard to a widget");
        assert!(
            !h.get_by_label(label).accesskit_node().is_focused(),
            "the mute has the focus"
        );
        press(&mut h, key);
        let asked = sent(&mut h);
        assert!(
            !asked
                .iter()
                .any(|c| matches!(c, EngineCommand::MuteProgram { .. })),
            "Tab then {key:?}, muted {muted}: {asked:?}"
        );
    }
    // A studio without program sound has no such button.
    let h = window(on_air());
    assert!(h.query_by_label(MUTE).is_none());
    assert!(h.query_by_label(MUTED_KEY).is_none());
}

/// The margin the test harness keeps around the ui it draws. A real window
/// has none: its console reaches the window's edges.
const HARNESS_MARGIN: f32 = 8.0;

/// A harness whose ui is `size` large, as a real window of that size gives
/// the console, on a display of `scale` pixels a point.
fn harness(size: egui::Vec2, scale: f32) -> egui_kittest::HarnessBuilder<Window> {
    Harness::builder()
        .with_size(size + egui::Vec2::splat(2.0 * HARNESS_MARGIN))
        .with_pixels_per_point(scale)
}

/// The state of a [`window`] on `snap`.
fn state(snap: EngineSnapshot) -> Window {
    Window {
        console: Console::new(&fixtures::config(), &snap),
        snap,
        quitting: false,
        sent: Vec::new(),
    }
}

/// [`window`] with the console drawn `size` large, as a real window of that
/// size draws it.
fn sized(snap: EngineSnapshot, size: egui::Vec2) -> Harness<'static, Window> {
    let mut h = harness(size, 1.0).build_ui_state(
        |ui, w: &mut Window| {
            let sent = w.console.frame(ui, &w.snap, Vec::new(), w.quitting);
            w.sent.extend(sent);
        },
        state(snap),
    );
    h.run();
    h
}

/// A window `width` wide that draws the console's header bar and nothing
/// else, by the code the console draws it with and in the console's
/// fonts, on a display of `scale` pixels a point. A frame of it costs a
/// fraction of the whole console's, so a test can draw thousands.
fn bar(snap: EngineSnapshot, width: f32, scale: f32) -> Harness<'static, Window> {
    let mut h = harness(vec2(width, 120.0), scale).build_ui_state(
        |ui, w: &mut Window| {
            theme::ensure(ui.ctx());
            let sent = w.console.header(ui, &w.snap);
            w.sent.extend(sent);
        },
        state(snap),
    );
    h.run();
    h
}

/// Every text and button of the header's row with the room it takes, in
/// points, from the left; a text the tree holds twice (the label and its
/// run) once.
fn header_row(h: &Harness<'_, Window>) -> Vec<(String, egui::Rect)> {
    // The tree gives its rooms in pixels.
    let scale = h.ctx.pixels_per_point();
    let mut row: Vec<(String, egui::Rect)> = h
        .query_all_by(|n| n.label().is_some() || n.value().is_some())
        .map(|n| {
            let node = n.accesskit_node();
            let text = node.label().or(node.value()).unwrap_or_default();
            (text, n.rect() / scale)
        })
        .filter(|(_, rect)| rect.top() < 50.0 && rect.height() < 40.0)
        .collect();
    row.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    // A label and its run are one text at one place, to within the
    // rounding of its width (the run of a name cut short ends in "…").
    row.dedup_by(|b, a| {
        (a.1.left() - b.1.left()).abs() < 1.0 && (a.1.right() - b.1.right()).abs() < 1.0
    });
    row
}

/// Where the header's row begins and ends in a harness whose console is
/// `width` wide: the bar without its frame's margins.
fn header_bounds(width: f32) -> egui::Rangef {
    let margin = bar_frame().total_margin();
    egui::Rangef::new(
        HARNESS_MARGIN + margin.left,
        HARNESS_MARGIN + width - margin.right,
    )
}

/// Checks that nothing in `row` is drawn over what follows it.
fn assert_apart(row: &[(String, egui::Rect)], case: &str) {
    for pair in row.windows(2) {
        assert!(
            pair[0].1.right() <= pair[1].1.left() + 0.01,
            "{case}: {:?} runs into {:?}",
            pair[0],
            pair[1]
        );
    }
}

/// Checks that the header's row of `h`, whose console is `width` wide,
/// holds every one of `wanted`, all of it inside the bar's own room and
/// nothing of it over anything else. Returns the row.
fn assert_header_fits(
    h: &Harness<'_, Window>,
    width: f32,
    wanted: &[&str],
    case: &str,
) -> Vec<(String, egui::Rect)> {
    let row = header_row(h);
    let bounds = header_bounds(width);
    for text in wanted {
        assert!(
            row.iter().any(|(t, _)| t == text),
            "{case}: no {text}: {row:?}"
        );
    }
    for (text, rect) in &row {
        assert!(
            rect.left() >= bounds.min - 0.01 && rect.right() <= bounds.max + 0.01,
            "{case}: {text} at {rect:?} leaves the bar's {bounds:?}"
        );
    }
    assert_apart(&row, case);
    row
}

/// A show that has run for `hours` with everything the header can say at
/// its widest: the program muted, the director suggesting, on air and
/// recording.
fn long_show(hours: u64) -> EngineSnapshot {
    let mut snap = on_air();
    snap.output.has_sound = true;
    snap.output.muted = true;
    snap.output.rtmp_url = Some("rtmp://live.example/app/…".into());
    snap.output.stats = Some(streaming(Some(connected())));
    snap.output.frames_pushed = 30 * 3600 * hours;
    snap.media_time = std::time::Duration::from_secs(3600 * hours);
    snap.director.mode = DirectorMode::Suggest;
    snap
}

/// A stream the ingest takes.
fn connected() -> ac_output::StreamHealth {
    ac_output::StreamHealth {
        state: ac_output::StreamState::Connected,
        stalled: false,
        outages: 0,
        reconnects: 0,
        bitrate_kbps: None,
    }
}

/// An encoder's statistics with the stream's health `stream`.
fn streaming(stream: Option<ac_output::StreamHealth>) -> ac_output::EncoderStats {
    ac_output::EncoderStats {
        stream,
        ..fixtures::encoder_stats()
    }
}

/// One snapshot for everything the header can say: the engine running and
/// stopped, each mode of the director, each state of the output (a failed
/// one that restarts too) with and without a stream and a recording, the
/// recording failed or not, each state of the stream, a studio without
/// program sound, with it and muted, a show just begun and one of 111
/// hours, whose clocks are the longest a week of running shows. Some of
/// them the engine never publishes (a stopped engine beside a live
/// output): the bar is to hold whatever a snapshot can describe.
fn header_states() -> Vec<EngineSnapshot> {
    use ac_output::StreamState;
    let states = [
        (OutputState::Idle, false),
        (OutputState::Starting, false),
        (OutputState::Running, false),
        (OutputState::Stopping, false),
        (OutputState::Finished, false),
        (OutputState::Failed("no such encoder".into()), false),
        (OutputState::Failed("the encoder exited".into()), true),
    ];
    let stalled = ac_output::StreamHealth {
        stalled: true,
        ..connected()
    };
    let in_state = |state| ac_output::StreamHealth {
        state,
        ..connected()
    };
    let streams = [
        None,
        Some(streaming(None)),
        Some(streaming(Some(connected()))),
        Some(streaming(Some(stalled))),
        Some(streaming(Some(in_state(StreamState::Connecting)))),
        Some(streaming(Some(in_state(StreamState::Reconnecting {
            attempt: 3,
        })))),
        Some(streaming(Some(in_state(StreamState::Down)))),
    ];
    let modes = [DirectorMode::Off, DirectorMode::Suggest, DirectorMode::Auto];
    let base = snapshot();
    let mut all = Vec::new();
    for running in [true, false] {
        for mode in modes {
            for (state, restarts) in &states {
                for stats in &streams {
                    for bits in 0..8_u8 {
                        for (has_sound, muted) in [(false, false), (true, false), (true, true)] {
                            for hours in [0, 111] {
                                let mut snap = base.clone();
                                snap.running = running;
                                snap.director.mode = mode;
                                snap.output.state = state.clone();
                                snap.output.restart = restarts.then(|| ac_engine::OutputRestart {
                                    attempt: 1,
                                    error: "the encoder exited".into(),
                                    retry_in: None,
                                });
                                snap.output.stats = stats.clone();
                                snap.output.rtmp_url =
                                    (bits & 1 != 0).then(|| "rtmp://live.example/app/…".into());
                                snap.output.record_path =
                                    (bits & 2 != 0).then(|| "show.mp4".into());
                                snap.output.recording_failed =
                                    (bits & 4 != 0).then(|| "the disk is full".into());
                                snap.output.has_sound = has_sound;
                                snap.output.muted = muted;
                                snap.output.frames_pushed = 30 * 3600 * hours;
                                snap.media_time = std::time::Duration::from_secs(3600 * hours);
                                all.push(snap);
                            }
                        }
                    }
                }
            }
        }
    }
    all
}

/// What the header's row must show for `snap` at `fps`: its buttons, its
/// lamps and the studio's clock.
fn header_texts(snap: &EngineSnapshot, fps: u32) -> Vec<String> {
    use crate::ui::save::SAVE_SHOW;
    use crate::ui::sound::{MUTE, MUTED_KEY};
    let mut texts: Vec<String> = [header::SOURCES, header::SETTINGS, SAVE_SHOW]
        .map(String::from)
        .into();
    if snap.output.has_sound {
        let key = if snap.output.muted { MUTED_KEY } else { MUTE };
        texts.push(key.to_owned());
    }
    texts.extend(header::pills(snap, fps).into_iter().map(|p| p.text));
    texts.push(crate::ui::text::clock(snap.media_time));
    texts
}

/// How far the leftmost control of `row`, Sources, is from where the bar's
/// row begins in a console `width` wide.
fn spare(row: &[(String, egui::Rect)], width: f32) -> f32 {
    let sources = row.iter().find(|(t, _)| t == header::SOURCES);
    sources.map_or(f32::NAN, |(_, r)| r.left()) - header_bounds(width).min
}

#[test]
fn the_header_fits_the_narrowest_window_whatever_it_says() {
    let [width, _] = crate::ui::MIN_SIZE;
    let fps = fixtures::config().output.fps;
    let mut h = bar(snapshot(), width, 1.0);
    let mut seen = std::collections::HashSet::new();
    let mut tight = Vec::new();
    let mut least = f32::INFINITY;
    for snap in header_states() {
        let texts = header_texts(&snap, fps);
        if !seen.insert(texts.clone()) {
            continue;
        }
        h.state_mut().snap = snap.clone();
        h.step();
        let wanted: Vec<&str> = texts.iter().map(String::as_str).collect();
        let row = assert_header_fits(&h, width, &wanted, &texts.join(", "));
        let spare = spare(&row, width);
        least = least.min(spare);
        if spare < 60.0 {
            tight.push(snap);
        }
    }
    // Every lamp the header has was drawn in one case or another, and the
    // widest header leaves little: the minimum is what the header needs,
    // no more.
    assert!(seen.len() > 800, "{} headers", seen.len());
    assert!(least < 20.0, "the widest header leaves {least} points");
    // A glyph's place is rounded to the display's pixels, so a text is
    // not as wide on every display: the tightest fit them all.
    assert!(!tight.is_empty());
    for scale in [1.25, 1.5, 2.0, 3.0] {
        let mut h = bar(snapshot(), width, scale);
        for snap in &tight {
            let texts = header_texts(snap, fps);
            h.state_mut().snap = snap.clone();
            h.step();
            let wanted: Vec<&str> = texts.iter().map(String::as_str).collect();
            let case = format!("at {scale} pixels a point: {}", texts.join(", "));
            assert_header_fits(&h, width, &wanted, &case);
        }
    }
}

/// A studio's name far longer than any header has room for.
fn long_name() -> String {
    "The Sunday morning service in the big hall, cameras one to four ".repeat(4)
}

/// Whether `row` shows the app's name, and the room the studio's name
/// `long` has in it, cut short or not.
fn names_in(row: &[(String, egui::Rect)], long: &str) -> (bool, Option<egui::Rect>) {
    let app = row.iter().any(|(t, _)| t == "Auto Camera");
    let studio = row
        .iter()
        .find(|(t, _)| t.len() > 3 && long.starts_with(t.trim_end_matches('…')))
        .map(|(_, rect)| *rect);
    (app, studio)
}

#[test]
fn the_names_take_what_the_controls_leave_and_never_run_under_them() {
    use crate::ui::save::SAVE_SHOW;
    let buttons = [header::SOURCES, header::SETTINGS, SAVE_SHOW];
    // In the default window both names are there, whole.
    let h = sized(on_air(), vec2(1440.0, 900.0));
    let title = h.state().console.title.clone();
    let row = assert_header_fits(&h, 1440.0, &["Auto Camera", title.as_str()], "default");
    let names: Vec<&str> = row.iter().take(2).map(|(t, _)| t.as_str()).collect();
    assert_eq!(names, ["Auto Camera", title.as_str()], "the names lead");
    // A studio's name longer than the room is cut short, not drawn under
    // the buttons.
    let long = long_name();
    let mut h = sized(on_air(), vec2(1440.0, 900.0));
    h.state_mut().console.title = long.clone();
    h.run();
    let mut wanted = buttons.to_vec();
    wanted.push("Auto Camera");
    let row = assert_header_fits(&h, 1440.0, &wanted, "a long name");
    let (_, name) = names_in(&row, &long);
    let name = name.unwrap_or_else(|| panic!("the studio's name is gone: {row:?}"));
    let sources = h.get_by_label(header::SOURCES).rect();
    assert!(name.right() < sources.left(), "{name:?} under {sources:?}");
    assert!(name.width() > 200.0, "it takes the room there is: {name:?}");
    // In the narrowest window the widest controls leave no room for a
    // name, and none is drawn, cut short or not; every control is.
    let [width, height] = crate::ui::MIN_SIZE;
    let mut stopped = long_show(111);
    stopped.running = false;
    let mut h = sized(stopped, vec2(width, height));
    h.state_mut().console.title = long.clone();
    h.run();
    let row = assert_header_fits(&h, width, &buttons, "narrowest");
    assert_eq!(names_in(&row, &long), (false, None), "{row:?}");
    // A quiet studio in the same window has room for both again.
    let mut h = sized(snapshot(), vec2(width, height));
    h.state_mut().console.title = long.clone();
    h.run();
    let row = assert_header_fits(&h, width, &wanted, "narrowest and quiet");
    assert!(matches!(names_in(&row, &long), (true, Some(_))), "{row:?}");
}

#[test]
fn the_names_give_way_one_at_a_time_as_the_window_narrows() {
    let long = long_name();
    let mut h = bar(long_show(11), 1500.0, 1.0);
    h.state_mut().console.title = long.clone();
    h.run();
    let whole = names_in(&header_row(&h), &long);
    assert!(matches!(whole, (true, Some(_))), "{whole:?}");
    let controls = |row: &[(String, egui::Rect)]| -> Vec<String> {
        let from = row.iter().position(|(t, _)| t == header::SOURCES);
        let from = from.unwrap_or_else(|| panic!("no Sources: {row:?}"));
        row[from..].iter().map(|(t, _)| t.clone()).collect()
    };
    let all = controls(&header_row(&h));
    assert_eq!(all.len(), 9, "{all:?}");
    // From wide to narrower than any window the app opens, a point at a
    // time around where a name goes.
    let (mut app_gone, mut studio_gone) = (None, None);
    let mut width = 1500.0;
    while width >= 700.0 {
        h.set_size(vec2(width, 120.0) + egui::Vec2::splat(2.0 * HARNESS_MARGIN));
        h.step();
        let row = header_row(&h);
        let case = format!("{width} wide");
        // Nothing is ever drawn over anything else, and no control is
        // left out or moved, whatever becomes of the names.
        assert_apart(&row, &case);
        assert_eq!(controls(&row), all, "{case}");
        let (app, studio) = names_in(&row, &long);
        // The names are inside the bar, and no nearer to the buttons than
        // the buttons are to one another.
        let bounds = header_bounds(width);
        let sources = row.iter().position(|(t, _)| t == header::SOURCES);
        let sources = sources.expect("checked above");
        if let (Some((_, first)), Some((_, last))) = (row.first(), row[..sources].last()) {
            assert!(first.left() >= bounds.min, "{case}: {row:?}");
            let gap = row[sources].1.left() - last.right();
            assert!(gap >= 8.0, "{case}: {gap} points to the buttons: {row:?}");
        }
        // The studio's name goes first and for good; while it shows, it
        // shows enough to be read, and the app's name is there too.
        match studio {
            Some(room) => {
                assert!(studio_gone.is_none() && app, "{case}: {row:?}");
                assert!(room.width() >= 40.0, "{case}: a name in {room:?}");
            }
            None => studio_gone = studio_gone.or(Some(width)),
        }
        // The app's name is whole or not there, and goes for good.
        if app {
            assert!(app_gone.is_none(), "{case}: {row:?}");
            let name = row.iter().find(|(t, _)| t == "Auto Camera");
            let name = name.map(|(_, r)| r.width()).unwrap_or_default();
            assert!(name > 90.0, "{case}: the app's name in {name} points");
        } else {
            app_gone = app_gone.or(Some(width));
        }
        width -= 1.0;
    }
    // Both went, the studio's name in a wider window than the app's.
    let (app_gone, studio_gone) = (app_gone.expect("gone"), studio_gone.expect("gone"));
    assert!(studio_gone > app_gone, "{studio_gone} and {app_gone}");
}
