//! Exporting the show: what the operator built, as a [`Show`] value
//! ([`crate::show`]).
//!
//! The export only reads. Most of a show is state the core owns and the
//! operator's commands change: the queries (with their presets and
//! priorities), the director's mode and profile, and the selected
//! transition. The rest no command changes, so the core keeps it as the
//! config gave it ([`ShowBase`]): the sources (their paths resolved) and
//! the default recording path, which the app's save leaves out where they
//! only repeat the studio file ([`Show::leave_out_repeats`]). The RTMP URL
//! is never exported: it carries the stream key, which stays in the studio
//! file ([`crate::show`]).
//!
//! One thing of a source a command does change while the engine runs: the
//! areas of its picture that are ignored
//! ([`EngineCommand::SetIgnored`](crate::EngineCommand::SetIgnored)). The
//! export names them as the config gave them all the same. Where a
//! camera's audience and screens are belongs to the camera and not to
//! what the operator built on it, so it is kept where the camera is, in
//! the studio file, by whoever sends the command; a show that carried the
//! areas would carry the whole source list with them, and a studio whose
//! cameras were then changed would be opened with the old ones.
//!
//! # Queries
//!
//! Each query is written so that laying the show over its studio file
//! builds the same query again ([`crate::config::QuerySettings::build`]):
//!
//! * its id only when it is not the [`slug`] of its name, which is the id
//!   a query without one gets;
//! * its prompt and literal flag, so the prompt is read as it was;
//! * its presets, always, a standard preset ([`preset_for`]) by its size
//!   alone: explicit presets win over the prompt's shot words, so the
//!   query keeps its framings even if the studio's lexicon changes what
//!   those words mean;
//! * its priority only when list order would not give it back. While the
//!   config ranks by list order ([`Ranking::ListOrder`]) and the order of
//!   the queries still yields every priority (as it does until a query
//!   other than the last is removed), no priority is written, so the
//!   reloaded studio ranks by list order too, a query added later
//!   included. Otherwise every query's priority is written, so each keeps
//!   its own; the reloaded studio then ranks by given priorities, and a
//!   query added after the restart gets the default rather than one below
//!   the last.

use std::path::PathBuf;

use ac_core::Preset;

use super::EngineCore;
use crate::config::{
    PresetSpec, QuerySettings, Ranking, SourceEntry, StudioConfig, preset_for, slug,
};
use crate::show::{SHOW_VERSION, Show, ShowDirector, ShowOutput, ShowSwitcher};

/// What the show says about the studio that no command changes, as the
/// config gave it; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ShowBase {
    /// The source entries, their paths resolved.
    sources: Vec<SourceEntry>,
    /// The output's default recording path.
    record_path: Option<PathBuf>,
}

impl ShowBase {
    /// The parts of `config` the show holds and no command changes: never
    /// the RTMP URL, which carries the stream key.
    pub(super) fn of(config: &StudioConfig) -> Self {
        Self {
            sources: config.sources.clone(),
            record_path: config.output.record_path.clone(),
        }
    }
}

impl EngineCore {
    /// The show as it stands: the sources, the queries as they would be
    /// written in a config (see the module docs), the director's mode and
    /// profile, the selected transition and the default recording path.
    /// `studio` is left for the caller to name.
    pub fn export_show(&self) -> Show {
        let director = self.director.config();
        let transition = self.switcher.transition();
        Show {
            show: SHOW_VERSION,
            studio: None,
            sources: Some(self.show_base.sources.clone()),
            queries: Some(self.exported_queries()),
            director: ShowDirector {
                mode: Some(director.mode),
                profile: Some(director.profile),
            },
            switcher: ShowSwitcher {
                transition: Some(transition.kind),
                duration: Some(transition.duration),
            },
            output: ShowOutput {
                record_path: self.show_base.record_path.clone(),
            },
        }
    }

    /// The live queries as config entries, in order; see the module docs.
    fn exported_queries(&self) -> Vec<QuerySettings> {
        let mut out: Vec<QuerySettings> = self
            .queries
            .iter()
            .map(|q| QuerySettings {
                id: (q.id.0 != slug(&q.name)).then(|| q.id.0.clone()),
                name: q.name.clone(),
                prompt: q.prompt.clone(),
                presets: Some(q.presets.iter().map(preset_spec).collect()),
                literal: q.parse.literal,
                priority: None,
            })
            .collect();
        let held: Vec<u8> = self
            .queries
            .iter()
            .map(|q| {
                self.priorities
                    .get(&q.id)
                    .copied()
                    .unwrap_or(QuerySettings::DEFAULT_PRIORITY)
            })
            .collect();
        let implicit =
            self.ranking == Ranking::ListOrder && Ranking::ListOrder.priorities(&out) == held;
        if !implicit {
            for (q, p) in out.iter_mut().zip(held) {
                q.priority = Some(p);
            }
        }
        out
    }
}

/// `preset` as a config writes it: by its size alone when it is that size's
/// standard preset, in full otherwise.
fn preset_spec(preset: &Preset) -> PresetSpec {
    if *preset == preset_for(preset.size) {
        PresetSpec::Size(preset.size)
    } else {
        PresetSpec::Full(preset.clone())
    }
}

#[cfg(test)]
mod tests;
