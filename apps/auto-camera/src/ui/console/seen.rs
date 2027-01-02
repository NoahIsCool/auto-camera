//! What the operator had seen on preview when they asked for a take.
//!
//! The console sends a take with the preview that the operator saw
//! (see its docs). These are the pieces of that bookkeeping that need
//! nothing of the console itself: the shot that a press staged and no
//! snapshot has shown yet, which commands take or change the buses, and
//! how a shortcut becomes its command.

use ac_core::ShotId;
use ac_engine::{EngineCommand, EngineSnapshot};

use super::super::keys;

/// A shot the operator staged, which stays the preview they saw while the
/// snapshots drawn may be older than its staging (see the console's docs).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Staged {
    /// The shot.
    pub(super) shot: ShotId,
    /// The first snapshot tick that shows what the staging did, once the
    /// engine has answered it (`Console::answered`).
    pub(super) from_tick: Option<u64>,
}

impl Staged {
    /// True when `snap` shows what the staging did: the shot on preview,
    /// or whatever preview holds in a snapshot from `from_tick` on.
    pub(super) fn shown_by(&self, snap: &EngineSnapshot) -> bool {
        snap.switcher.preview.as_ref() == Some(&self.shot)
            || self.from_tick.is_some_and(|tick| snap.tick >= tick)
    }
}

/// True when `command` takes a shot to program that it does not name
/// as the operator's choice of this press: Cut or Auto, by key or by
/// button, which take what preview holds, and Accept, which takes what
/// the director suggests.
pub(super) fn takes(command: &EngineCommand) -> bool {
    matches!(
        command,
        EngineCommand::Cut { .. }
            | EngineCommand::Auto { .. }
            | EngineCommand::AcceptSuggestion { .. }
    )
}

/// True when `command` changes the buses: staging, a take or the T-bar.
pub(super) fn switches(command: &EngineCommand) -> bool {
    matches!(
        command,
        EngineCommand::SetPreview { .. }
            | EngineCommand::Cut { .. }
            | EngineCommand::CutTo { .. }
            | EngineCommand::Auto { .. }
            | EngineCommand::SetTBar { .. }
            | EngineCommand::AcceptSuggestion { .. }
    )
}

/// The shot that the `commands` of one frame leave as the preview seen
/// by a take which follows them in the same frame: the last one that
/// they staged, with no transition running (`idle`), so that it went
/// straight to preview; else `seen`, the one seen before them.
pub(super) fn seen_after(
    commands: &[EngineCommand],
    idle: bool,
    seen: Option<ShotId>,
) -> Option<ShotId> {
    let staged = commands.iter().rev().find_map(|command| match command {
        EngineCommand::SetPreview { shot } if idle => Some(shot.clone()),
        _ => None,
    });
    staged.or(seen)
}

/// Adds the command of the shortcut `action` to `commands`, for the shots
/// `ids` in tile order: a take carries `seen`, and a shot that is staged
/// becomes the preview `seen` by the takes after it ([`seen_after`]).
pub(super) fn keyed(
    action: keys::Action,
    ids: &[ShotId],
    idle: bool,
    seen: &mut Option<ShotId>,
    commands: &mut Vec<EngineCommand>,
) {
    let Some(command) = keys::command(action, ids, seen) else {
        return;
    };
    *seen = seen_after(std::slice::from_ref(&command), idle, seen.take());
    commands.push(command);
}
