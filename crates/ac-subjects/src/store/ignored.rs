//! Giving up the subjects in the areas an operator has just marked to
//! ignore (spec M6).
//!
//! # Theory
//!
//! The areas of a source's picture that the studio ignores
//! ([`IgnoredAreas`]) are kept by whoever hands the store its detections:
//! a box in them never reaches the store, so the store admits, matches,
//! glimpses and confirms nothing there, and needs no knowledge of them
//! for that. But when the operator marks an area, what was found in it
//! before is still in the store: the people in the audience whose shots
//! made the operator mark it. Left alone they would go by the store's
//! clocks (lost once the detector's silence is believed, retired half a
//! minute later), and the operator would watch their shots go blank one
//! by one. So marking is an act on the store as well, like removing a
//! query: [`SubjectStore::ignore`] retires at once every subject that lies
//! in the areas.
//!
//! A subject has two boxes to ask: the one its tracker has carried it to,
//! and its anchor, the one the detector last gave it
//! ([`SubjectRecord::anchor`](crate::SubjectRecord::anchor)).
//! They differ: a tracker follows its own picture of the thing, a little
//! wider or to one side, and someone who walks has moved since the last
//! look. Either lying in the areas gives the subject up. The detector's
//! box says what becomes of the next look at a thing that keeps its
//! place, which is what areas are marked for: it will be left out, and a
//! subject kept because its tracker had drifted a few hundredths past
//! the rectangle would then stand there unfound for half a minute. The
//! tracker's box says the same of someone who has just walked in. A
//! subject given up for a box it has since left costs one new number at
//! the next look, at a moment when the operator is setting up.
//!
//! Two kinds of subject stay, because an operator's other words outrank
//! the area. One that is on air (protected) is never taken away under the
//! program, here as anywhere. One that is pinned was told never to
//! retire. Both are then subjects that the detector no longer finds, for
//! as long as they stay in the area: their trackers carry them, and the
//! store's clocks and the engine's vouching rule decide what becomes of
//! them, as for any subject the detector has gone silent on. A hidden
//! subject goes: it was kept so that its thing would not be admitted
//! again, and in an ignored area nothing is.
//!
//! The store acts once, on the boxes as they are when the areas are
//! marked. A subject that walks into an ignored area later is not retired
//! by that: it is followed until the detector's silence ends it, so
//! someone who steps off the stage for a moment keeps their number.
//!
//! # Invariants
//!
//! * A subject is retired by [`SubjectStore::ignore`] exactly when its
//!   box or its anchor lies in the areas ([`IgnoredAreas::ignores`]) and
//!   it is neither protected nor pinned; tracking or lost makes no
//!   difference.
//! * Each retired subject gives [`StoreEvent::Retired`] with
//!   [`RetireReason::Ignored`], after a
//!   [`StoreEvent::NeedsTrackerStop`] if its tracker ran, in the order of
//!   the subjects' ids.
//! * Without areas nothing is retired, and a second call with the same
//!   areas retires nothing that the first left.

use ac_core::{IgnoredAreas, SubjectId};

use super::SubjectStore;
use crate::event::{RetireReason, StoreEvent};

impl SubjectStore {
    /// Retires the subjects that lie in `areas`, which the operator has
    /// just marked to ignore, but for those on air and those pinned; see
    /// the module docs.
    pub fn ignore(&mut self, areas: &IgnoredAreas) -> Vec<StoreEvent> {
        let mut events = Vec::new();
        let mut gone: Vec<SubjectId> = self
            .subjects
            .values()
            .filter(|r| !r.protected && !r.subject.pinned)
            .filter(|r| areas.ignores(&r.subject.bbox) || areas.ignores(&r.anchor()))
            .map(|r| r.subject.id)
            .collect();
        gone.sort();
        for id in gone {
            self.retire(id, RetireReason::Ignored, &mut events);
        }
        events
    }
}

#[cfg(test)]
mod tests;
