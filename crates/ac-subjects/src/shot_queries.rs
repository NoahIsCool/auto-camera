//! Which of a subject's queries make its shots: an alias has to be found
//! twice to start, and is let go only long after it was last found.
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
//!   shots for good, because nothing ends an alias.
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
//! Starting and stopping are not the two sides of one test. To start, the
//! question is whether a box was a slip, and a second look answers it. To
//! stop is to clean up after a prompt that has moved on, and nothing
//! needs that to be quick, while stopping too soon costs the operator
//! more than stopping late: shots that go and come back change the shot
//! list under their hands (the tiles after them move up and back, and
//! the number keys with them), and shots that linger cost a tile. So the
//! bar to start is low, and the rule is slow to stop.
//!
//! # The rule
//!
//! * The **primary query** always makes shots.
//! * An alias **earns** its shots with [`SHOT_LOOKS`] looks that found the
//!   subject under it, with fewer than [`EARN_WITHIN`] looks between them
//!   that found the subject, and not under it. A first sighting is a
//!   claim that stands for that long; after that the next sighting is a
//!   first one again.
//! * It then **keeps** them, however seldom it is found, until
//!   [`STALE_LOOKS`] looks running have found the subject, and not under
//!   it. Then it is **stale**: it makes no shots, and has to earn them
//!   again.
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
//!   are each looked at every few seconds, and eight seconds to be found
//!   twice in would be two looks there.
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
//! second prompt's shots come a second after the subject's own.
//!
//! [`EARN_WITHIN`] is 8. The two looks need not follow each other, so a
//! prompt that finds its subject on every other look, or on one in five,
//! makes its shots with its second sighting, while two boxes a minute
//! apart are taken for two slips.
//!
//! [`STALE_LOOKS`] is 120: two minutes at one look a second, where a
//! subject that is lost is kept for 30 s
//! ([`StoreConfig::retire_after`](crate::StoreConfig::retire_after)), and
//! well past the longest pause of a prompt that was seen to keep coming
//! back to its subject (74 looks, below).
//!
//! The three are constants, like the store's other counts of looks
//! ([`crate::associate::bystanders::STEADY_LOOKS`],
//! [`crate::associate::given_up::PROOF_LOOKS`]), not configuration.
//!
//! ## What was measured
//!
//! The rule first had one number, 8, to earn within and to go stale
//! after. It was then held against the detection logs of three recorded
//! stage clips, five minutes each at about one look a second: for every
//! subject and every other prompt that boxed it, the looks that found the
//! subject, those of them with a box of that prompt on it (hits), and the
//! pauses, the looks running between two hits that found the subject
//! without one.
//!
//! * Lone hits (2 in 263 looks, 1 in 44, 1 in 248, and 3 in 289 with
//!   pauses of 16 and 190) never came twice within eight looks: two looks
//!   refuse them all.
//! * Prompts for what the subject is, in other words (a person who is the
//!   speaker), boxed it on 84% to 100% of the looks. Their pauses were
//!   mostly one look long, and six at the most.
//! * One prompt boxed two subjects on 54% of their looks, and came back
//!   after pauses of 22, 32, 35 and 74.
//! * A prompt that was wrong, and regularly: "guitarist" boxed the
//!   drummer on 89 of 276 looks, with pauses of 1 to 19 looks, six of
//!   them of 8 or more. With one number for both, the drummer earned the
//!   guitarist's shots once, then lost them and earned them again six
//!   times in five minutes.
//! * A prompt for a thing, "guitar", boxed people on a few looks: on 7 of
//!   99 (pauses of 5, 11, 14 and 15), on 3 of 24 and on 4 of 30, and in
//!   each of the three twice within eight.
//!
//! So 2 and 8 do to start what they were meant to, and 8 was wrong to
//! stop: it outlasts the pauses of a prompt that is right on most looks,
//! and not those of the prompt on the drummer, whose shots it took away
//! six times to give them back. No pause above reaches 120 but the one
//! of 190, between lone hits that had earned nothing: with
//! [`STALE_LOOKS`] at 120, nothing in these logs loses shots to get them
//! back.
//!
//! All of this is read off the sequences; what one number did to them
//! was worked out apart from this code. The drummer's sequence, in an
//! order made up to fit its pauses, is among this module's tests. None of
//! it was seen on the clips: every prompt of those studios asked for the
//! same presets, so an alias's shots had the ids of shots its subject
//! already had, and replays with and without the rule showed the same
//! shots.
//!
//! # Promotion
//!
//! When the operator removes a subject's primary query, an alias takes
//! its place ([`SubjectStore::remove_query`](crate::SubjectStore::remove_query)),
//! and as the primary query it makes shots whatever the looks said. So
//! the looks choose it ([`SubjectRecord::promote_alias`]):
//!
//! 1. the first alias, in sorted order, that makes shots (for as long as
//!    it keeps them: a speaker who put the guitar down a minute ago is
//!    the guitarist prompt's subject when the speaker prompt goes);
//! 2. failing that, the first whose claim stands: it has not earned its
//!    shots, and a look found it, or a box made it, fewer than
//!    [`EARN_WITHIN`] counted looks ago, so the prompt may be about to
//!    earn them. Without this, an operator who replaces a prompt by
//!    adding the new one and removing the old a second later would have
//!    the subject retired and admitted again under a new number.
//! 3. An alias that is stale, or whose claim has lapsed, is never
//!    promoted. Its prompt has stopped finding the subject, or never
//!    found it twice, so the subject is one that only the removed query
//!    matched: it goes with that query (or is kept as an orphan while it
//!    is on air), as if it had no alias.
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
//! * A prompt that boxes a subject wrongly but regularly still earns its
//!   shots, once, and keeps them, as before this rule: the drummer above,
//!   whom "guitarist" boxed on a third of the looks, and a person holding
//!   a guitar, whom "guitar" boxed on 7% of them and twice within
//!   [`EARN_WITHIN`]. No count of looks tells a wrong prompt that hits on
//!   30% of them from a right one with poor recall, and the operator
//!   asked for the prompt's shots, so the bar to start stays low. What
//!   the rule refuses is the lone box.
//! * Two stray boxes of one prompt on one subject, with fewer than
//!   [`EARN_WITHIN`] counted looks between them, make that prompt's
//!   shots, for [`STALE_LOOKS`] counted looks at least.
//! * A prompt that has moved on keeps its shots for [`STALE_LOOKS`]
//!   counted looks: the speaker who put the guitar down has the
//!   guitarist's shots for two more minutes at one look a second, and
//!   for as many looks at any other rate.
//! * A prompt whose sightings of a subject always lie [`EARN_WITHIN`]
//!   counted looks or more apart never makes shots for it.
//! * The primary query is outside the rule. A subject that a stray box
//!   *admitted* keeps that prompt's name and shots for as long as another
//!   prompt keeps finding it: a speaker whom the guitarist prompt boxed
//!   first is "Guitarist 3" until they are retired. Changing a subject's
//!   primary query would change what it is matched by first, the scores
//!   it defends and the director's priority, and is not done here.
//! * The count belongs to the subject. A subject that is retired and
//!   admitted again starts over, as does a prompt that was removed and
//!   added again.
//!
//! # Invariants
//!
//! * [`SubjectRecord::shot_queries`] is [`SubjectRecord::queries`] with
//!   some aliases left out: the primary query first, always, then aliases
//!   in sorted order.
//! * An alias that makes shots was found by two looks with fewer than
//!   [`EARN_WITHIN`] counted looks between them, and since the second of
//!   the two there have never been [`STALE_LOOKS`] counted looks running
//!   that did not find it.
//! * An alias that makes shots stops making them only with the counted
//!   look that is the [`STALE_LOOKS`]th running without it, or when its
//!   query is removed or becomes the primary query. A sighting never
//!   takes shots away.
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

/// How close together those looks must lie: fewer than this many looks
/// that found the subject, and not under the alias, between one and the
/// next. A first sighting is a claim that stands for as many (module
/// docs, "The numbers").
pub const EARN_WITHIN: u32 = 8;

/// Looks running that found a subject, and not under an alias that has
/// earned its shots, after which the alias is stale and makes none
/// (module docs, "The numbers").
pub const STALE_LOOKS: u32 = 120;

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
    /// Looks that found the subject under the alias, each fewer than
    /// [`EARN_WITHIN`] counted looks after the one before, up to
    /// [`SHOT_LOOKS`]: at that number the alias has earned its shots. A
    /// sighting after the claim lapsed, or after the alias went stale,
    /// starts the count again, at one.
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

    /// How many counted looks without it end what the alias of `seen`
    /// has: [`STALE_LOOKS`] the shots of one that has earned them,
    /// [`EARN_WITHIN`] the claim of one that has not.
    fn holds_for(seen: &Sightings) -> u64 {
        u64::from(if seen.count >= SHOT_LOOKS {
            STALE_LOOKS
        } else {
            EARN_WITHIN
        })
    }

    /// True when `alias` has lapsed: it earned its shots and is stale, or
    /// it has not earned them and its claim, from its one sighting or
    /// from the box that made it, stands no longer.
    fn has_lapsed(&self, alias: &QueryId) -> bool {
        let seen = self.seen.get(alias);
        seen.is_some_and(|s| self.without(s) >= Self::holds_for(s))
    }

    /// True when `alias` makes shots: it has earned them, and is not
    /// stale.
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
        // What the alias had may be over: then this sighting is a first
        // one. Otherwise it is one more, or one that keeps the shots.
        let lapsed = before.saturating_sub(seen.at) >= Self::holds_for(seen);
        seen.count = if lapsed {
            1
        } else {
            (seen.count + 1).min(SHOT_LOOKS)
        };
        (seen.look, seen.at) = (look, self.counted);
    }
}

impl SubjectRecord {
    /// The queries whose presets make the subject's shots: the primary
    /// query, then, in sorted order, each alias that has earned its shots
    /// and is not stale (module docs, "The rule"). Changes only with a
    /// detection batch or the removal of a query.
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
    /// removed: the first that makes shots, or else the first whose claim
    /// stands (module docs, "Promotion"). False, and nothing changes,
    /// when there is none: every alias has lapsed, or the subject has no
    /// alias.
    pub(crate) fn promote_alias(&mut self) -> bool {
        let looks = &self.alias_looks;
        let heir = (self.aliases.iter().find(|a| looks.makes_shots(a)))
            .or_else(|| self.aliases.iter().find(|a| !looks.has_lapsed(a)))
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
