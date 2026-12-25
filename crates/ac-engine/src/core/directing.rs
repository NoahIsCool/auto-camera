//! The director's side of a tick: program book-keeping, running the
//! [`Director`](ac_director::Director) and acting on its decision, and the
//! operator's hold on preview.
//!
//! The director only ever sees [`ShotCandidate`]s built from the catalog,
//! and acts through the same switcher calls as the operator, so every
//! availability and transition rule applies to it too. Per mode:
//!
//! - **Off**: nothing is staged.
//! - **Suggest**: a suggestion is put on preview only when it *changes*
//!   (edge-triggered), and never over the operator's hold (below).
//! - **Auto**: the suggestion is staged every tick and takes are executed;
//!   while the operator's switching pauses auto-takes
//!   ([`Takeover::Pause`](ac_director::Takeover::Pause)) it stages as in
//!   Suggest mode instead, hold included.
//!
//! # The operator's hold
//!
//! A shot the operator stages ([`EngineCommand::SetPreview`]) locks
//! preview against the director: in Suggest mode (and in a paused Auto)
//! the director never stages over it, however its suggestion changes,
//! until the operator takes the shot or the hold is cleared. Each
//! suggestion passed over this way spends its edge, as if staged, and is
//! counted with the newest kept for the snapshot
//! ([`DirectorView::held_back`](crate::snapshot::DirectorView::held_back)),
//! so the window can say what the director would have staged. The hold
//! covers a shot staged during a transition too: it waits in the
//! switcher's queue and lands on preview at the end, where it stays.
//!
//! The hold ends ([`EngineCore::refresh_hold`]) when its shot is on
//! program (taken, by any means), when neither the preview bus nor the
//! queue holds it any more (a Cut now, a take of the director in Auto mode
//! or an accepted suggestion replaced it), and on
//! [`EngineCommand::ReleasePreview`], a skip of the held shot or a mode
//! change. Then the director's edge is reset, so it stages its current
//! suggestion on its next tick. A non-paused Auto stages over a hold
//! (the director wins there, by the takeover setting or because the
//! operator chose Auto), which ends it.
//!
//! Staging is skipped during a transition. The switcher would queue it for
//! the transition's end, where it would replace a shot the operator staged
//! meanwhile; the director stages once the transition has ended instead:
//! on the tick that ends it, or on the next tick when a command (the T-bar
//! or Cut) ends it.
//!
//! # Priority
//!
//! Each candidate carries a priority level, the `p` of the weight its
//! waiting has in the director's turns ([`ac_director::turn`]): how many
//! levels the priority of its subject's primary query stands above the
//! *floor*, the lowest priority among the primary queries of the subjects
//! that have shots. A level makes a shot's turns come round sooner by a
//! fixed ratio; no level leaves a lower one out.
//!
//! - **The subject's primary query, not its aliases.** Priority belongs to
//!   the subject, so all its shots carry one level, whichever query's
//!   preset made each of them. Aliases do not raise it: the store adds an
//!   alias on one overlapping box and keeps it until the subject retires,
//!   so one stray low-score "pastor" box on a band member would otherwise
//!   put the band member level with the pastor for the rest of the show,
//!   the "wrong subject" failure priority is there to help with. The cost
//!   is the other way round and milder: a subject found first through a
//!   low-priority prompt stays at that prompt's level when a higher one
//!   also finds it, and so comes round less often than it might rather
//!   than more often than it should.
//!   When the operator removes the primary query and the store promotes an
//!   alias, the level follows the new primary query.
//! - **The floor counts queries that have subjects.** Wides, and orphans
//!   (subjects whose primary query was removed, kept while on air), stand
//!   at the floor, level 0. A query that finds no one, such as one just
//!   added, does not move the floor, so the levels say how the prompts on
//!   stage stand to each other and nothing else. The floor moves when
//!   subjects of a lower-priority query appear or go, lost ones included
//!   until they retire.
//!
//! Counting from the floor makes only differences matter: with every query
//! at one priority, or only one query's subjects on screen, every level is
//! 0 and the director directs exactly as one to which priority is
//! nothing.
//!
//! [`EngineCommand::SetPreview`]: crate::command::EngineCommand::SetPreview
//! [`EngineCommand::ReleasePreview`]: crate::command::EngineCommand::ReleasePreview

use std::time::Duration;

use ac_core::ShotId;
use ac_director::{DirectorInput, DirectorMode, ShotCandidate};
use ac_switcher::TransitionKind;

use super::EngineCore;
use crate::catalog::{ShotEntry, wide_shot_id};

impl EngineCore {
    /// Puts the first source's wide on program, as `switcher.start_on_wide`
    /// asks, when the core is built: before the source has delivered, so
    /// availability is not asked (the wide shows black until the first
    /// frame). The director then starts from it, and the first tick books
    /// it as the first program change.
    pub(super) fn start_on_wide(&mut self) -> Result<(), String> {
        let Some(first) = self.sources.first() else {
            return Ok(());
        };
        self.switcher
            .cut_to(wide_shot_id(&first.id), |_| true)
            .map_err(|e| e.to_string())
    }

    /// Book-keeps program changes: on-air time, last use and change count.
    pub(super) fn note_program(&mut self) {
        let current = self.switcher.program().cloned();
        if current != self.program {
            if let Some(old) = &self.program {
                self.catalog.mark_on_program(old, self.now);
            }
            self.program = current;
            self.program_since = self.now;
            self.program_changes += 1;
        }
        if let Some(p) = &self.program {
            self.catalog.mark_on_program(p, self.now);
        }
    }

    /// Ends the operator's hold on preview once its shot is on program or
    /// no longer staged (see the module docs).
    pub(super) fn refresh_hold(&mut self) {
        let Some(held) = &self.preview_hold else {
            return;
        };
        let staged = self.switcher.preview() == Some(held)
            || self.switcher.queued().is_some_and(|q| &q.shot == held);
        if self.switcher.program() == Some(held) || !staged {
            self.release_hold();
        }
    }

    /// Ends the operator's hold, so the director stages its suggestion on
    /// its next tick.
    pub(super) fn release_hold(&mut self) {
        if self.preview_hold.take().is_some() {
            self.last_staged = None;
        }
    }

    /// The director's view of the catalog: one candidate per shot, in
    /// display order, with its priority level (see the module docs).
    pub(super) fn director_candidates(&self) -> Vec<ShotCandidate> {
        let entries = self.catalog.entries();
        let priorities: Vec<Option<u8>> =
            entries.iter().map(|e| self.subject_priority(e)).collect();
        let floor = priorities.iter().flatten().min().copied().unwrap_or(0);
        entries
            .iter()
            .zip(priorities)
            .map(|(e, priority)| ShotCandidate {
                id: e.shot.id.clone(),
                source: self.sources[e.source].id.clone(),
                kind: (&e.shot.target).into(),
                crop: e.crop,
                quality: e.quality,
                settled: e.settled as f32,
                available: e.available,
                recently_used_at: e.last_on_program,
                priority: priority.map_or(0, |p| p.saturating_sub(floor)),
            })
            .collect()
    }

    /// The priority of the primary query of shot `e`'s subject; `None` for
    /// a wide, and for an orphan, whose primary query is no longer live.
    fn subject_priority(&self, e: &ShotEntry) -> Option<u8> {
        let record = self.sources[e.source].vision.store().record(e.subject?)?;
        self.priorities.get(&record.subject.query).copied()
    }

    /// Runs the director and acts on its decision for the current mode.
    pub(super) fn run_director(&mut self) {
        self.refresh_hold();
        let candidates = self.director_candidates();
        let input = DirectorInput {
            now: self.now,
            program: self.switcher.program(),
            preview: self.switcher.preview(),
            program_on_air: if self.program.is_some() {
                self.now.saturating_sub(self.program_since)
            } else {
                Duration::ZERO
            },
            in_transition: self.switcher.in_transition(),
            candidates: &candidates,
        };
        let decision = self.director.tick(&input);
        let busy = self.switcher.in_transition();
        let paused = self.director.paused(self.now).is_some();
        match self.director.config().mode {
            DirectorMode::Off => self.last_staged = None,
            DirectorMode::Auto if !paused => {
                if let Some(s) = &decision.suggestion
                    && self.stage(s, busy)
                {
                    // So a drop to Suggest does not restage it.
                    self.last_staged = Some(s.clone());
                }
                if let Some(take) = &decision.take {
                    self.director_takes += 1;
                    self.take(
                        &take.shot,
                        take.transition == ac_director::TransitionHint::Cut,
                    );
                }
            }
            DirectorMode::Suggest | DirectorMode::Auto => {
                self.suggest(decision.suggestion.as_ref(), busy);
            }
        }
        self.decision = decision;
        self.refresh_hold();
    }

    /// Suggest-mode staging of `suggestion`: only when it changed, and
    /// never over the operator's hold (see the module docs).
    fn suggest(&mut self, suggestion: Option<&ShotId>, busy: bool) {
        if suggestion == self.last_staged.as_ref() {
            return;
        }
        let Some(s) = suggestion else {
            self.last_staged = None;
            return;
        };
        if let Some(held) = &self.preview_hold {
            if held != s {
                self.held_back += 1;
                self.last_held_back = Some(s.clone());
            }
            self.last_staged = Some(s.clone());
        } else if self.stage(s, busy) {
            self.last_staged = Some(s.clone());
        }
    }

    /// Puts `shot` on preview unless it is there; false, changing nothing,
    /// while `busy` with a transition (see the module docs).
    pub(super) fn stage(&mut self, shot: &ShotId, busy: bool) -> bool {
        if self.switcher.preview() == Some(shot) {
            return true;
        }
        if busy {
            return false;
        }
        self.switcher.set_preview(shot.clone());
        true
    }

    /// Takes `shot` to program: a cut, or the selected transition.
    pub(super) fn take(&mut self, shot: &ShotId, cut: bool) -> bool {
        if !self.stage(shot, self.switcher.in_transition()) {
            return false;
        }
        let catalog = &self.catalog;
        let available = |id: &ShotId| catalog.is_available(id);
        let result = if cut || self.switcher.transition().kind == TransitionKind::Cut {
            self.switcher.cut(available)
        } else {
            self.switcher.auto(available)
        };
        result.is_ok()
    }
}
