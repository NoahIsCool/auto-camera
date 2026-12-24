//! Which of a subject's queries make its shots: an alias has to be found
//! twice, and to go on being found.
//!
//! # Theory
//!
//! A subject answers a second prompt, through an alias, from the first
//! box of that prompt that shows the same thing ([`crate::associate`],
//! phase 4), and answers it until the prompt is removed. For matching
//! that is right, and it stays as it is: a box of another prompt on a
//! subject is that subject seen again, and a store that forgot the alias
//! would make a twin of the next such box.
//!
//! It was wrong for what the operator is shown. The engine gave a subject
//! the shots of every query it answered, each named after its query, and
//! one box is all an alias takes:
//!
//! * A detector that matches people first answers "guitarist" with one of
//!   the people it found, and a look may pick the wrong one. A listener
//!   boxed that way once had a "Guitarist 2 Close" beside their own shots
//!   from then on, for as long as they were a subject.
//! * A speaker who played the guitar for one song kept the guitarist's
//!   shots long after putting it down, because nothing ends an alias.
//! * When the operator then removed the speaker prompt, that subject
//!   became a guitarist altogether: the first alias took the place of the
//!   primary query, whatever had made it.
//!
//! One box is a claim, as one look is for a subject ([`crate::record`],
//! "Confirmed"). So the record counts, for each alias, the looks that
//! found the subject under it, and [`SubjectRecord::shot_queries`] lists
//! the queries that have earned their shots. The engine plans a subject's
//! shots from that list. Matching reads [`SubjectRecord::queries`] and
//! [`SubjectRecord::answers`], as before, and nothing in the phases of
//! [`crate::associate`] asks which query makes shots.
//!
//! # The rule
//!
//! * The **primary query** always makes shots.
//! * An **alias makes shots** once [`SHOT_LOOKS`] looks have found the
//!   subject under it.
//! * It is **stale**, and makes none, once [`STALE_LOOKS`] looks running
//!   have found the subject, and not under it. From then on it has to be
//!   found [`SHOT_LOOKS`] times again.
//!
//! # What is counted
//!
//! Looks, as the store numbers them ([`crate::associate`], "Batches are
//! also counted as looks"), and of those only the ones that found the
//! subject: a look counts for a subject when one of its boxes was that
//! subject's, whether it was applied to it or dropped as a second box of
//! a query it answers.
//!
//! * A look that finds nothing of the subject says nothing about its
//!   prompts. A guitarist who is lost behind a pillar for a minute comes
//!   back with the shots they had, and the look that finds them again,
//!   as a speaker only, is the first one without the guitar.
//! * Seconds are not counted. Cameras that take turns on one detector
//!   are each looked at every few seconds, and a limit in seconds that
//!   suits one look a second would end a prompt there after two or three
//!   looks without it.
//! * A further result about a look's frame is part of that look: an alias
//!   it finds was found by the look, and the look is counted once.
//! * A result about an older frame, arriving late, is no look. It can
//!   make an alias, which then waits for its first look like any other;
//!   it neither finds an alias nor counts against one.
//! * Several boxes of one prompt on the subject in one look are one
//!   sighting.
//! * Hiding, pinning and being on air change nothing here: the looks are
//!   counted alike for every subject, and what a subject on air keeps is
//!   the engine's business ("On air" below).
//!
//! # The numbers
//!
//! [`SHOT_LOOKS`] is 2: the smallest number that one stray box cannot
//! reach, and the measure the store already has for a subject, which its
//! second look confirms. It costs one look: at one look a second, a
//! second prompt's shots come a second after the subject's own. The two
//! looks need not follow each other, only lie less than [`STALE_LOOKS`]
//! apart, so a prompt that finds its subject on every other look makes
//! its shots with the second of them and keeps them.
//!
//! [`STALE_LOOKS`] is 8. To stop is the worse mistake of the two: shots
//! that stop vanish from the multiview and come back as new ones two
//! looks later, while shots that stay too long cost a tile for a few
//! seconds. So it takes four times as many looks to stop as to start. A
//! prompt that misses its subject on a share `q` of the looks, at random,
//! misses it eight times running once in `(1 - q^8) / ((1 - q) q^8)`
//! looks on average. For one that finds its subject on three looks in
//! four that is once in 87,380 looks, a day at one look a second. For
//! one that finds it on every other look it is once in 510, eight and a
//! half minutes: a prompt as unsure as that loses its shots now and then.
//! At one look a second the shots of a prompt that has moved on leave
//! eight seconds later.
//!
//! Both numbers are reasoned, not measured: neither has been tuned on
//! footage. They are constants, like the store's other counts of looks
//! ([`crate::associate::bystanders::STEADY_LOOKS`],
//! [`crate::associate::given_up::PROOF_LOOKS`]), not configuration.
//!
//! # Promotion
//!
//! When the operator removes a subject's primary query, an alias takes
//! its place ([`SubjectStore::remove_query`](crate::SubjectStore::remove_query)),
//! and as the primary query it makes shots whatever the looks said. So
//! the looks choose it ([`SubjectRecord::promote_alias`]):
//!
//! 1. the first alias, in sorted order, that makes shots;
//! 2. failing that, the first that is not stale: one look found it a
//!    moment ago, and the prompt may be about to earn its shots. Without
//!    this, an operator who replaces a prompt by adding the new one and
//!    removing the old a second later would have the subject retired and
//!    admitted again under a new number.
//! 3. A stale alias is never promoted. Its prompt has stopped finding the
//!    subject, so the subject is one that only the removed query matched:
//!    it goes with that query (or is kept as an orphan while it is on
//!    air), as if it had no alias.
//!
//! # On air
//!
//! A subject on program or preview keeps every shot it has, under the
//! name it has, until it leaves the air: the engine sees to that, because
//! it owns the shots (`ac-engine`, the core's shot planning). This list
//! does not wait for it. An alias of a subject on air goes stale like any
//! other, and its shots go when the subject leaves the air.
//!
//! # Limits
//!
//! * The primary query is outside the rule. A subject that a stray box
//!   *admitted* keeps that prompt's name and shots for as long as another
//!   prompt keeps finding it: a speaker whom the guitarist prompt boxed
//!   first is "Guitarist 3" until they are retired. Changing a subject's
//!   primary query would change what it is matched by first, the scores
//!   it defends and the director's priority, and is not done here.
//! * Two stray boxes of one prompt on one subject, less than
//!   [`STALE_LOOKS`] looks apart, make that prompt's shots, for
//!   [`STALE_LOOKS`] looks at least.
//! * A prompt that finds its subject less often than one look in
//!   [`STALE_LOOKS`] never makes shots for it. One that finds it at
//!   about that rate, irregularly, gains and loses them.
//! * The count belongs to the subject. A subject that is retired and
//!   admitted again starts over, as does a prompt that was removed and
//!   added again.
//!
//! # Invariants
//!
//! * [`SubjectRecord::shot_queries`] is [`SubjectRecord::queries`] with
//!   some aliases left out: the primary query first, always, then aliases
//!   in sorted order.
//! * An alias that makes shots was found by at least [`SHOT_LOOKS`]
//!   looks, the newest of them fewer than [`STALE_LOOKS`] counted looks
//!   ago.
//! * No look is counted twice for a subject, and none that had no box of
//!   it. A result about an older frame counts for nothing, and so would
//!   a look numbered below one already counted: the store's looks only
//!   go up.
//! * Only a detection batch changes which aliases make shots. A tick, a
//!   tracker's report, a pin, hiding and protection never do, and
//!   removing a query only takes its alias away or promotes one. No
//!   event reports the change ([`crate::StoreEvent::QueriesChanged`] is
//!   about the queries a subject answers): whoever plans shots reads the
//!   list again after each batch.
//! * The store keeps what the looks said for every alias it makes, and
//!   forgets it with the alias: when its query is removed, or becomes the
//!   primary query.
//! * Deterministic: the same calls give the same list.

use std::collections::BTreeMap;

use ac_core::QueryId;

use crate::record::SubjectRecord;

/// Looks that must have found a subject under an alias before the alias
/// makes shots: one box is a claim (module docs, "The numbers").
pub const SHOT_LOOKS: u32 = 2;

/// Looks running that found a subject, and not under an alias, after
/// which the alias is stale and makes no shots (module docs, "The
/// numbers").
pub const STALE_LOOKS: u32 = 8;

/// What the looks said of one alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sightings {
    /// The number of the newest look that found the subject under the
    /// alias; zero while none has.
    look: u64,
    /// [`AliasLooks::counted`] as it was after that look: the looks
    /// counted since found the subject without the alias. While no look
    /// has found the alias, the count as it was when the alias was made.
    at: u64,
    /// Looks that found the subject under the alias, up to
    /// [`SHOT_LOOKS`]. A sighting after the alias went stale starts the
    /// count again, at one.
    count: u32,
}

/// What the looks said of each alias of one subject; see the module
/// docs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AliasLooks {
    /// The number of the newest look counted; zero while none was.
    newest: u64,
    /// How many looks have been counted: every look with a box of the
    /// subject, once.
    counted: u64,
    /// The sightings of each alias. The store makes an entry with every
    /// alias; an alias without one (set by hand) was never found.
    seen: BTreeMap<QueryId, Sightings>,
}

impl AliasLooks {
    /// Counts the look numbered `look`, the newest counted or a later
    /// one, as a look that found the subject. A further box of the newest
    /// look counted changes nothing.
    fn count(&mut self, look: u64) {
        if look > self.newest {
            self.newest = look;
            self.counted += 1;
        }
    }

    /// The looks counted since the newest one that found the alias of
    /// `seen`, or since that alias was made.
    fn without(&self, seen: &Sightings) -> u64 {
        self.counted.saturating_sub(seen.at)
    }

    /// True when `alias` is stale: [`STALE_LOOKS`] looks or more have
    /// been counted since the newest that found it.
    fn is_stale(&self, alias: &QueryId) -> bool {
        let seen = self.seen.get(alias);
        seen.is_some_and(|s| self.without(s) >= u64::from(STALE_LOOKS))
    }

    /// True when `alias` makes shots: [`SHOT_LOOKS`] looks found it, and
    /// it is not stale.
    fn makes_shots(&self, alias: &QueryId) -> bool {
        let seen = self.seen.get(alias);
        seen.is_some_and(|s| s.count >= SHOT_LOOKS && self.without(s) < u64::from(STALE_LOOKS))
    }

    /// Records that a box of `alias` was the subject's: in the look
    /// numbered `look`, which [`Self::count`] has counted, or, with no
    /// look, in a result about an older frame, which makes the entry of a
    /// new alias and nothing else.
    fn sighting(&mut self, alias: &QueryId, look: Option<u64>) {
        // The looks counted before this one. A late result is after all
        // of them.
        let before = self.counted.saturating_sub(u64::from(look.is_some()));
        let seen = self.seen.entry(alias.clone()).or_insert(Sightings {
            look: 0,
            at: before,
            count: 0,
        });
        let Some(look) = look.filter(|&look| look != seen.look) else {
            // No look, or a further box of one that found the alias.
            return;
        };
        let stale = before.saturating_sub(seen.at) >= u64::from(STALE_LOOKS);
        seen.count = if stale {
            1
        } else {
            (seen.count + 1).min(SHOT_LOOKS)
        };
        (seen.look, seen.at) = (look, self.counted);
    }
}

impl SubjectRecord {
    /// The queries whose presets make the subject's shots: the primary
    /// query, then, in sorted order, each alias that at least
    /// [`SHOT_LOOKS`] looks found the subject under, the newest of them
    /// fewer than [`STALE_LOOKS`] looks ago (module docs, "The rule").
    /// Changes only with a detection batch or the removal of a query.
    pub fn shot_queries(&self) -> impl Iterator<Item = &QueryId> {
        let looks = &self.alias_looks;
        let aliases = self.aliases.iter().filter(|a| looks.makes_shots(a));
        std::iter::once(&self.subject.query).chain(aliases)
    }

    /// Records that a box of `query`, one the subject answers, was the
    /// subject's: in the look numbered `look`, or, with no look, in a
    /// result about an older frame (module docs, "What is counted").
    /// Every such box of a batch is reported, in any order. The store's
    /// looks are numbered from one and only go up, so a look numbered
    /// zero, or below one already counted, is taken for no look.
    pub(crate) fn found_under(&mut self, query: &QueryId, look: Option<u64>) {
        let look = look.filter(|&look| look > 0 && look >= self.alias_looks.newest);
        if let Some(look) = look {
            self.alias_looks.count(look);
        }
        // The primary query makes shots whatever the looks say.
        if self.aliases.contains(query) {
            self.alias_looks.sighting(query, look);
        }
    }

    /// Takes `query` out of the aliases, with what the looks said of it.
    /// True when it was one.
    pub(crate) fn forget_alias(&mut self, query: &QueryId) -> bool {
        self.alias_looks.seen.remove(query);
        self.aliases.remove(query)
    }

    /// Makes an alias the primary query, in place of one that was
    /// removed: the first that makes shots, or else the first that is not
    /// stale (module docs, "Promotion"). False, and nothing changes, when
    /// there is none: every alias is stale, or the subject has no alias.
    pub(crate) fn promote_alias(&mut self) -> bool {
        let looks = &self.alias_looks;
        let heir = (self.aliases.iter().find(|a| looks.makes_shots(a)))
            .or_else(|| self.aliases.iter().find(|a| !looks.is_stale(a)))
            .cloned();
        let Some(heir) = heir else {
            return false;
        };
        self.forget_alias(&heir);
        self.subject.query = heir;
        true
    }
}

#[cfg(test)]
mod tests;
