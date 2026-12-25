//! Shots: on-air protection, the shot list and framing, once per tick.
//!
//! * **Protection.** The subjects of the program and preview shots, and
//!   of a shot waiting to land on preview ([`ac_switcher::Queued`]), are
//!   pushed to their stores before anything else can change them, so an
//!   on-air subject is never retired, evicted or demoted.
//! * **Catalog sync.** The shot list is re-derived from the stores and the
//!   queries ([`crate::catalog`]). A subject's shots follow the presets of
//!   the queries that make its shots
//!   ([`SubjectRecord::shot_queries`], `ac_subjects::shot_queries`): its
//!   primary query first, then each alias that two looks of the detector
//!   have found it under, until 120 looks running find it without;
//!   de-duplicated by preset id (the first query to name an id frames it).
//!   Prompts that the parser reads to one detector phrase ("speaker upper
//!   body" and "speaker close-up" both ask for "a person speaking") find the
//!   same boxes and become aliases of one subject, so each query's shot
//!   words still make their shots, the second query's one look after the
//!   first's. One box of another prompt makes none: the subject answers
//!   that prompt for matching, and that is all. An alias's shots are
//!   listed after the subject's own and before the next subject's, so the
//!   tiles after them move on by as many places when they come, and back
//!   when they go, and their number keys with them: which is why the
//!   store lets an alias's shots go so late. A protected subject also
//!   keeps every shot it already has, whatever happened to its queries:
//!   removed (the subject is an orphan), replaced by an alias (the store
//!   promoted it), or an alias gone stale. The operator must never see the
//!   shot on air vanish and the program go black; the extra shots go once
//!   the subject leaves program and preview.
//! * **Names.** A shot is named after the query whose preset made it, and
//!   the catalog remembers that query ([`ShotEntry::query`]). While its
//!   subject is protected and still answers that query, the shot stays that
//!   query's: it has that query's name and that query's preset of its id,
//!   though by now another query would be the first to name the id (an
//!   alias that sorts first has started to make shots, or the shot's own
//!   has gone stale and a later one names the id). Otherwise a tally-red
//!   "Beta 1 Close" would turn into "Alpha 1 Close", framed by another
//!   preset, under the operator's hand. Off air it is the first query's
//!   again. When the shot's query is no more (the operator removed it),
//!   the name and the preset pass to the query that asks for the id now,
//!   or to the primary query when none does.
//! * **Basis.** Each shot is measured on the basis of the query that asked
//!   for it ([`ac_core::Basis::framing_extent`]): cut at body lines only
//!   when that query's basis is a person and the detector marked the box a
//!   whole person. A protected subject's existing shots keep the basis they
//!   have, so removing or promoting a query never re-frames a shot on air
//!   (an orphan's "guitar close-up" keeps the fill rule rather than zooming
//!   in on the player's head under the operator).
//! * **Framing.** Every shot's framer steps by `dt` and is rescored.

use std::collections::{HashMap, HashSet};

use ac_core::{SubjectId, TrackState};
use ac_subjects::SubjectRecord;

use super::EngineCore;
use crate::catalog::{
    ShotEntry, ShotPlan, SourceFacts, SourceShots, SubjectFacts, SubjectShots, desired_shots,
};

impl EngineCore {
    /// Pushes the program, preview and queued subjects to their stores.
    pub(super) fn update_protection(&mut self) {
        let mut sets = vec![HashSet::new(); self.sources.len()];
        let queued = self.switcher.queued().map(|q| &q.shot);
        for id in [self.switcher.program(), self.switcher.preview(), queued]
            .into_iter()
            .flatten()
        {
            if let Some(e) = self.catalog.get(id)
                && let Some(subject) = e.subject
            {
                sets[e.source].insert(subject);
            }
        }
        for (s, set) in self.sources.iter_mut().zip(&sets) {
            s.vision.set_protected(set);
        }
    }

    /// The shots subject `r` of source `source` should have; see the module
    /// docs. `held` are the shots it has now (consulted only while it is
    /// protected).
    fn plans(&self, r: &SubjectRecord, held: Option<&Vec<&ShotEntry>>) -> Vec<ShotPlan> {
        let mut plans: Vec<ShotPlan> = Vec::new();
        for q in r
            .shot_queries()
            .filter_map(|id| self.queries.iter().find(|q| q.id == *id))
        {
            for p in &q.presets {
                if !plans.iter().any(|x| x.preset.id == p.id) {
                    plans.push(ShotPlan {
                        preset: p.clone(),
                        basis: q.basis(),
                        query: q.id.clone(),
                        query_name: q.name.clone(),
                    });
                }
            }
        }
        let Some(held) = held.filter(|_| r.protected) else {
            return plans;
        };
        let primary = self
            .queries
            .iter()
            .find(|q| q.id == r.subject.query)
            .map_or(r.subject.query.0.as_str(), |q| &q.name);
        for e in held {
            let Some(preset) = &e.preset else { continue };
            // The query the shot is named after, while it is still a query
            // and still one of the subject's.
            let namer =
                (self.queries.iter()).find(|q| e.query.as_ref() == Some(&q.id) && r.answers(&q.id));
            let asked = plans.iter_mut().find(|x| x.preset.id == preset.id);
            match (asked, namer) {
                // On air, and its query's still: it stays that query's,
                // whoever else asks for the id by now.
                (asked, Some(q)) => {
                    let own = q.presets.iter().find(|p| p.id == preset.id);
                    let kept = ShotPlan {
                        preset: own.unwrap_or(preset).clone(),
                        basis: e.basis,
                        query: q.id.clone(),
                        query_name: q.name.clone(),
                    };
                    match asked {
                        Some(plan) => *plan = kept,
                        None => plans.push(kept),
                    }
                }
                // Its query is gone: it is the shot of the query that asks
                // for it now, and keeps how it is measured.
                (Some(plan), None) => plan.basis = e.basis,
                (None, None) => plans.push(ShotPlan {
                    preset: preset.clone(),
                    basis: e.basis,
                    query: r.subject.query.clone(),
                    query_name: primary.to_string(),
                }),
            }
        }
        plans
    }

    /// Re-derives the shot list from the stores and queries; see the module
    /// docs.
    pub(super) fn sync_catalog(&mut self) {
        let mut held: HashMap<(usize, SubjectId), Vec<&ShotEntry>> = HashMap::new();
        for e in self.catalog.entries() {
            if let Some(subject) = e.subject {
                held.entry((e.source, subject)).or_default().push(e);
            }
        }
        let shots: Vec<SourceShots<'_>> = self
            .sources
            .iter()
            .enumerate()
            .map(|(i, s)| SourceShots {
                id: &s.id,
                name: &s.name,
                subjects: s
                    .vision
                    .store()
                    .records()
                    .filter(|r| !r.hidden || r.protected)
                    .filter_map(|r| {
                        let plans = self.plans(r, held.get(&(i, r.subject.id)));
                        (!plans.is_empty()).then_some(SubjectShots {
                            id: r.subject.id,
                            bbox: r.subject.bbox,
                            extent: r.subject.extent,
                            plans,
                        })
                    })
                    .collect(),
            })
            .collect();
        let specs = desired_shots(&shots);
        let aspects: Vec<f64> = self.sources.iter().map(|s| s.aspect).collect();
        let output_aspect = self.compositor.config().aspect();
        self.catalog
            .sync(specs, &aspects, output_aspect, &self.framing);
        self.thumbnails
            .retain(|id, _| self.catalog.get(id).is_some());
    }

    /// Steps every shot's framer by `dt` seconds.
    pub(super) fn step_framing(&mut self, dt: f64) {
        let now = self.now;
        let facts: Vec<SourceFacts> = self
            .sources
            .iter()
            .map(|s| SourceFacts {
                aspect: s.aspect,
                available: s.available(now),
            })
            .collect();
        let sources = &self.sources;
        let output_aspect = self.compositor.config().aspect();
        self.catalog.step(
            dt,
            &facts,
            |i, id| {
                let s = sources.get(i)?;
                let subject = s.vision.store().get(id)?;
                Some(SubjectFacts {
                    bbox: subject.bbox,
                    extent: subject.extent,
                    tracking: subject.state == TrackState::Tracking,
                    confidence: s.vision.confidence(id),
                })
            },
            output_aspect,
        );
    }
}
