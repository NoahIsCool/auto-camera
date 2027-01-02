//! Keyboard shortcuts, laid out like a hardware switcher panel.
//!
//! | Key   | Action                                        |
//! |-------|-----------------------------------------------|
//! | 1–9   | stage multiview tile 1–9 on preview            |
//! | Space | cut: preview and program swap at once          |
//! | Enter | auto: run the selected transition to preview   |
//! | Esc   | give the keyboard back to the shortcuts        |
//!
//! During a transition the number keys stage the next shot for its end,
//! Space cuts the transition short (the shot it brings in, which the
//! preview monitor shows, lands on program at once) and Enter queues a take
//! of the next shot; the switcher has the rules ([`ac_switcher`]). While
//! the T-bar holds a transition, Space is refused with a notice.
//!
//! Space and Enter carry the preview the operator saw ([`command`]), so
//! the engine refuses them when the director restaged preview in between
//! (the window shows the refusal as a notice), and never takes a shot the
//! operator did not look at.
//!
//! A number means the tile that the operator read it on. The tiles move
//! when a subject comes or goes, so the console asks
//! [`Places`](super::places::Places) before it turns an action into a
//! command: a number that passed to another shot a moment ago stages
//! nothing, and Space or Enter right after it take nothing.
//!
//! Shortcuts must never fire by accident during a show, so they are ignored
//! while a widget has keyboard focus (typing a prompt must not cut, Enter
//! ending a number must not run a transition; the window says
//! [`PAUSED`]), on key repeat (holding Space must not cut back and forth),
//! and while Ctrl, Alt or Cmd is held (those combinations belong to the
//! system). Only key presses count, not releases. Escape is the way out of
//! a focused widget, so it works while the others are paused
//! ([`drops_focus`]).
//!
//! [`action`] turns an egui input event into an [`Action`] and [`command`]
//! turns an action into an engine command; neither needs a window.

use ac_core::ShotId;
use ac_engine::EngineCommand;
use eframe::egui::{Event, Key, Modifiers};

/// What the status bar says while the shortcuts are paused.
pub const PAUSED: &str = "shortcuts paused · Esc resumes";

/// The hover text of [`PAUSED`].
pub const PAUSED_HOVER: &str = "A field or control has the keyboard, so 1–9, Space and Enter \
                                go to it. Press Esc, or click anywhere else, to give them \
                                back to the switcher.";

/// What a shortcut asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Stage the multiview tile with this zero-based index on preview.
    Preview(usize),
    /// Cut.
    Cut,
    /// Auto transition.
    Auto,
}

/// The action bound to `key`, ignoring modifiers.
pub fn action_for(key: Key) -> Option<Action> {
    let digit = [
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
    match key {
        Key::Space => Some(Action::Cut),
        Key::Enter => Some(Action::Auto),
        k => digit.iter().position(|d| *d == k).map(Action::Preview),
    }
}

/// True when `m` holds a modifier that disables shortcuts (Shift does not).
fn reserved(m: Modifiers) -> bool {
    m.alt || m.ctrl || m.command || m.mac_cmd
}

/// The shortcut action that `event` asks for, if it is the press of a
/// shortcut's key: not a repeat, not a release, and with no modifier that
/// belongs to the system. None while `typing`.
pub fn action(event: &Event, typing: bool) -> Option<Action> {
    match event {
        Event::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } if !typing && !reserved(*modifiers) => action_for(*key),
        _ => None,
    }
}

/// True when `events` press Escape, with or without modifiers: the window
/// then drops the keyboard focus, whichever widget holds it. (egui drops
/// it too on a plain Escape, unless the focused widget claims the key; the
/// window does not leave the way out to each widget.)
pub fn drops_focus(events: &[Event]) -> bool {
    events.iter().any(|e| {
        matches!(
            e,
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            }
        )
    })
}

/// The engine command for `action`, given the multiview's shots in tile
/// order and the preview the operator saw (`seen`, which Cut and Auto
/// carry); `None` when the tile does not exist.
pub fn command(action: Action, shots: &[ShotId], seen: &Option<ShotId>) -> Option<EngineCommand> {
    match action {
        Action::Preview(i) => shots
            .get(i)
            .map(|shot| EngineCommand::SetPreview { shot: shot.clone() }),
        Action::Cut => Some(EngineCommand::Cut {
            preview: seen.clone(),
        }),
        Action::Auto => Some(EngineCommand::Auto {
            preview: seen.clone(),
        }),
    }
}

/// The shortcut label of tile `index`, for the first nine tiles.
pub fn tile_label(index: usize) -> Option<String> {
    (index < 9).then(|| (index + 1).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain key press.
    fn press(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// `n` shot ids in tile order.
    fn shots(n: usize) -> Vec<ShotId> {
        (0..n).map(|i| ShotId(format!("s{i}"))).collect()
    }

    /// The shortcut actions in `events`, in their order.
    fn actions(events: &[Event], typing: bool) -> Vec<Action> {
        events.iter().filter_map(|e| action(e, typing)).collect()
    }

    #[test]
    fn digits_space_and_enter_are_bound() {
        assert_eq!(action_for(Key::Num1), Some(Action::Preview(0)));
        assert_eq!(action_for(Key::Num9), Some(Action::Preview(8)));
        assert_eq!(action_for(Key::Space), Some(Action::Cut));
        assert_eq!(action_for(Key::Enter), Some(Action::Auto));
        assert_eq!(action_for(Key::Num0), None);
        assert_eq!(action_for(Key::A), None);
    }

    #[test]
    fn presses_become_actions_in_order() {
        let events = [press(Key::Num3), press(Key::Space), press(Key::Enter)];
        assert_eq!(
            actions(&events, false),
            [Action::Preview(2), Action::Cut, Action::Auto]
        );
    }

    #[test]
    fn typing_repeats_releases_and_modifiers_are_ignored() {
        let events = [press(Key::Space)];
        assert!(actions(&events, true).is_empty());
        let repeat = Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: Modifiers::NONE,
        };
        let release = Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let ctrl = Event::Key {
            key: Key::Num1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        let shift = Event::Key {
            key: Key::Num1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        };
        assert!(actions(&[repeat, release, ctrl], false).is_empty());
        assert_eq!(actions(&[shift], false), [Action::Preview(0)]);
        assert!(actions(&[Event::Text(" ".into())], false).is_empty());
    }

    #[test]
    fn escape_drops_focus_and_is_no_shortcut() {
        let ctrl_escape = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        assert!(drops_focus(&[press(Key::Num1), press(Key::Escape)]));
        assert!(drops_focus(&[ctrl_escape]));
        assert!(!drops_focus(&[press(Key::Space)]));
        assert!(!drops_focus(&[]));
        let release = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert!(!drops_focus(&[release]));
        assert_eq!(action_for(Key::Escape), None);
        assert!(actions(&[press(Key::Escape)], false).is_empty());
    }

    #[test]
    fn actions_map_to_commands_for_existing_tiles() {
        let list = shots(3);
        let seen = Some(ShotId("s1".into()));
        assert_eq!(
            command(Action::Preview(2), &list, &seen),
            Some(EngineCommand::SetPreview {
                shot: ShotId("s2".into())
            })
        );
        assert_eq!(command(Action::Preview(3), &list, &seen), None);
        assert_eq!(command(Action::Preview(0), &[], &None), None);
        assert_eq!(
            command(Action::Cut, &[], &None),
            Some(EngineCommand::Cut { preview: None })
        );
        assert_eq!(
            command(Action::Auto, &list, &seen),
            Some(EngineCommand::Auto { preview: seen })
        );
    }

    #[test]
    fn only_the_first_nine_tiles_have_labels() {
        assert_eq!(tile_label(0).as_deref(), Some("1"));
        assert_eq!(tile_label(8).as_deref(), Some("9"));
        assert_eq!(tile_label(9), None);
    }
}
