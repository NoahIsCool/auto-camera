//! The program's sound in the window: the Mute button of the header, and
//! in the output's statistics the sound offset in words and the loudness
//! meter (spec M12).
//!
//! # Theory
//!
//! A mute is the one sound control an operator needs at once and without
//! thought: a microphone left open, a private word on stage, feedback. So
//! it is in the header, which never scrolls away, beside the tally lamps,
//! and it is a lamp itself, like the lit mute key of a sound desk: a plain
//! button that says [`MUTE`] while the program's sound goes out, solid red
//! and saying [`MUTED_KEY`] while the stream and the recording get
//! silence. The engine owns the state ([`OutputView::muted`], which
//! outlasts output sessions) and the window only draws it and asks for the
//! other one, so a click that the engine has not yet answered never shows
//! a state that is not true. The engine makes a mute heard at once,
//! whatever sound delay is set, and lets the sound back only the delay
//! after the mute was taken back (nothing that came in while muted goes
//! out), which the button's hover text says while it applies ([`hover`]):
//! a wait of up to two seconds for the sound is otherwise a fault to the
//! operator.
//!
//! The button has no keyboard shortcut. The window's keys act without
//! focus (`super::keys`), and a mute that a stray key could set would
//! silence a stream with nobody having meant it; a click cannot happen by
//! accident in the same way. For the same reason the button never takes
//! the keyboard's focus: egui gives a Tab pressed with nothing focused to
//! the first focusable widget it drew, which in the header would be this
//! one, and Space and Enter (the cut and the take, a moment later) press
//! whatever holds the focus. An assistive tool can still press it by
//! name.
//!
//! The sound offset is set once for a venue, in Settings, and applies from
//! the output's start. The output's statistics say it in words whenever
//! it is not zero ([`offset_line`]), because a forgotten offset is
//! otherwise invisible: the picture and the sound of the monitors here
//! are not delayed, only the output's are. They also say [`MUTED`] above
//! the meter, which reads the silence that goes out and would otherwise
//! look like a dead input.
//!
//! # Invariants
//!
//! * A studio without program sound shows no button and no offset: there
//!   is nothing to mute or move ([`OutputView::has_sound`]).
//! * The button is there before the output starts, so a show can start
//!   muted, and it is red then too.
//! * A click asks for the opposite of the state the snapshot shows, never
//!   of a state the window kept.
//! * No key presses the button, Tab followed by Space or Enter included.

use ac_engine::{EngineCommand, OutputView};
use eframe::egui::{self, RichText, Ui};

use super::theme;

/// The button's label while the program's sound goes out.
pub const MUTE: &str = "Mute";

/// The button's label while the program is muted.
pub const MUTED_KEY: &str = "Muted";

/// What the output's statistics say while the program is muted.
pub const MUTED: &str = "Muted: the stream and the recording get silence";

/// The button's hover text while the program's sound goes out.
const HOVER: &str = "Silences the program's sound in the stream and the recording at once, \
                     until you press it again.";

/// The button's hover text while the program is muted.
const HOVER_MUTED: &str = "The stream and the recording get silence. Press to bring the \
                           program's sound back.";

/// The button's hover text for `out`: what a press does now. While muted
/// with a sound delay set it also says that the sound takes the delay to
/// come back.
pub fn hover(out: &OutputView) -> String {
    match (out.muted, out.audio_delay_ms) {
        (false, _) => HOVER.into(),
        (true, ms @ 1..) => format!(
            "{HOVER_MUTED} It is back {ms} ms after the press: the sound delay set in Settings."
        ),
        (true, _) => HOVER_MUTED.into(),
    }
}

/// The offset line's hover text.
const OFFSET_HOVER: &str = "The sound delay set in Settings, under Sound. It applies to the \
                            stream and the recording, from the output's start; the monitors \
                            here are not delayed.";

/// Smallest size of the button: a tally lamp's height, and wide enough
/// that it keeps its place when its label changes.
const KEY_SIZE: egui::Vec2 = egui::vec2(64.0, 26.0);

/// The sound offset `ms` in words, for the output's statistics: nothing
/// when there is none.
pub fn offset_line(ms: i32) -> Option<String> {
    match ms {
        0 => None,
        1.. => Some(format!("Sound {ms} ms later than the picture")),
        _ => Some(format!(
            "Picture {} ms later than the sound",
            ms.unsigned_abs()
        )),
    }
}

/// Draws the header's Mute button for `out`, when the studio has program
/// sound, and gives the command a click asked for.
pub fn mute_button(ui: &mut Ui, out: &OutputView) -> Option<EngineCommand> {
    if !out.has_sound {
        return None;
    }
    let button = if out.muted {
        let text = theme::semibold(ui, MUTED_KEY, theme::BODY);
        egui::Button::new(text.color(theme::text_on(theme::PROGRAM_RED))).fill(theme::PROGRAM_RED)
    } else {
        egui::Button::new(MUTE)
    };
    let hover = hover(out);
    // A click only: a widget that takes the keyboard's focus is pressed by
    // Space and Enter, and Tab would bring the focus here.
    let button = button
        .selected(out.muted)
        .min_size(KEY_SIZE)
        .sense(egui::Sense::CLICK);
    ui.add(button)
        .on_hover_text(hover)
        .clicked()
        .then_some(EngineCommand::MuteProgram { muted: !out.muted })
}

/// Whether [`show`] has anything to draw for `out`.
pub fn says(out: &OutputView) -> bool {
    let sound = out.has_sound && (out.muted || offset_line(out.audio_delay_ms).is_some());
    sound || out.loudness.is_some()
}

/// Draws the output statistics' sound for `out`: for a studio with
/// program sound, that it is muted and its offset, each only when so;
/// then the loudness meter of a session that measured one.
pub fn show(ui: &mut Ui, out: &OutputView) {
    if out.has_sound {
        if out.muted {
            ui.label(RichText::new(MUTED).color(theme::RED_TEXT));
        }
        if let Some(line) = offset_line(out.audio_delay_ms) {
            ui.label(RichText::new(line).weak())
                .on_hover_text(OFFSET_HOVER);
        }
    }
    if let Some(reading) = &out.loudness {
        super::meter::show(ui, reading);
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::accesskit::Toggled;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    use super::*;

    /// The button and the card's sound, and what the button asked for.
    struct Sound {
        /// The output as the snapshot shows it.
        out: OutputView,
        /// The commands asked for, oldest first.
        asked: Vec<EngineCommand>,
    }

    /// A harness on the button and the card's sound for `out`.
    fn sound(out: OutputView) -> Harness<'static, Sound> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(420.0, 200.0))
            .build_ui_state(
                |ui, sound: &mut Sound| {
                    sound.asked.extend(mute_button(ui, &sound.out));
                    show(ui, &sound.out);
                },
                Sound {
                    out,
                    asked: Vec::new(),
                },
            );
        h.run();
        h
    }

    /// A studio with program sound.
    fn with_sound() -> OutputView {
        OutputView {
            has_sound: true,
            ..OutputView::default()
        }
    }

    #[test]
    fn the_offset_is_said_in_words_unless_there_is_none() {
        assert_eq!(offset_line(0), None);
        assert_eq!(
            offset_line(120).as_deref(),
            Some("Sound 120 ms later than the picture")
        );
        assert_eq!(
            offset_line(-40).as_deref(),
            Some("Picture 40 ms later than the sound")
        );
        // The ends of an i32 are words too, not a panic.
        assert_eq!(
            offset_line(i32::MIN).as_deref(),
            Some("Picture 2147483648 ms later than the sound")
        );
        assert_eq!(
            offset_line(i32::MAX).as_deref(),
            Some("Sound 2147483647 ms later than the picture")
        );
    }

    #[test]
    fn a_click_asks_for_the_other_state_and_the_snapshot_decides_what_shows() {
        let mut h = sound(with_sound());
        assert_eq!(
            h.get_by_label(MUTE).accesskit_node().toggled(),
            Some(Toggled::False)
        );
        assert!(h.query_by_label(MUTED_KEY).is_none());
        assert!(h.query_by_label(MUTED).is_none());
        h.get_by_label(MUTE).click();
        h.run();
        assert_eq!(
            h.state().asked,
            [EngineCommand::MuteProgram { muted: true }]
        );
        // Until the engine says so, nothing shows as muted.
        assert!(h.query_by_label(MUTED_KEY).is_none());
        assert!(h.query_by_label(MUTED).is_none());
        h.state_mut().out.muted = true;
        h.state_mut().asked.clear();
        h.run();
        assert_eq!(
            h.get_by_label(MUTED_KEY).accesskit_node().toggled(),
            Some(Toggled::True)
        );
        assert!(h.query_by_label(MUTE).is_none());
        h.get_by_label(MUTED);
        // The same button brings the sound back.
        h.get_by_label(MUTED_KEY).click();
        h.run();
        assert_eq!(
            h.state().asked,
            [EngineCommand::MuteProgram { muted: false }]
        );
    }

    #[test]
    fn the_keyboard_passes_the_button_by() {
        for muted in [false, true] {
            let label = if muted { MUTED_KEY } else { MUTE };
            // Between two buttons that take the focus as any button does.
            let mut h = Harness::builder()
                .with_size(egui::vec2(420.0, 200.0))
                .build_ui_state(
                    |ui, sound: &mut Sound| {
                        let _ = ui.button("Before");
                        sound.asked.extend(mute_button(ui, &sound.out));
                        let _ = ui.button("After");
                    },
                    Sound {
                        out: OutputView {
                            muted,
                            ..with_sound()
                        },
                        asked: Vec::new(),
                    },
                );
            h.run();
            let focused = |h: &Harness<'static, Sound>, label: &str| {
                h.get_by_label(label).accesskit_node().is_focused()
            };
            // Tab goes from the one to the other and round again, and
            // Space and Enter press what it reached: never the mute.
            for (stop, key) in [
                ("Before", egui::Key::Space),
                ("After", egui::Key::Enter),
                ("Before", egui::Key::Enter),
                ("After", egui::Key::Space),
            ] {
                h.key_press(egui::Key::Tab);
                h.run();
                assert!(focused(&h, stop), "{muted}: Tab did not reach {stop}");
                assert!(!focused(&h, label), "{muted}: the mute has the focus");
                h.key_press(key);
                h.run();
                assert_eq!(h.state().asked, [], "{muted}: {key:?} after Tab");
            }
            // By name it is pressed all the same.
            h.get_by_label(label).click();
            h.run();
            assert_eq!(
                h.state().asked,
                [EngineCommand::MuteProgram { muted: !muted }]
            );
        }
    }

    #[test]
    fn the_hover_text_says_what_a_press_does_now() {
        let mut out = with_sound();
        assert_eq!(hover(&out), HOVER);
        // A delay changes nothing about muting: it is heard at once.
        out.audio_delay_ms = 800;
        assert_eq!(hover(&out), HOVER);
        out.muted = true;
        assert_eq!(
            hover(&out),
            format!(
                "{HOVER_MUTED} It is back 800 ms after the press: the sound delay set in \
                 Settings."
            )
        );
        // The picture's delay holds the sound for less than a frame.
        for ms in [0, -500] {
            out.audio_delay_ms = ms;
            assert_eq!(hover(&out), HOVER_MUTED, "{ms}");
        }
    }

    #[test]
    fn the_button_keeps_its_place_when_its_label_changes() {
        let mut h = sound(with_sound());
        let plain = h.get_by_label(MUTE).rect();
        h.state_mut().out.muted = true;
        h.run();
        let lit = h.get_by_label(MUTED_KEY).rect();
        assert_eq!(plain, lit);
        assert!(plain.height() >= KEY_SIZE.y && plain.width() >= KEY_SIZE.x);
    }

    #[test]
    fn a_studio_without_sound_has_nothing_to_mute_or_move() {
        let h = sound(OutputView {
            muted: true,
            audio_delay_ms: 120,
            ..OutputView::default()
        });
        assert!(h.query_by_label(MUTE).is_none());
        assert!(h.query_by_label(MUTED_KEY).is_none());
        assert!(h.query_by_label(MUTED).is_none());
        assert!(h.query_by_label_contains("later than").is_none());
    }

    #[test]
    fn the_offset_shows_before_and_during_a_session() {
        let h = sound(OutputView {
            audio_delay_ms: 120,
            ..with_sound()
        });
        h.get_by_label(MUTE);
        h.get_by_label("Sound 120 ms later than the picture");
        let h = sound(OutputView {
            audio_delay_ms: -40,
            state: ac_engine::OutputState::Running,
            ..with_sound()
        });
        h.get_by_label("Picture 40 ms later than the sound");
        // No offset, no line.
        let h = sound(with_sound());
        assert!(h.query_by_label_contains("later than").is_none());
    }

    #[test]
    fn the_meter_of_a_session_is_drawn_with_or_without_sound_in_the_studio() {
        for out in [with_sound(), OutputView::default()] {
            let h = sound(OutputView {
                loudness: Some(ac_audio::LoudnessReading::default()),
                ..out
            });
            h.get_by_label("I — LUFS");
        }
        // No session has measured: no meter.
        let h = sound(with_sound());
        assert!(h.query_by_label("I — LUFS").is_none());
    }
}
