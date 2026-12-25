# Prompts

A prompt says who or what to frame, and may also say what shots to make
([ADR 0003](adr/0003-shot-words-in-prompts.md), proposed). The prompt
is read once, when the query is created, and the detector never sees the
operator's text, only what the parser makes of it:

| Prompt | Detector sees | Framing |
|---|---|---|
| `speaker upper body` | a person speaking | Medium, Medium close (person) |
| `speaker's upper body at the lectern` | speaker at the lectern | Medium, Medium close (person) |
| `guitarist close-up` | a person playing guitar | Close (person) |
| `guitar close-up` | guitar | Close (object) |
| `drummer wide` | a person playing drums | Full (person) |
| `a person playing guitar` | a person playing guitar | the query's presets (person) |

- **Shot words** count at either end of the prompt or right after a
  possessive, in any case, with or without hyphens, singular or plural
  ("close-ups"): close, close-up, CU, head and shoulders, headshot, tight,
  face (Close); medium close, MCU, chest up, bust (Medium close); medium,
  mid shot, MS, waist up (Medium); upper body, half body (Medium and Medium
  close, until one is picked); full, full body, full length, head to toe,
  long shot, FS (Full); and "wide" after a subject (Full for now; framing
  the subject with its kit is later work). A prompt that is only shot words
  is refused: write "the face", or set `literal = true`, to look for a face
  itself. Where a shot word may be an everyday word ("full band", "a rock
  face", "Ms Smith") the parse says so; `literal = true` sends such a prompt
  as typed.
- **Role words** are rewritten when they are the whole subject: speaker,
  pastor and preacher become "a person speaking", guitarist "a person
  playing guitar", drummer "a person playing drums", singer "a person
  singing". Each is a hypothesis until it is benchmarked on footage.
  Speaking and singing are actions, which OWLv2 cannot see: every person
  gets such a query's shots, and the parse carries a notice saying to take
  the speaker's shot by hand. The sidecar (SAM 3.1) sees actions, so on it
  the notice is not shown.
- **Basis.** A subject whose head noun is a person or role word is framed
  as a person: on a whole-person box, shots are cut at body lines measured
  in head heights from the crown (Close at the shoulders, Medium at the
  waist), with the head estimated from body proportions. The built-in
  person words cover the people of a service, a concert, a talk or a play
  (host, MC, minister, bride, violinist, dancer, panelist and so on, with
  their plurals); add any other with `person_words` below. Anything else
  ("guitar close-up") is a thing and scales its own box. So is a group:
  "choir", "band" and "audience" are one box around many people, framed
  whole.
- **Presets.** A query's explicit `presets` always win over its shot words;
  with neither it gets medium and close. `literal = true` sends the prompt
  as typed. Prompts without shot or role words keep their detector phrase
  and presets; if they name a person and the detector returns whole people,
  their shots are now cut at body lines too, and may be marked limited.
- **One subject, several queries.** Prompts that ask the detector for the
  same thing ("speaker close-up" and "speaker wide" both ask for "a person
  speaking") find the same person, who becomes one subject answering both
  queries and gets the shots of both, each named after its query ("Speaker
  tight 1 Close"). The second query's shots come with the second detector
  pass that finds the person under it, within eight passes of the first,
  so one stray box of another prompt adds no shots. They go when 120
  passes running have found the person without that query (two minutes at
  one pass a second): late on purpose, because they are listed after the
  person's own shots, and the tiles after them, with their number keys,
  move when shots come or go. Only passes that find the person count. A
  shot on air keeps its name for as long as its query is there, also when
  that query stops finding the person or another one starts to, and it
  keeps how it is framed when its query is removed or replaced.
- **Lexicon.** The words are data. A `[lexicon]` table adds entries or
  replaces built-in ones: `roles = [{ word = "worship leader", phrase = "a
  person singing", needs = "action" }]` (`needs`, `action` or `object`, is
  optional; an action draws the notice unless the detector sees actions),
  `shots = [{ phrase = "upper body", sizes = ["medium"] }]`,
  `person_words = ["puppeteer"]`.
