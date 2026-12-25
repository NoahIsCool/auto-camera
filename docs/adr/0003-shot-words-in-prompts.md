# ADR 0003: Shot words in prompts

Status: Proposed (2026-10-15). Noah approves; until then this is the
default the code follows.

## Context

Noah, on why they chose SAM 3 and what the prompts are for:

> "I liked that it took arbitrary input prompts. This is why I chose SAM 3.
> Also, part of that was to zoom in to the upper body, so we can say
> "speaker upper body". There are ways that we can hack that behavior that
> to other single token models, but that doesn't generalize to objects, or
> give the option for different types of shots."

A prompt like "speaker upper body" asks two questions at once: *who* to
frame ("speaker") and *what shot* to make ("upper body"). No model answers
both (`/mnt/project-files/research/model-picker-design.md` §1, §2, all
measured on Noah's rehearsal footage):

- SAM 3.1 returned no detections for "speaker upper body", even at a 0.2
  threshold; "a person speaking" found the speaker in 10 of 20 labelled
  frames with no false subjects.
- OWLv2 boxes the objects a prompt names, never shots, and to it the bare
  word "speaker" most likely means a loudspeaker (inferred).

Framing had a matching bug. Since commit `079f635` the OWLv2 people-first
matcher returns whole-person boxes, but `ac_framing::compose` sized every
shot as `box.h / fill` with fills tuned on upper-body boxes. For a person
half the frame high, "Close" came out 0.54 of the frame high: a full-length
shot (design §4.5).

The spec asks for both halves: prompt feedback so wording issues show up
(M2) and framing presets for people (MS / MCU / CU) with headroom (M7, with
the C.4 headroom bands). Shot words in prompts are not yet in the spec; the
design proposes adding them to M2 and cut lines from the head to M7 (§4.9).
This ADR records that proposal for Noah.

## Decision

**The operator's prompt is not the detector's prompt.** A pure parser in
`ac-core` (`parse_prompt`) splits each prompt into a subject, the phrase the
detector receives, the shot sizes its shot words name and a basis (person
or object). It runs once, when a query is created (config load or the
`AddQuery` command); the query keeps the operator's text for display and
the parse for everything else (`ac_engine::queries`).

### Vocabulary, as data

The words are a `Lexicon`, built in and extendable from a studio's
`[lexicon]` table (an entry with the key of a built-in one replaces it).
Every entry is a proposal until Noah confirms it:

| Shot words | Sizes |
|---|---|
| close, close-up, CU, head and shoulders, headshot, tight, face | Close |
| medium close, medium close-up, MCU, chest up, bust | Medium close |
| medium, mid shot, MS, waist up | Medium |
| upper body, half body | Medium **and** Medium close (default until Noah picks, design §8 item 6) |
| full, full body, full length, head to toe, long shot, FS | Full |
| wide, after a subject only ("drummer wide") | Full, for now |

"wide" should frame the subject together with its attached objects (spec
V4, "drum kit with drummer's head"); that needs attachment boxes and is
later work, and the operator is told so whenever the word is used. The
camera's own wide shot stays each source's Wide.

Role words are rewritten only when they are the whole subject: speaker,
pastor and preacher become "a person speaking", guitarist "a person playing
guitar", drummer "a person playing drums", singer "a person singing". "bass
guitarist" is sent as typed. "a person speaking" found the speaker on SAM
3.1 (10 of 20 frames, no false subjects). On OWLv2 (benchmark B0:
people-first, the described-person route at the 0.15 person threshold) it
found the speaker in 20 of 20 frames, with 300 false boxes on the 40
labelled frames: it picks everyone, because OWLv2 sees people and objects,
not actions. "a person playing guitar" is measured on both models, "a person
playing drums" on OWLv2 (20 of 20, no false boxes), "a person singing" on
neither.

Each role entry carries a `needs` tag, `action` or `object` (design §4.2):
speaker, pastor, preacher and singer need an action, guitarist and drummer
an object (their instrument, which people-first matching asks for). A prompt
rewritten to an action role carries a notice: OWLv2 gives every person
(photos on the screen included) that query's shots, so the operator takes
the speaker's shot by hand. The design asks for the warning only when the
chosen model lacks the capability (§4.2), read from what the detector
declares (Phase 2, "Capability contract"). That contract is not built, so
the engine reads the one capability it needs from the detector's kind
(`DetectorSettings::sees_actions`): the sidecar, SAM 3.1, sees actions;
OWLv2 and the synthetic detector do not. The parser adds the notice
whatever the detector, and the engine drops it, for the form, the window
and the headless summary alike, when the detector sees actions. A
`[lexicon]` role that replaces a built-in one replaces its tag too; a
studio's entry without `needs` draws no notice.

Person words name one person. A subject whose head noun is a person or role
word has the person basis; every other subject is an object.

Update (2026-12-21): the basis is more than a framing hint. Since the
engine tells detectors each query's basis (see Framing), a person noun the
lexicon did not list was found and framed as a thing: for "host close-up"
people-first OWLv2 returned the box it drew for "host", marked as an object
and scaled, not the host's whole box cut at the shoulders. The built-in list
(`ac_core::lexicon`, the `people` table) now covers the people of a service,
a concert, a talk and a play: host, MC, minister, reader, bride, violinist,
dancer, panelist and about a hundred more. Three rules say what belongs in
it. A plural is people, each a subject of their own ("dancers", "children").
A group noun is an object ("choir", "band", "audience", "crowd",
"congregation", "orchestra"): it is one box around many people, framed
whole, where the person basis would hand the group's box to one member and
cut it at body lines. A noun that also names a thing on stage stays a thing
("bass", "chair"), and so does "baby", who is usually inside the box of
whoever carries them. A studio adds a noun the list leaves out with
`person_words`.

None of the new nouns is benchmarked. The detector is asked for the noun as
typed, and OWLv2 sees people and objects, not roles: a noun with nothing to
see ("host", "guest") may match several people or all of them, as an action
role does, without that role's notice. On people-first OWLv2 a prompt that
is nothing but a person noun ("a host", "the bride") is now a described
person, thresholded on the person scale (0.15) like "a woman". It used to be
its own object at 0.3, which a description of a person seldom reaches: OWLv2
scores a named object 0.6 to 0.75 and anything describing a person 0.15 to
0.3. A longer phrase around a noun the matcher does not know ("worship
leader", "bass player") is still its own object at 0.3, since its other
words may name something to see. Both choices follow from the two score
scales, not from a benchmark of these nouns (item 9 below).

### Grammar

Shot words count at the end of a prompt, at its start ("close-up of the
guitar", "tight on the drummer"), and right after a possessive ("speaker's
upper body"), ignoring case, hyphens, spaces inside a phrase and typographic
apostrophes, singular or with an "s" plural ("close-ups", "headshots"; not
"es", so "pool cues" holds no "CU"); the longest phrase wins. Separators,
brackets and quotes left where shot words were cut off are trimmed, so
`guitar "close-up"` sends "guitar". A shot word right after an article or
preposition is a noun ("a face"). A prompt that is only shot words
("close-up", "upper body") is invalid: config load and `AddQuery` refuse it
with the parser's reason, which suggests "the face" or literal mode to look
for the thing itself, and the window disables Add. `literal = true` (a
query's config key, a command flag, a checkbox in the window) sends the text
as typed.

Some shot words are everyday words too, marked in the lexicon (`also =
"modifier"` or `"noun"`). The parser still reads them as shot sizes, but
adds a notice pointing at literal mode where the everyday reading is likely:
a modifier at the start right before the subject ("full band", "close
friend of the speaker", "tight end", "Ms Smith close-up"), a noun at the end
right after a word that is not a person ("a rock face", "marble bust"), and
a modifier at the end right after an "-ing" word ("a man standing close").

### Presets

First rule that applies: explicit presets (a query's `presets`, the
window's ticked sizes) always win; else one standard preset per shot size
named, in typed order; else medium and close, as before. Prompts without
shot or role words therefore keep their detector phrase and presets (their
framing can still change; see Framing).

Because role words collapse different prompts into one detector phrase
("speaker upper body" and "speaker close-up" both ask for "a person
speaking"), two queries often find the same person, and the subject store
makes them one subject answering both (an alias). That subject gets the
shots of every query it answers, the primary query's first, de-duplicated by
preset id (design §4.4, rule 7), each named after its own query ("Speaker
tight 1 Close"), so typing one query per shot works.

Update (2026-12-24, its numbers of 2026-12-25): "every query it answers"
gave too much, because one box is all an alias takes. A single pass that
boxed the wrong person under "guitarist" left that person with a
"Guitarist 2 Close" for as long as they were a subject, and a speaker who
played one song kept the guitarist's shots for good. A subject still
answers a second query from that query's first box, for matching. Its
shots are now those of its primary query and of each alias that two looks
of the detector have found it under, with fewer than eight looks between
them, until 120 looks running find it without
(`ac_subjects::shot_queries`). A look is one whole answer of the detector
about a newer frame, and only the looks that find the subject count, so a
second query's shots come one look after the first's. A shot on program or
preview keeps its id and its name whatever the looks say, until its
subject leaves the air. And when the primary query is removed, the alias
that takes its place is one that makes shots, or else one found a moment
ago; never one whose prompt has stopped finding the subject.

Starting is quick and stopping slow on purpose. An alias's shots are
listed after its subject's own, so every tile after them moves when they
come and when they go, and the number keys with it: a shot that goes and
comes back is worse for the operator than one that lingers. The numbers
were read against the detection logs of three recorded stage clips of
five minutes each. Two looks within eight refuse every lone box there.
To stop after eight looks, as this update first had it, was too soon: a
prompt that boxed another prompt's subject on a third of the looks would
have earned its shots and lost them again six times in five minutes. The
longest pause of a prompt that kept coming back to a subject was 74 looks,
so the shots now go after 120, two minutes at one look a second, and on
those clips none goes and comes back. What stays as it was: a prompt that
boxes a subject wrongly but regularly still gets its shots there, once,
and keeps them. No count of looks tells a wrong prompt that hits on a
third of them from a right one with poor recall (item 8 below).

### Framing

A subject's shots are cut at body lines only when its query's basis is a
person (the head noun is a person or role word) **and** the detector marked
the box a whole person (`Extent::Person`: OWL people-first output, scripts
standing in for people). Then, with the head height taken from a 7.5-head
canon of an untruncated box (no head detector yet):

```text
crown = box top        cut = crown + heads(size) * head        heads: Close 1.6, MCU 2.3, MS 3, Full 7.5
h = (cut - crown) / (1 - headroom)                             top = crown - headroom * h
```

An untruncated box is always measured on its own proportions, so Full is
the whole box. A box that touches the top or bottom edge of the source, or
is too squat in pixels for a standing body, falls back to the fill rule
unless the shot remembers a head height from an earlier untruncated box;
then its head is the larger of the remembered one and the box height over
7.5, because the visible part of a body bounds the whole from below. Each
shot's framer owns that memory and is its only writer: smoothed with a 5 s
half-life over untruncated boxes, raised (never lowered) toward the visible
bound by truncated ones. A lectern hiding the legs therefore keeps the zoom,
and a person who walks toward the camera until their feet leave the picture
is not sized by the smaller head they had further away. Every other subject
keeps the fill rule, unchanged.

A shot the preset's zoom ceiling keeps from its size is drawn at the
ceiling and marked: a LIMITED badge on its multiview tile (never in the
caption, which a narrow tile clips), "Close (limited)" on the monitors and
in the director's suggestion, and a flag in the headless summary. The
verdict has 5% hysteresis, so tracker jitter near the ceiling does not make
the mark flicker. When two sizes of one subject are both drawn at the
ceiling and look alike, the tighter one's hover text says which shot it
matches, and the headless summary gives that shot's id (`same_picture_as`).

A shot keeps the basis of the query that asked for it. While its subject is
on program or preview, removing that query (the subject becomes an orphan)
or promoting an alias with another basis never changes how the shot on air
is measured; once off air, it follows its current query.

Update (2026-12-22): on real footage a person the frame cut at the knees,
in a box that ended 1.5% above the bottom edge, passed as a whole standing
body. The head measured on the visible part was a quarter too small, so
Medium and Medium close stayed at the 4x ceiling, marked LIMITED, for as
long as the person stood there. Three things follow.

- A box now counts as cut by the frame when it reaches into the bottom 3%
  of the source; the top band stays 1%. A person the frame cuts who was
  never seen whole is therefore framed by the fill rule, looser than the
  size's name. A whole person whose feet are in the band is framed as
  before once the shot remembers them.
- The head memory is an average of the untruncated boxes, each weighted by
  the time it was seen: a plain average while the memory is young, the 5 s
  half-life once it holds more than about 7 s of them. A first box counts
  for no more than any other, and a memory made by one box is all but
  replaced by the next second of whole boxes, up or down. Truncated boxes
  still only raise it.
- The box's width is not used. A bound such as "the head is at least the
  pixel width over 2.5" enlarges the head of five of the eight whole-person
  boxes in the tests, by 7% to 42%, because a box is as wide as the pose
  (arms out, a guitar), and it would make the zoom follow gestures. The
  largest bound that changes no box passing as a standing body cannot bind
  on such a box, cut at the knees or not.

What remains: a body cut by something on the stage, or by the frame with
its box ending above the band, still measures a head too small, and a
memory made by one such box stands while only truncated boxes follow. Both
wait for a head source.

Update (2026-12-24): a person the bottom of the picture cuts is never seen
whole, so nothing is measured or remembered, and the fill rule framed the
whole visible body at every size. On the speaker of the Mac run of
2026-10-24, cut at about the knees in a box 0.35 of the frame high, the
Close was 0.38 of the frame high with the head 8% down, and the Medium 0.58
high with the head 40% down. Draft pull request #6 answered this with an
assumed head. That rule is now here, on the bands and the memory of
2026-12-22 instead of the draft's own.

- A person box that reaches into the bottom 3% band, with nothing measured
  or remembered, is read as showing `V` head heights from the crown down:
  3 (crown to waist) when it is tall enough in pixels to stand, and
  `clamp(1.875 * pixel aspect, 1.6, 3)` when it is squat. Close, Medium
  close and Medium are cut from the crown on the head `b.h / V`, never
  below the box. On that speaker: Close at the 4x ceiling (marked
  limited), Medium close 0.285 and Medium 0.38 of the frame high, the crown
  at each preset's headroom. Full keeps the fill rule: its cut line, the
  feet, is outside the picture.
- The order is measured, remembered, assumed, fill rule. A lectern, and a
  whole person whose feet reach into the band, are framed as before.
- The shot's memory averages `V` over the boxes that can be guessed (cut by
  the bottom band, crown clear of the top band, clear of 1% at either
  side) with the weights of the head: a first box counts for no more than
  any other, and a second with the arms out moves an old count an eighth
  of the way. The stored count frames every box of the shot that the
  bottom cuts, so a walk to the side of the picture or a crown bobbing at
  its top keeps one rule.
- The draft tested the bottom edge at 1% and widened it to 3% only after a
  first box at the edge, so the box of the 2026-12-22 update, ending 1.5%
  short, passed as a whole body from a shot's first frame; and it seeded
  `V` from the first box under the 5 s half-life alone. Neither is carried
  over.

What remains: the assumed head is bounded, not right. A person cut at the
knees shows more than crown to waist, so their shots come out looser than
their sizes, never tighter; a chest-up box in profile, narrower than its
shoulders, comes out tighter. The constants are inferred and have not been
seen on footage. And a remembered head still comes first: the memory made
by one box ending above the band (above) sizes the cut boxes that follow.

An object prompt keeps the fill rule even when people-first matching
answers it with the person holding the object: "guitar close-up" frames the
guitarist's whole box with the fill rule, as before this change, rather
than their head. Framing the guitar itself needs its box attached to the
subject (design §4.2), which is later work.

Update (2026-12-20): the engine now tells the detector each query's basis,
and people-first OWLv2 answers an object query with the object's own boxes
(`ac_vision::matching`), as design §4.2 has it. "guitar close-up" frames
the guitar, and a guitar on its stand or a lectern on an empty stage is
found with nobody at it; on the real stage, object prompts found nothing
until someone stood at the object. Item 6 below is settled by this.

Update (2026-12-21): an object's own box and a person's box can nearly
coincide (a drum kit and its drummer, a piano and its player). The subject
store used to make the second one found an alias of the first, on overlap
alone, so the kit never had a subject of its own, and on a pass that missed
the drummer the kit's box was applied to the drummer's subject. A detection
whose extent differs from a subject's is now a different entity: "drum kit"
and "drummer" are two subjects with their own shots, the kit's framed with
the fill rule and the drummer's at body lines. Aliases still join prompts
that box the same kind of thing ("speaker upper body" and "speaker
close-up").

### Feedback

The operator window shows a live parse line under the prompt ("Detector
sees: a person speaking · Framing: Medium, Medium close (person)") with the
parser's notices (an action role's among them, unless the detector sees
actions), and its size checkboxes follow the parse until the operator
touches one. Each live query shows what its detector is asked for, with the
notices in its hover text. The headless summary reports the parse of every
query, notices included.

## Consequences

- Prompts stay free text, as Noah wants, and shot words work on any
  subject, person or object; adding a model later (SAM 3.1, design Phase 2)
  changes what reads the detector phrase, not the parser.
- On whole people, shots now mean their size: Close is head and shoulders.
  Distant people need more zoom than the 4x ceiling allows (a CU of a person
  half the frame high needs about 9x), so many such shots are labelled
  limited instead of passed off as close-ups. Which sizes each camera can
  really deliver is benchmark B6.
- Head geometry is a body-proportion estimate. Raised hands or a guitar
  headstock above the head move the crown; a seated drummer or a lectern
  makes boxes look truncated. A head source (an OWLv2 head query, SAM masks
  or pose; design §4.5) replaces it later without changing this decision.
- The parser is a heuristic. Known misreadings follow the table as written,
  each now with a notice that points at `literal = true`, the escape hatch:
  a leading "ms" ("Ms Smith close-up" asks for Medium and Close of "Smith"),
  "close friend of the speaker" (Close of "friend of the speaker"), "full
  band" and "full choir" (Full of "band", "choir"), "tight end" (Close of
  "end"), "marble bust" (Medium close of "marble"), "a rock face" (Close of
  "a rock") and "a man standing close" (Close of "a man standing").
- A config that loaded before this change can now be refused at startup:
  a `[[queries]]` prompt that is only a shot word ("face", "bust",
  "headshot") is invalid even when the query lists explicit presets. Write
  "the face" or set `literal = true` to keep looking for the thing itself.
- Prompts without shot or role words keep their detector phrase and presets,
  but those that name a person ("person", "a person playing guitar") are now
  cut at body lines when the detector returns whole people (OWLv2
  people-first), so their shots change size and some are marked limited.
  On a guitarist half the frame high, `config/file-source.example.toml`'s
  Full goes from the wide to a 1.8x crop, and its 6x Tight, which needs
  about 9x, is now drawn at the ceiling and marked.
- The design document numbers "Model lanes and capabilities" as ADR 0003;
  that ADR takes the next free number when it is written.

### For Noah to approve

1. The shot-word table above, and "upper body" giving both Medium and
   Medium close. On a person too far away for the 4x ceiling (half the
   frame high or less), Medium needs about 4.6x and Medium close about
   6.1x, so both are drawn at the ceiling and look the same apart from
   their headroom: two tiles and two shortcut slots for one picture, both
   marked limited, the tighter one saying which shot it matches. Choosing
   one of the two for "upper body" avoids that.
2. The role lexicon, each entry a hypothesis until benchmarked, and each
   tagged with what it needs. OWLv2 cannot carry the Speaker (B0: "a person
   speaking" picks every person), so an action role's notice tells the
   operator to take the speaker's shot by hand, on every detector but the
   sidecar (SAM 3.1), which sees actions.
3. Explicit presets winning over shot words.
4. "wide" giving a Full shot until the kit-inclusive version exists.
5. Adding shot words in prompts to spec M2 and cut lines from the head to
   M7.
6. Object prompts answered by a person keep the fill rule on the person's
   box until attachment boxes exist. Design §4.2 frames "guitar close-up"
   on the guitar's own box; people-first OWLv2 returns the guitarist
   instead, and the fill rule then makes that "Close" the player's full
   length. Such shots are not marked: marking them (as limited, or as
   approximate) is an option.
7. Refusing a prompt that is only shot words even when the query lists
   explicit presets (the compatibility break above), rather than reading it
   as the thing to look for.
8. A subject found by several queries getting the shots of all of them,
   each named after its query. Since the update of 2026-12-24 under
   Presets: a second query's shots only from the second look that finds
   the subject under it, within eight looks of the first, and no longer
   once 120 looks running have found the subject without it. The
   three numbers are for approval, and so is leaving the shots of a
   prompt that is wrong on a third of the looks as they are.
9. The built-in person words and their rules: plurals are people, group
   nouns and nouns that also name a thing are objects. And, once measured
   on footage, the thresholds: a bare person noun ("host", "bassist") on
   OWLv2 takes the person threshold and a longer phrase ("worship leader",
   "bass player") the object threshold; either may be better served by a
   role with a benchmarked phrase.
10. The assumed head for a person the bottom of the picture cuts (update of
    2026-12-24): reading such a box as crown to waist, 3 head heights, and
    a squat one as fewer by its pixel aspect (times 1.875, down to 1.6);
    the 1% side margin; Full keeping the fill rule; and a remembered head
    always coming first. None of these numbers has been seen on footage.
