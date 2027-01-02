# Handoff (temporary)

Updated 2027-01-02. Read `CLAUDE.md` first. The camera, CoreAudio timestamp
and drift-correction fixes of the 2026-11-01 handoff are merged, and their
physical-board validation remains open. Delete this temporary file when its
information has been absorbed into the normal project records.

## A press counts for the shot that was seen, 2027-01-02

A double click on a tile could put another shot on air. The multiview draws
the shots that exist, in the engine's order, as large as they all fit: a
subject that leaves takes its tiles out of the order and every later tile
stands a place earlier, a subject found on an earlier camera moves every
later tile on, and a count or a room that changes fits them all anew. egui
gives a click to the tile that it finds under the pointer, so the second
click of a double click went to whatever stood there by then, and "Cut now"
names the shot of the tile that took it. Reproduced before anything was
changed: nine tiles, a double click on the fifth, the subject of the fourth
leaving between the two clicks, and the window sent `CutTo` for another
shot. A single click or a number key within a hand's reach of such a move
staged another shot the same way, and Space after it cut to that shot: the
fence around Cut knows what the operator saw on preview, not what they saw
on a tile.

`ui/places.rs` keeps the layouts of the last moment (`MOMENT`, a quarter of
a second: about the time in which a hand on its way cannot be called back),
each with the room of the window that it was shown in. A press counts only
for a shot that stood at its place, or carried its number, through the whole
moment before it:

- A press is judged where and when its own button goes down
  (`Places::button`, `press::Aim`): at a tile whose shot stood there through
  the moment, at a place where a tile moved or went within it, at something
  that floats over the tiles (a menu, a question, a form), or beside them.
  egui names a tile when the button is let go, and the click counts if its
  press was aimed at that tile's shot.
- Neither instant is known exactly, so each is taken on its safe side. A
  layout is seen from the frame after the one that drew it, and a press is
  as old as the frame before the one that brought it. A window that stood
  still only lengthens the moment, and a console that has just opened takes
  no press for its tiles in its first moment.
- A number key counts for the shot that carried the number through the
  moment; a number whose tile has just gone counts for nothing.
- Space, Enter, CUT, AUTO and Accept within a moment of a press that did not
  count take nothing: "3, Space" was meant for the shot that 3 did not
  stage. A click on CUT, AUTO or Accept is judged by its press as well. A
  press that counts ends that wait if it was made after the press that did
  not count (`Places::misses`): a click whose button was down before a key
  did not count leaves the key's wait standing.
- A click that no tile answers did not count either, and is said and
  followed like one that a tile refused (`Places::drawn`): a press where a
  tile had just gone, or on a tile whose shot left while the button was down
  (egui forgets such a press).
- A change of the tiles' room is a move. An alarm that comes up over the
  status bar takes the foot of the list: a press there a moment later was
  aimed at a tile and lands on the alarm; and when the alarm goes, a press
  aimed at its Acknowledge lands on a tile. Both do nothing on the tiles.

Four things that egui does shape the rest, each reproduced in a window test
before it was closed.

egui counts the clicks that every button makes at one place as one row,
whatever took them. A double click on a button of a tile's menu (the first
click closes the menu, the second finds the tile under it) was "Cut now" for
that tile, a press of the wheel and a click the same, and a double click
half a second after a click only staged, as the third of a triple click. So
which click follows which is `Places`' own count of the primary button's
releases: the second click of a row on one tile cuts, if the click before it
was that tile's and counted. A click that follows one on something afloat
does nothing and nothing is said of it, nor of the clicks after it in that
row (it is the rest of a double click on the menu). One that follows a click
which did not count, or one aimed elsewhere, does nothing either, and each
such click is said and sets the wait anew: whoever presses again at once, as
the status bar asks, is told again, and a click on its own (three tenths of
a second after the last) is the operator's choice.

egui looks for the widget of every press that a frame brings where the
frame's last event left the pointer. A window that stood still while the
operator clicked and moved on (a busy machine) gave that click to whatever
the pointer came to: another tile, or CUT, which then put on air what
preview held before. So each press is aimed where its own button went down,
a click that egui reports on another tile is refused, and a click on CUT,
AUTO or Accept in a frame that brought a click whole and went on from it
takes nothing (`Told::astray`, `Places::take_clicked`).

egui reports one click a frame. Of "let go of a tile, click CUT" in one
frame it drops the tile's click, and CUT took the old preview; of "click a
tile, move off the tiles, Space" it gives the click to nothing. A press on a
tile whose click went either way did nothing (`Told::lost`): it is said, and
the take that came with it takes nothing. And what a frame presses after it
lets go of a click follows that click, though the click is judged only as
the frame is drawn (`Places::refuse`): "let go of a tile that had moved,
press CUT" in one frame, with CUT let go a third of a second later, took the
old preview.

And egui gives a press under a hover text to the hover text, which is to
nothing. A tile's hover text lies over the top of the tile below it; it goes
when the pointer leaves its tile, so it takes a frame that brings the
pointer and the press together. Such a press is aimed by the layouts like
any other (`press::Over::Hint`), and when no tile answers for its click it
is said and followed.

Keys and buttons are weighed in the order in which they came
(`Console::frame`). A key that follows a release of the button in its frame
waits for that click's verdict: its command is sent after the click's, with
what the click staged as the preview seen (`console/seen.rs`), and a take is
dropped when the click did not count. "Click a tile, Space" in one frame
cuts that tile; before, the Space was sent first and cut the old preview.

A press that does not count does nothing, and the status bar says "the shots
had just moved, so that press did nothing: press again". A tile that was
fitted anew and is still under the pointer takes its click as ever.
Scrolling is not a move (places are compared where the tiles would stand
with the multiview scrolled to its top), but tiles that egui itself pulls
back into view, because their list became shorter than it was scrolled, have
moved. A click made through the accessibility tree, or with Space or Enter
on a focused tile, names its tile and always counts.

Known and left:

- In a frame that stood still, a click or a press can still reach a control
  that is not fenced: egui gives it to what the pointer came to. Fenced are
  the tiles, CUT, AUTO and Accept. Not the T-bar, whose lever jumps to such
  a click and follows such a press, and so starts or completes a transition
  to what preview holds; nor Pin, Hide, Acknowledge, Start, the director's
  mode. The cure for all of them at once is to hand egui one press a frame:
  cut a frame's events after a button event that the pointer moves on from,
  and before a press under a hover text, and hold the rest for the next
  frame (`eframe::App::raw_input_hook`). That is the next change.
- Two clicks on one tile that reach the window together, after it stood
  still for longer than a double click takes, are a double click to egui and
  cut, though they may have been made further apart: whoever clicks again
  because nothing happened puts the shot on air. To come after the next
  change: a double click only where both clicks were surely made within
  egui's time of each other, by the time of the frame before the one that
  brought the first.
- A take while the button is still down on a tile comes before that tile's
  click and takes what preview holds, as when nothing has moved.
- A tile's menu is not fenced: a secondary click lands on the tile that is
  there, and a menu whose tile goes closes under the hand. Nor is a tile
  that has the keyboard's focus when its shot leaves.
- The notice says "the shots had just moved" for every press that did not
  count, whatever kept it from counting. It is 65 characters long, and a
  status bar that wraps for it is a line higher and moves the tiles by that
  line; the status bar is to keep its height (next).
- A frame that brings a click which does not count, then a number that
  counts, then a take: the number is staged and the take is dropped. On the
  careful side on purpose.
- A take on a console that has just opened is not held for a moment.
- The moves themselves remain: tiles that kept their place for a subject's
  life, with holes where one left, would take most of them away, at the
  price of a grid with holes. Not built; it wants a look at a real show.

Tests: `ui/places/tests.rs` on layouts handed in by hand (30 tests), and
`ui/console/tests/places.rs` with `places/after.rs` (44), which press with
the pointer itself at a place and at a time. Things about the harness that
cost time there. Each event that one of its own methods queues (a move, a
press, a release; a key down, a key up) is given a frame of its own, a
quarter of a second after the one before unless the test has set the time,
which then holds for all of them; events pushed into its input share one
frame, which is how a window that stood still is made. Its `click()` is a
pointer's click, three such frames; `click_accesskit()` is the accessibility
action. egui takes a press of a key that it has not seen released for a
repeat, which the shortcuts ignore. A window is drawn until nothing asks for
another frame while it is built, about a second by its own clock, so its
first tiles have stood when a test begins. A frame timed before the one
before it panics in egui's history of the pointer. `layer_id_at` answers
with the background layer for the window's own panels. An alarm's row is
laid out on the second frame after its snapshot. And a press is as old as
the frame before it: a test that jumps a second ahead and presses has
pressed right after the frame it jumped from.

How it came to this, for whoever plants faults next. The first version
judged a click when egui reported it, at its release. Its 54 planted faults
were caught but for four, and a fresh reader still found ten faults in it.
The second judged a click by its press; 114 of its 116 planted faults were
caught, and a second fresh reader found five more faults, the window that
stood still above all. The third is the one above. Writing its list of
faults, line by line, found the dropped click and the room; 179 of its 187
planted faults were caught at once and the rest after six more tests; and a
third fresh reader then proved five more faults with failing tests: which
press a wait follows, the press in the frame that lets go of a refused
click, the third quick click after a move (dropped without a word, and Space
took the old preview), the hover text, and the lever and Accept in a frame
that stood still. Four are closed above and the lever is the next change.
The list as it stands has 216 faults (`mutQ-run.py` in the handover folder):
its run caught 213, two of the others showed assertions that were missing
and one was a fault of the list's own that did not build. All 216 fail a
test now, and one more is recorded as changing nothing (before the first
frame there is no layout to make seen). Planted faults test the tests; only
a reading tests the design, and every reading so far has found something.

## The side panel keeps its controls and its width, 2027-01-02

Two faults of the operator window's side panel, both found by looking at a
real window (`tests/x11_window.rs` and a virtual display), neither by a
headless test.

The output's Start and Stop were the last card of a column that scrolls.
With four subjects listed they were under the fold of the window as it opens
(1440 by 900), and they moved 30 points whenever a subject came or went. The
output's controls (`ui/output.rs` `controls`: the two destinations, Start or
Stop with the state, the note of a finish and the files of a show that
stopped by itself) are now the panel's foot (`ui/console/side.rs`): always
drawn, whole, in one place, with the column scrolling above. The foot is as
high as what it holds, takes 0.6 of the panel at most and scrolls within
itself past that. Its height follows its content a frame late (a panel is
placed before it is drawn), so the frame on which a show ends scrolls the
last lines out and the next shows them. What the engine says of the output
beyond that (`statistics`) ends the column under a heading of its own, only
while there is some. The form for a new query folds under "Add a query",
open by default only in a studio with no query: that gives the subjects its
170 points.

The panel was as wide as its longest line. An egui panel is as wide as its
contents were on the frame before: what does not wrap widens it, and
contents that fill their panel, as these do, then keep it that wide. A
query's row, a subject's row (a grid) and the held preview's row did not
wrap. With the prompt "speaker upper body" the panel of a real window was
570 points wide for 360 and took the monitors' room; an "on air" mark on a
subject with a longer name did the same by fewer points. Now a query's name,
caption and feedback stand beside its remove button and wrap there
(`ui/panels.rs` `query`), and a subject's row (`ui/subjects.rs`) is two
parts: Pin and Hide at the card's right edge on the first line, each as wide
as the longer of its two labels, so no row and no press moves a button; and
the name, the state and the mark wrapping piece by piece in what the buttons
leave. While every row has room on one line the names share a column, as the
grid gave them. (With two cameras the rows have no such room in the panel as
it opens: "balcony · speaker #1" has its state under its name.) What each
camera found for a query is a line of its own under the name
(`panels::found`); the lines of several cameras ran on as one paragraph.

Text that wrapped could still be wider than its room, by up to nine tenths
of a point, and the panel grew by that. egui rounds the width that text
wraps at to a whole point, up as readily as down, and allows a row half a
point more; a label that flows through a wrapping row takes each row as it
came out. So a card's contents have the whole points of its width
(`theme::whole`; a panel's width has half points on a display of two pixels
a point), and a row of flowing text keeps two points free at its end
(`theme::flowing`, `FLOW_RESERVE`). `theme::line_height` is the height of a
line as a label lays it out, in whole pixels, which the font's own height is
not. The fields of the output's and of the new query's form take all that
their cell has and so end at the card's right edge; they ended 17 points
short of it, by an estimate of their labels' width.

The headless window tests had not seen the wide panel because their
fixture's prompt is "speaker upper body": every test window had a side panel
620 points wide, in a 1100 wide window too. They run on a 360 wide one now.
Two things about test windows cost time here. A harness draws frames as it
is built, until none asks for the next at once, and the console installs the
app's look on its first frame (`theme::ensure`), so that frame is in egui's
own style and every later one in the app's. And a panel shows what its
contents did one frame late, without asking for that frame: a test that
draws once and reads the panel's width reads the frame before. So the cards
are tested in a window without an egui panel (`fixtures::side`), whose
`panel` is the width that the card took on the frame just drawn; `draw_at`
fails when that is not the width given. Each card is swept over 481 widths
(300 to 420 points in quarters), the queries' card also with half a point
more between its button and its text, and `console/tests/side_panel.rs`
drags the panel's edge at two pixels a point and sees the panel stay where
it was put.

Tests: `ui/output/tests.rs`, `ui/subjects/tests.rs`, `ui/panels/tests.rs`,
`ui/console/tests/side_panel.rs`, `console/tests/in_sight.rs` and three in
`ui/theme/tests.rs`; the app's own tests are now 723. Faults planted one at
a time in the six files: 153, and each fails a test. The first run of them
caught 130. Of the 23 others, 17 were gaps in the tests (most in the
output's controls and statistics, whose tests had been rewritten with the
move), four showed code that nothing needed (taken out) and two change
nothing that can be seen: the remove button's row aligned to its top or to
its middle (egui places the button before the text makes the row higher),
and a subject's button as wide as its second label alone (in the app's font
"Unpin" and "Show" are the longer ones). The list is `mutS-run.py` in the
handover folder.

Known and left: an alarm over the status bar lifts the foot by its own
height (38 points a row; the monitors re-flow the same way), and Tab reaches
the foot's fields before the column's (the foot is drawn first).

## The meter test on a machine that stalls, 2027-01-02

GitHub's macOS test job failed once on pull request 80, in a test that the
change did not touch: `ac-engine/tests/loudness.rs` read -20.55 LUFS
short-term from a tone at -20, and allowed half a decibel. That reading is
the tone with 0.35 s of silence in its first three seconds. The machine had
stood still for about that long, the sound pacer filled the gap as it is
built to, and the test allowed a third of a second of it. The one re-run
passed.

The test now holds each reading to the silence that its own run counted
(`AudioPacerStats::silence`): the tone's level, 0.05 dB either way, where
the pacer filled in none, and exactly as much less as the counted silence
makes it otherwise (least and most, for the silence that can lie outside
the short-term window, and for the gate of the integrated reading). It also
requires that the meter measured every frame the pacer gave the encoder,
silence included. So it is ten times tighter than before on a machine that
keeps time and does not fail on one that stalls; only a run whose first
three seconds are a third silence fails, as too little to read the meter
by, which is what the sound-input tests allow of their captures.

Measured here: no silence with sleeps up to 70 ms late and beside sixteen
busy loops; 0.04 to 1.04 s of it in fifteen runs with sleeps 100 to 250 ms
late (`scripts/coarse_timer.py`). Fourteen of those counted under a second,
and every reading of theirs lay within its bounds, in eight within 0.01 dB
of what the tone reads with all of the silence inside the window; the
fifteenth failed as too silent. The old allowance would have failed ten of
the fifteen. (The old note that the test held with sleeps 100 ms late was
wrong: one run of three there counted 0.34 s.) Two faults planted in the
meter's path fail the test: a meter that reads 0.2 dB high, which the old
allowance let pass, and one that is given half the silence, which shows on
a late timer.

## Areas of a picture to ignore, 2027-01-01 and 02

**The gap.** The specification's requirements for a first version name
"spatial stage / exclusion zones per camera (ignore IMAG screens, backdrop
photos, audience)" (C.2, M6), and it was the one item of that list with
nothing built. A prompt cannot tell these from the stage: "a person" is a
person in the third row and a face on the screen behind the speaker too, and
each takes one of a source's twelve subject slots and makes shots that
nobody wants.

**What is built in the engine, the studio file and the reports** (pull
request 79):

- `ac_core::IgnoredAreas` (`areas.rs`): up to 8 rectangles of a source's
  picture, in fractions of it. A box is ignored when **four fifths of its
  area** or more lie inside the rectangles taken together. Area and not the
  middle of the box: a face on a screen lies wholly inside the screen's
  rectangle and goes, and a speaker who stands in front of that screen is
  taller than it and stays, though the middle of their box is on it. The
  share is exact (the rectangles' edges cut the box into cells that are each
  wholly in or out), so rectangles that overlap count once and two side by
  side cover a box across their seam.
- A pass's boxes in the areas, found and faint alike, are dropped before the
  prompts are told what they matched and before the subject store sees them
  (`core/passes.rs`). They are counted apart for each prompt: the window
  says "no matches · 2 in an ignored area" and a headless summary has
  `ignored`. The detection log still records the pass as the detector
  answered it, so a replay with other areas shows what those would do.
- `EngineCommand::SetIgnored` replaces a source's list while the engine
  runs. A list that is not valid is refused whole and changes nothing. The
  subjects that lie in the new areas are given up at once
  (`RetireReason::Ignored`), lost and hidden ones too, **except one on
  program or preview, or pinned**: a setting never takes a shot off the air.
  Such a subject gets no boxes any more, so it ends by the store's clocks
  once it is off air. A subject is asked by **its own box or the box the
  detector last gave it**: a tracker drifts, and in the test that found this
  a tracked box was covered by 0.766 while its detection lay wholly inside.
  A subject that walks into an area later is not given up for that: its
  boxes are left out from then on, and it ends as any subject does that the
  detector finds no more.
- The studio file: `ignore = [{ x, y, w, h }, ...]` in a `[[sources]]` table
  (`docs/configuration.md`). An entry is its four numbers and nothing else,
  and a problem names the source and the area, counted from one.

**Where the areas are kept.** They are the camera's: they go with the source
in the studio file, and **a show does not carry them**. The engine's export
names its sources as the config gave them, so a list set by command is no
part of it. Had the export carried them, a show saved after marking an area
would have held a source list of its own, and such a list wins over the
studio file's at every launch, also over cameras chosen in the picker since.
The window's editor sends the command for the effect now and writes the key
into the studio file, and says so beforehand where that file is not the
window's to change (the demo, a studio in JSON, a show that brings its own
sources): there the areas last until the app is closed or the camera is
changed in Sources.

**The window's editor** (pull request 80; all of it in `apps/auto-camera`,
so that nobody needs the studio file for this):

- **Areas to ignore…** above the list of subjects, the same entry in a wide
  tile's menu, and "Ignore the area it is in…" in a subject tile's menu
  (which opens with a rectangle a tenth larger than the subject's box
  already drawn) open a form over the console (`ui/areas.rs`). The operator
  drags rectangles on the camera's picture. Every subject of the camera is
  outlined, and a line counts those the areas as drawn would give up, by
  the engine's own rule: the subject's box or the box the detector last
  gave it, which is why a `SubjectView` now carries `anchor`. Nothing is
  sent before Apply.
- Apply sends `SetIgnored` for each camera whose list changed and writes its
  `ignore` key into the studio file (`setup/edit/areas.rs`,
  `setup::save_areas`); the rest of the file stays byte for byte, comments
  above an emptied key included. It restarts nothing, so the form opens and
  applies while the output is live.
- **The rectangle drawn is the camera's picture; the thumbnail in it is the
  wide shot's.** The engine renders shots for the window and nothing else,
  and a wide shot is the middle of a camera whose shape is not the
  program's (`wide_crop`: a 4 by 3 camera under a 16 by 9 program loses an
  eighth at the top and at the bottom). So the form paints the thumbnail
  where its crop lies and leaves the rest dark, with a line that says that
  subjects are found there too. The first version stretched the thumbnail
  over the whole rectangle: an area dragged over the lower fifth of what
  was shown was sent, and saved, a tenth of the picture too low.
- The form fits the smallest window (1100 by 600) with all it can hold: the
  picture gives first (down to 150 points), then the list of areas scrolls.
  It measures what the rest of it needs as it draws, since that depends on
  what it has to say.

**Areas the window could not save.** Where the form said they would not be
saved, and when a write fails, the areas are in use and the file does not
hold them. The shell remembers those (`shell/marking.rs`, `Unkept`: the
camera's table of the config and its list) and uses them twice. An engine
that starts later is sent them for each camera whose table is unchanged:
after Sources or Settings, and by any way off the trouble card. And the next
Apply that can write the file writes them with its own lists, which the form
offers even with nothing drawn, so "saved" in the status bar means that the
file holds every list in use. **Only these are sent to a new engine.** Every
other list is the studio file's to give, so a list written into it by hand
while the app runs is what the next restart uses; the first version sent
every camera the list of the engine before it, which undid such an edit. The
old studio started again after a change that did not start is sent all that
its engine ignored, since the config it starts from was read before any of
them was marked.

**Not built, on purpose.** A pass whose box in an area matches a subject
does not retire that subject: leaving a box out keeps a subject from being
made or moved by it, and giving up is what marking does. Areas for one
prompt only, and a rectangle to keep to ("the stage") in place of those to
leave out: up to four rectangles round a stage say the same, and no footage
has asked for more. A picture of the whole camera for the form: the engine
would have to render one more picture a source for a form that is seldom
open, and the dark bands say what is missing.

**Tests.** 52 new ones, among them the share against counted points for 300
random lists, the store's invariants with areas marked and cleared at random
(512 cases), a core with two sources, and a headless run whose source
ignores its whole picture. 84 faults planted one at a time in the new code:
84 are caught, one of them (a most of seven areas) only since its test
writes the number out.

Also in this change: the three documentation gates of the project's server
in `scripts/server-ci/ac-ci.py`, and a direct test of `pickup::reach`, in
whose second arm a fault planted by the server's run had passed every test
(the step after it hides the wrong speed for steps of a second or less).

**Tests of the editor.** 72 new ones in the app (676 for 604), most of them
through the window's accessibility tree: drags on the picture, the counted
subjects, both menus, the file after Apply, a camera of another shape than
the program, the form in the smallest window with eight areas, a failed save
and the Apply that makes up for it, a restart, a double failure and another
try. A second read of the first version by a reviewer who had not written it
found five faults, each fixed with a test that fails without the fix: the
stretched thumbnail, a form taller than a low window (Apply and Cancel out
of reach), "saved" said while an earlier list was not in the file, the count
of subjects by the tracker's box alone, and the comment above a key going
with an emptied list. 194 faults planted one at a time in the editor's code:
all are caught, six of them only since tests were tightened for them (how
the form shares its height between the picture and the rows, its first
frame, the colour of a subject's outline, a list emptied before a change
that fails, a count laid over the heading). One more showed a rule with no
effect that anything could see (the old studio started again was spared the
lists its config already gives), and the rule is gone. The real window was
looked at under a virtual display at 1440 by 900 and at 1100 by 600, with a
4 by 3 camera: the bands, a drag into the lower band, Apply, and the areas
in the studio file.

The button stands on the row of the Subjects heading and takes no height of
its own (`theme::section_with`). As a row under the list of subjects it had
pushed the Output card's Start below the fold of the side panel in a 1440
by 900 window, which the real-window test that clicks Start found in the
first run of the whole suite.

Next, if a stage asks for it: areas for one prompt, a "keep to this"
rectangle. Known and left: in the smallest window the Subjects heading and
its button are below the fold of the side panel (the wide tile's menu is
not).

## How hard a camera starts, 2027-01-01

**The fault.** A framer axis is a spring, and a spring starts as hard as its
goal is far: sent half a crop width across, a shot travelled at its speed
cap five frames later. On the three stage clips (read tick by tick off
replays of their detection logs) the greatest change of a camera's speed
fell within the first three ticks of a move for 40 to 93 % of the moves, and
was 0.4 to 3.1 crop widths a second each second at the median and up to 9.3.
The specification asks for an explicit cap (C.4: a peak of about 1,200
source pixels a second each second was acceptable, 8,759 was rejected; for a
crop a quarter of a 4K picture wide that is 1.25 and 9.1 crop widths).

**What is built** (`ac-framing`: `pickup.rs`, `axis.rs`; the module docs
have the rule, its proofs and each number):

- The step of every axis is **held back to an even start**. It gets no
  further than something that picked up the cap each second from the speed
  the axis had; it ends no faster than that start does; and it ends no
  faster than its own travel shows and half a step's pick-up. The three
  together make the cap one on **what a viewer sees**: the speed a crop
  shows over one frame exceeds that over the frame before by no more than
  the cap allows between the middles of the two frames, for any spring, at
  any frame rate and over frames that stall. Picking up only. Slowing down
  is left as it was: the spring's own stop is gentle, and a camera that may
  not brake as hard as it is asked runs past its subject and comes back.
- A centre that carries its subject's pace is held **twice**. On top of the
  pace it carries, to `framing.max_pan_accel` (new key, crop widths a second
  each second, default 2.5; the zoom has `framing.max_zoom_accel`,
  natural-log widths, default 0.8). Taking up the pace of someone who walks
  off is not held to that; what is eased is the catching up and the way to a
  box that was seated anew. And in the picture, to 2.5 (or to the cap, where
  that is set higher): it is what taking up the fastest pace carried asks,
  and it holds the hardest starts, a pace and a leap together, which showed
  at the 4 crop widths a second each second at which a pace is believed.
- A camera that **turns round** loses the speed it had before it starts the
  other way: on the step on which it turns it stands for as long as that
  takes at the cap.
- Zero for a key is no cap: the camera as it was, to the last bit (three
  minutes of the demonstration stage replayed byte for byte). A studio file
  with a cap under zero is refused by the key's name, and so is one with
  `nan` or `inf` (which named no key before, for any key of the `framing`
  and `tracker` tables). Nothing in the window sets the keys; a show needs
  no change.

**The default is 2.5, not the specification's 1.25.** The rule written here
before the data was: 1.25 stays unless, against 2.5 on replays of the three
stage clips, it puts boxes outside their crops on over 1 % more shot-ticks,
widens the 95th percentile of the pan's error by over a tenth, or costs the
program a shot. On the development Mac (the first form of the rule; the
replays without caps equal the earlier ones tick for tick) the walk-on
clip's program changed at 1.25 (51 changes of shot against 46, another
picture on 6,497 ticks) and no clip's at 2.5. At 2.5 that clip had boxes
outside their crops on 36,772 shot-ticks against 36,706 without caps, and
the ticks on which a pan picked up over 2.6 fell from 169 to 17 (sermon 91
to 6, band 30 to 6; the hardest start from rest from 6.2 to 1.25, the
hardest of all from 8.6 to 3.75). The 3.75 was a fault, below. 2.5 is twice
the accepted figure for a crop a quarter of a 4K picture wide and four times
for one half as wide, a quarter and a half of what was rejected: the wider
the shot, the nearer its hardest start is to that.

**What it costs** (measured, and pinned in
`controller/tests/starts/turns.rs`; crop widths, 30 frames a second; without
a cap, at 2.5, at 1.25). Someone who is off at once, worst distance from the
middle of their shot: at 0.8 a second 0.222, 0.222, 0.229 (the default is
the camera without a cap to the last bit up to there, as it is for whoever
stops dead); at 1.0, 0.280, 0.286, 0.303; at 1.2, 0.326, 0.350, 0.374.
Someone who turns on the spot without a pause: nothing at up to 0.6; at 0.8,
0.422, 0.457, 0.500; at 1.0, 0.545, 0.633, 0.671, and outside a quarter of
the crop for a quarter of a second longer. After half a second's stand
before coming back, the default costs nothing. Pacing to and fro costs
nothing while it turns no harder than the cap. Someone off at a run
(`ac-engine`, `core/tests/turns.rs`, 1.125 widths of the shot on air a
second) gets 0.324 of its width from its middle where they got 0.309, and
the close shot they outrun loses them three ticks sooner and has them back
eight ticks later, a quarter of a second.

The demonstration stage, three minutes, 32,870 shot-ticks (pan; the program
is the same cut for cut in every row). "Most, of the cap" is what a viewer
sees: the most a centre picked up between two ticks, over what 2.5 allows
there in the widths the framer counted in (`seen35.py`, with `compare34.py`
in the project's handover folder):

| `max_pan_accel` | picks up, 99 % | most | most, of the cap | pairs of ticks over it | off target, 95 % | box outside its crop |
|---|---|---|---|---|---|---|
| 0 (no caps) | 2.46 | 4.39 | 1.76 | 104 | 0.239 | 8,737 ticks |
| 2.5 (default) | 2.43 | 2.59 | 1.00 | 0 | 0.240 | 8,751 |
| 1.25 | 2.32 | 2.55 | 1.00 | 0 | 0.255 | 8,808 |

(The 2.59 is the unit: a crop that narrows while it pans has its next tick's
speed counted in a smaller width.) The zoom picks up 0.800 at most where it
picked up 1.30, and no more than its cap on any pair of ticks where it did
on 221.

**Faults of the first form**, found by an independent review and by tests
one level down, and corrected before the merge:

- A step on which an axis turned round, or over which the pull on it grew,
  could end at a speed that its travel did not show, and the next frame then
  showed up to one and a half times the cap (the Mac's 3.75; the first
  form's zoom on the demonstration stage 1.3 times its cap on 21 pairs of
  ticks). The rule on how a step ends by how far it got closes that,
  exactly.
- A spring that snaps (no half-life; only a config built in the program has
  one) was held to the speed its own step ended with, which is none: it
  crawled half a crop in 23 s. It now starts evenly and is there in 0.63 s.
- Every test sent its camera one way. Mirror images are now tested at all
  three levels, to the last bit at two.
- The costs above were stated too low for whoever turns round, and the
  default's relation to the specification too kindly.
- Absurd numbers (a pace or a cap near the largest float) could leave a
  speed that is no number.

**The rule as merged, on the stage clips** (the development Mac, replays of
the three clips' detection logs). With both caps zero the traces are those
of the camera before, byte for byte. With the defaults no crop picks up more
than its cap between two ticks, on any axis of any clip: the most is
1.000000000 of the cap over about 615,000 pairs of ticks, where without caps
a pan picked up to 3.4 times as much and a zoom 4.2 times, and the first
form 1.5 times. The program of every clip is the same as without caps, tick
for tick. Boxes outside their crops: 36,706 shot-ticks without caps and
36,778 with them (walk-on), 49,693 and 49,719 (sermon), 79,730 and 79,734
(band). The pan's mean distance from its target: 0.0367 of the crop and
0.0373, 0.0204 and 0.0205, 0.0230 and 0.0230. (`compare34.py` reads the
walk-on clip's hardest slowing as 6.3 where it read 5.2. That is the reader:
it counts slowing only when the next tick goes the same way or stands, and
on a turn the capped camera stands for a tick where the other was already on
its way back. The spring lost that speed in both.)

Left out, and next:

- **A cap on braking.** A camera that lets go of a pace brakes at the rate a
  pace is believed (4 crop widths a second each second), and before an edge
  of the picture at 2: on the demonstration stage that is now the hardest
  change there is (99 % of the slowing under 2.9, 4.9 at most). Braking more
  gently needs room to stop in, which is the specification's look room
  (lead): the shot must be ahead of its subject first.
- **A shortest hold at rest** (C.4: 0.5 to 1.0 s): measured, and not built.
  On the three clips 192 of the 197 rests under a quarter of a second
  between two moves of an axis are turn-rounds: a camera that follows a
  small movement back the way it came, through a standstill of a tick or
  two, with its target within a tenth of the crop nine times in ten. None is
  at an edge of the picture, and five are pauses. A hold would act on the
  pauses of a quarter of a second to a second, 47 in the fifteen minutes
  over all shots, and it would hold back a camera whose subject walks off
  (`rests36.py` in the handover folder).
- **Easing to a wider framing when a subject is lost** (C.4: hold 1 to 2 s,
  then widen): measured, and not built. Of the 216 times a shot lost its
  subject on the three clips, 140 ended with the subject gone for good (in
  the walk-on clip none of those within three seconds, and 70 of its 112
  were microphones). A subject tracked again within three seconds was inside
  the crop the shot had held, or inside one twice as wide, in 21 of 22
  cases: holding is right for a short loss. One tracked again later was
  further away than that in 28 of 49 cases in the walk-on clip: widening
  would not have had them either. And no lost shot was on the program at any
  tick, the director having left it. It is worth another look for an
  operator who cuts by hand.
- **Jerk.** An even start begins at its full rate.
- `ac-eval`'s motion scorer holds both directions to 1,200 source pixels a
  second each second and needs a labelled clip. These cameras do not pass
  it: not their stops, and not their starts in a crop wider than an eighth
  of a 4K picture.

## A window out of sight, 2027-01-01

**The fault.** macOS naps an app that shows nothing (App Nap): once its
window is minimized, covered by other windows, on another desktop or behind
the lock screen, its timers fire late and its threads run behind everything
else. Measured on the development Mac with the demo studio at 30 ticks a
second for four minutes: without a window (`--headless`) 7,202 ticks, none
late and none skipped; with its window behind the lock screen the process
fell from priority 46 to 4 between 30 and 60 s and stayed there until the
screen was unlocked, and 5,216 of 7,209 ticks began late (72 %; late is more
than half a frame after a tick was due), 4 were skipped, and the longest row
of late ticks was 64. A show whose operator locks the screen, or puts a
browser over the window, stopped keeping time. The guides said not to
minimize the window and named an app bundle's `LSAppNapIsDisabled` as the
cure, which the repository does not build.

**What is built.** The app tells the system what it is doing, which is the
system's own way out of App Nap and needs no bundle: an `NSProcessInfo`
activity (`apps/auto-camera/src/nap.rs`), begun in `main` before the engine
starts, in the window and headless, and kept until the process ends. It asks
for what a user's own request is given (no App Nap, no sudden or automatic
termination) with timers as precise as the system has them, and it allows
idle system sleep: keeping the Mac awake stays with the output
(`ac-output/src/keep_awake.rs`), so a window left open overnight with
nothing on air lets the Mac sleep as before. The call is a safe one of
`objc2-foundation`, which is in the tree already as the file dialog's, in
the same version; elsewhere than on macOS the hold is nothing.

Looking at what eframe does with a window that is not seen showed a second
fault. It draws no frame for a window that is minimized or wholly covered:
it runs the app's `logic` and leaves its `ui` out. A close request that
reached such a window (a taskbar's Close on systems that have one, a script,
the quit key under something that floats above every window) closed it in
that very pass, since the console that asks about a live output is part of
the frame: a show on air ended unasked. The shell now answers in `logic`
what no frame will (`Shell::unseen`, `ui/shell/leaving.rs`): a request that
the close guard would ask about is held back, the window is brought up and
to the front, and the question is open in the first frame that is drawn. A
request that the guard lets through (nothing on air, closing confirmed
before, a termination signal) closes the window as before.

**Measured with it.** On the development Mac, on a quiet machine behind the
lock screen (locked at every look, five seconds apart), four minutes each,
one run after the other. With the hold: 7,246 ticks, none late and none
skipped, at priority 46 throughout. The app as it was: 7,205 ticks, 5,685 of
them late (78.9 %) and 32 skipped, at priority 4 from the second minute on.
The load was 5 to 12 during the first run and 14 falling to 6 during the
second, whose late ticks did not ease as the load fell (787 to 821 of every
900). The hold keeps the system from slowing the app; it does not protect
the app from a machine that is overloaded: an earlier run with the hold, at
a load of 22 to 60 from other work, was late on 45 % of its ticks at
priority 46, and the app as it was on 80 % in its first half minute under
the same load.

**Tried in a real window.** On an X server (Xvfb, no window manager), with a
recording running that a click on Start began, the window was moved off the
screen and sent the close request of a window manager. The app as it was
ended with status 0, and the show with it; with the change it kept
recording, and in sight both ask. That is now two tests
(`apps/auto-camera/tests/x11_window.rs`; the request is written to the
server by hand, `x11_window/wire.rs`, since the xdotool of the Linux
releases has no command for it).

**Tests.** `nap`: one everywhere, four on a Mac, which the hosted Mac job
runs: the system lists an activity of the kind that keeps it awake as this
process's, under the reason given (so the call reaches the system); the
app's kind, and the app's own hold, are on no list of what keeps the system
awake; and the options asked for are the ones above, bit for bit. Six faults
planted in `nap.rs` on the development Mac each fail one of them: the app's
hold of the kind that keeps the Mac awake, the two kinds swapped, no latency
option, the background kind, never the kind that keeps awake, and the
activity dropped at once. The window: seven (`ui/shell/tests/unseen.rs`),
each a pass as eframe makes it for a window that it does not draw, and one
of the console's: held back while the output is live, minimized or covered,
and the question is there in the next frame drawn; nothing is asked of a
window in sight or of one that does not say whether it is; a request goes
through with nothing on air, past the output of an engine that is down,
after a termination signal, once closing was confirmed, and in a window
without a studio. And the two with a real window. 18 faults planted by hand
in the window's part each fail a test; four of them, planted again, fail the
tests with a real window.

**Limits.**

- That `main` keeps the hold for the whole run is read, not tested: an
  activity that allows idle sleep is on no list a program can read, and its
  effect shows only in how the system schedules the process, which is what
  was measured by hand.

- The real window of the tests is one on X11. On a Mac the same rule stands
  on a reading of eframe 0.35 and winit (a window that is minimized or that
  the system reports as wholly covered is not drawn); no close request was
  sent to a hidden window there.

- A close request that goes through out of sight closes the window without
  the closing notice and without the card that says how the output ended:
  that is in the log. What the system ends without asking the window (the
  Dock's Quit, logging out) is as before.

- While the window is not drawn the app writes no notes of the watchdog or
  of keeping awake to the log: both are written from the frame.

## Faint boxes keep a found subject, 2027-01-01

**Why.** Read tick by tick (`stand16.py` on the replays of the stage
clips), most spells in which an object's shot had no picture began with the
detector going silent on a thing its tracker still held: after three seconds
without a finding the engine stops believing the tracker, and a second later
the subject is lost. Two more recordings of each clip with lower thresholds
showed what the detector saw in those passes. People who score at the floor
of the person scale had a "person" box at their place in 71 to 74 % of the
passes at 0.15 and above, and in 93 to 94 % at 0.08 and above. Things found
at the floor of the object scale (median score 0.30 to 0.35) were found in 6
to 9 % of the passes between their first and last finding and had a box at
0.1 or above in 72 to 96 %. Guitars found firmly (median 0.5 and above) had
a box in 93 to 99 % of the passes without the faint ones and in 95 to 99 %
with them: little to gain there. And where the detector misses the person
who walks on in the walk-on clip there is nothing at all (a box in 160 of
1,197 passes, 8 of them faint): this change does nothing for that case.

**What is built.** A detector pass gives two lists (`ac_vision::Seen`, from
`Detector::see`): what it found, exactly as before, and its *faint* boxes,
which are what the same rules find with every threshold lowered to its keep
floor (half the threshold: `ac-vision/src/matching/faint.rs`), less what was
found. Nothing is made, moved, recovered or framed from a faint box. The
subject store lets one speak for a subject that is tracking and confirmed
(found by two passes, or taken up by the operator), that the pass did not
find, and on whose box on the pass's frame it lies: the pass has *glimpsed*
the subject (`ac-subjects/src/associate/glimpses.rs`). A glimpse sets one
time on the record and is no event. Two rules count it as the detector's
word: the engine's, which stops believing a tracker that the detector no
longer backs (`ac-engine/src/vision.rs`, "Detections vouch for existence"),
and the clock of a subject on which no tracker runs. A subject that the pass
*passed over* is not glimpsed: one on whose own box the pass found a box of
its prompt that went to another. That is a twin whose tracker has drifted
onto somebody, which the missing detections are there to remove. The boxes
of a pass go to the subjects in one assignment over all prompts, as many
pairs as can be, so that who is glimpsed does not depend on what the prompts
are called. And a box that a pass *found* under the store's own floor
(`subjects.min_score`, which only a hand-written studio file sets above a
detector's threshold) was never a detection to the store: it speaks as a
faint box does, whatever detector gave it, so that a box does not say less
for scoring more.

**Where it reaches.** Only the ONNX detector gives faint boxes; the scripted
detector and the SAM sidecar answer as before and have none. The detection
log carries them under a key of their own (`faint`) that is left out when a
pass has none: a log without them is written byte for byte and replayed tick
for tick as before (unless it holds boxes found under the store's floor,
which now speak), an older build reads a newer log as what the passes
found, and the log's version stays 1. A box whose score or coordinates are
no numbers is left out of its line, in either list: JSON has no such
number, the reader refused a line with `null` in its place, and one such
box cost a run its whole log. The eval runner's report counts, per
source, the faint boxes of the passes it applied and the glimpses. There is
no key for the keep fraction in the studio file, since nobody has to set it
(`OwlConfig::keep`: 0.5, and at least 0.25).

**Tests.** 76 new ones: the matcher's (15: the faint pass is the same rules
over again, and what is found depends neither on the boxes under the
thresholds nor on the keep fraction), the store's (33, one of them over 40
random scenes of 12 passes each: a glimpse changes nothing but its own
time), the engine's (15), the log's and the trait's (7), four through a real
ONNX session on the fixture graphs, and two replays (a subject seen only
faintly is tracked to the end of a run that loses it otherwise; each source
counts its own). 103 faults planted by hand in the change each fail a test
(the 51 in the store and the engine planted again with the finer rule).

**Reviewed.** An independent review of the first commit found its claims
sound where it could test them (that a pass finds what it found before: by
reading, and by comparing found boxes at the thresholds and at the keep
floors over 4,000 random scenes), and showed two faults, each now corrected
with tests that fail on the first commit. A box found by the detector and
refused by the store's floor said nothing, and as a "found" box it still
made faint boxes inside it parts: the same box kept a subject at 0.29 and
lost it at 0.32. And glimpses were assigned prompt by prompt in the order of
the prompts' names, a glimpsed subject being withheld from the later ones: a
subject with two prompts could take the shared prompt's box first, waste its
own, and leave its neighbour without. The review also showed the limit of
the rule that stood here first (*The finer rule*, below), a test named for
more than it checked, and the unreadable log line.

**Measured on whole runs.** The development Mac recorded the three stage
clips again with this detector (291 passes each, one a second). What the
passes found is what the recordings of 24 December hold, pass for pass
(290 of 290 on every clip), and a replay of the new recordings with their
faint boxes cut off equals the replays of the old ones tick for tick.
Against that replay, the same recordings with their faint boxes (first
commit; replayed with the corrections of the review, all three runs are
the same tick for tick):

- *Sermon clip.* A guitar went from tracking to lost 6 times before and
  never now. The twelve spells (24.8 s) in which a guitar's shot had no
  picture because the detector had gone silent are gone; the guitars'
  shots have a picture 99.5 % of their time (98.2 %). Microphones, people,
  the speaker and the auto-director's program are the same cut for cut.
- *Band clip.* Tracking to lost: "guitar" 20 to 8, "guitarist" 12 to 4,
  "person" 8 to 1. Spells without a picture that began with the detector's
  silence: guitar 32 (126 s) to 10 (43 s), person 14 (62 s) to 2 (12 s),
  guitarist 24 (56 s) to 8 (52 s; the eight that remain are long and end
  with the subject gone). Share of the time with a picture: guitar 93.3
  to 97.7 %, person 96.8 to 99.1 %, guitarist 96.1 to 96.4 %. The program
  cut away from a lost subject once before and not at all now.
- *Walk-on clip.* Nothing gained. The person who walks on is not helped,
  as foreseen. Three microphones and two people are held some passes
  longer and lost all the same: they were found by one pass only, and one
  look is not made a subject by faint boxes. And its guitars are the same
  in every number, because of the rule that stood here first (*The finer
  rule*, below). The program of
  this run cut away from a lost subject 13 times against 7, five of the
  six more on shots whose subjects are the same in both runs: what the
  auto-director had on air when they were lost differs, not the subjects.

The price is the expected one: a subject whose thing has gone is held
longer before it is lost. On the band clip the longest wait between a
guitar's last finding and its loss grew from 8 passes to 11 and a person's
from 5 to 9, and a guitarist's median wait from 5 passes to 11. The
subjects tracking at one time stay under what a pass finds (guitars: 3.99
a tick, against 3.74 before and 4.11 boxes found a pass), so the store
does not fill with leftovers. The keep fraction stays at a half.

**The finer rule.** The first version turned a faint box away when it lay
mostly inside a box that its own prompt had found on the pass: a part of
that thing. On the walk-on clip that turned away 37 of the 41 faint boxes on
a guitar the pass had not found: a small "guitar" box (0.05 of the frame
wide) in the lower middle of a guitar box six times its area, which is a
subject of its own and found on nearly every pass. And on the sermon clip
the people stand inside a found box around the whole group on 615 of their
870 subject-passes. The geometry of a faint box does not tell such a subject
from a twin, so the rule now reads the subject (passed over, above).
Replayed on the three recordings, the sermon and the band clip are the same
tick for tick. On the walk-on clip a guitar goes from tracking to lost 33
times (39 before), the guitars are tracking for 1,103 of the 1,376 s they
are listed (1,046), their shots have a picture 75.9 % of the time (71.3 %),
and the program cut to a shot that was then lost on air 8 times (13) and
stood on the wide shot 7.6 % of the run (11.1 %). Three stretches of 13 to
30 passes without a finding are now lived through: two end with the subject
found again, one with its loss after 18 passes, where the longest wait had
been 5.

**Limits.** A subject whose thing has left stays for as long as its tracker
reports it with confidence *and* faint boxes of its prompt keep turning up
on its box; on the recordings a faint box lay at a place in two to three of
the ten passes after its last finding. A thing whose score hovers at the
threshold is kept from its second finding on: whether such things are what
the prompt names, the recordings cannot say. A subject that is only
glimpsed is not put back on its thing as a finding puts it: its tracker
alone says where it is.

The finer rule has two limits of its own. A subject that is a part of
something found as a whole, with a box that overlaps the whole by less than
the matching gate (a tracker shrunk onto somebody's head, a box on a
guitar's body), is kept by faint boxes on that part: geometry does not tell
it from a small thing in front of a bigger one, and it was found twice as a
thing at a place of its own. And two subjects whose boxes overlap by the
gate or more pass each other over while one of them is found. On the walk-on
clip two guitar subjects are still lost with a faint box on them three and
four passes in a row; whether they were passed over or found by one look
only, the readers do not say yet. Its microphones are as before: one-look
things.

**Subjects' lives, measured and left as they are** (`life37.py` in the
handover folder, on replays of the three clips with the cameras of "How hard
a camera starts"). The walk-on clip listed 60 subjects in its five minutes,
36 of them microphones; the sermon clip 16 and the band clip 31. Two ideas
were weighed, and neither is built. *Shots only for a subject that a second
look has found* would spare the operator the tiles of one-look things, which
are listed for about eight seconds each (three until their tracker is no
longer believed, one more until they are lost, four until they are retired).
But the person who walks on in the walk-on clip is found by few passes (a
box in 160 of 1,197, above) and would have no shot until the second of them,
and no subject that was listed for under five seconds had a shot on the
program or the preview at any tick. *Taking what comes back at the place of
a subject that ended for that subject* would join 14 of the 78 subjects that
began after the first second of a clip (a first box that overlaps by 0.3 or
more the last box of a subject of its prompt that ended in the minute
before), none of them within five seconds of that end: most subjects begin
where nothing of their prompt ended. The reader counts the time a subject is
listed, lost time included, so it does not count the one-look things;
`ends38.py` beside it sorts subjects by how they end, and has been tried on
the demonstration stage only.

## The newest ffmpeg and the Mac checks, 2026-12-30

**With ffmpeg 9.1 the app had no output.** ffmpeg 9.1 refuses a queue
length before an input (`-thread_queue_size`), which the encoder's
command line set for both of its inputs. ffmpeg ended before it opened
anything, the app showed its last line ("Error opening input files:
Invalid argument"), and nothing was recorded or streamed. Homebrew
installs 9.1 today, and so `scripts/install-mac.sh` does on a new machine.
The development Mac had 7.1 when it last ran the app, which takes the
option and, like every release from 7.0 to 9.0, does nothing with it
(only up to 6.1 did it size the queue of an input's thread). The encoder
now asks its ffmpeg first, by a one-frame test run with the option in
place, and leaves it out where it is refused
(`ac-output/src/abilities.rs`). The whole suite passes with Ubuntu's
ffmpeg 6.1.1 and with a 9.1 built from ffmpeg's source, and
`ac-output/tests/versions.rs` fails on either with the cure taken out.

**Why nobody saw it.** GitHub ran the macOS legs of its checks, the only
ones with a newer ffmpeg, on pushes to main alone, and each of them failed
from the production pass on, unread. The pull requests of a public
repository run them now (`ci.yml`, `# OS_MATRIX`). After a merge, read
main's run all the same.

**A test that asked more of the machine than the engine does.** The first
failure on those legs was not ffmpeg's. On the tests' clock, four times
real time, `a_faster_source_is_decimated_from_frames_collected_between_ticks`
(`ac-engine/tests/alignment.rs`) needed the engine awake between two
frames 4 ms apart, and GitHub's macOS machines end a sleep ten or twenty
milliseconds late. It runs in real time now, at a third of a show's
rates, and passes with sleeps up to 50 ms late. `scripts/coarse_timer.py`
gives any command such a timer on Linux (docs/testing.md): with 17 ms the
failure came back at a desk, and its counts put those machines at about
18 ms.

**Six more tests leaned on a quick timer.** They showed when the whole
suite ran with sleeps 25, 34 and 50 ms late, and none was a fault of the
app's. The stalled-source test waited for a third of a clip that lasts
half a second sped up. The sound tests' checker
(`ac-engine/tests/audio_input.rs`) held the program's audio to whole
blocks, where the pacer has cut to the frame since October, and the hitch
test counted the silence that a session begins with when its first tick
ran late. The window tests' `operated` (`ui/shell/tests.rs`) took the
first snapshot that had the first of three commands' marks, which can be
a tick before the last one's. The reader of a sound input on a clock that
does not pace it looked every 2 ms and found the queue full
(`ac-sources/src/audio_input/tests.rs`). The program's meter test
(`ac-engine/tests/loudness.rs`) ran sped up, where a sleep 25 ms late is
100 ms late to the engine, all that the sound pacer rides out; it runs in
real time now. The suite passes with 17, 25, 34 and 50.

**The Mac checks ran, once.** GitHub started no job for four hours that
day and then cancelled most macOS ones for want of machines (such a job
has no steps, and its annotation says so). What ran: the release and
model legs pass on main with ffmpeg 9.1, and the test leg ran in full on
the tree that is main, with one test failing. A headless test gave a
scripted run 0.3 s for five looks at 20 ms, and four fitted
(`apps/auto-camera/src/headless/tests/restarts.rs`). It failed the same
way at a desk with sleeps 70 ms late, not with 50, and now has 400 ms a
look and says so when a run did not see its script.

**What ffmpeg ended on.** The app reported an ffmpeg that ended with its
last error line, and here the reason stood two lines before it. It now
keeps the error lines that came in one go (within 10 s of the first: all
of three or fewer, else the first two, `…` and the last) and reports the
exit with them, the cause first (`ac-output/src/transport/errors.rs`,
`EncoderStats::ended_on`). The stream's lines are kept apart and given
only when ffmpeg wrote no others: a stream that is down logs with every
attempt, and those lines would stand in front of the cause. An ffmpeg
that is killed or crashes writes nothing. An error from earlier in the
show is no longer given as its reason (only lines from the last 30 s
before the exit count, and a recording that could not be written
whatever its age), and neither is the pipe that broke when it went: the
reason is then "ffmpeg was killed or crashed", with what it wrote as it
ended after that, or its exit status. The engine often sees the exit
before ffmpeg's last lines are read, so it waits for the end of ffmpeg's
log (`EncoderStats::errors_final`, for at most 2 s of polls) before it
fails the session (`ac-engine/src/output/ended.rs`). A session whose
ffmpeg ends as soon as it is up can so go from starting to failed
without ever reading as running. The Output card's state row wraps now;
a long reason used to widen the card over the multiview.

**Tests that leaned on a quiet machine, 2026-12-31.** Main's own run
after that merge failed two tests on the Mac leg that had passed an hour
before on the same tree, runs here with late sleeps found two more, and
a run of the whole suite beside 16 busy loops a fifth.
None was a fault of the app's, and each now follows what its own run
measured (docs/testing.md gives the rules):

- A recording test claimed that an encode dropped no frame at all, and
  an ffmpeg that takes over a sixth of a second to start costs one or
  two. It, its neighbour and the five stream tests with the same claim
  count from ffmpeg's first reported frame now
  (`ac-output/tests/common`). Beside 16 busy loops the old claims failed
  in every run of the stream tests, and the new ones in none.
- A test of the sidecar's host ran a loop for a second and a half and
  wanted the sidecar found busy three times in it. It counts three slow
  passes now, each long enough to be found busy in, and passes with
  sleeps up to 300 ms late where it failed with 100.
- The end-to-end sync test failed with sleeps only 10 ms late: a file
  source hands out its pictures and its sound when sleeps end, so late
  sleeps move one against the other, and the app counts neither. The
  test now measures the machine's sleeps beside each show and widens its
  windows by that.
- The second-camera test compared the frames shown of two cameras, which
  are the same number only while the engine sees every frame of both.
  Its margin now grows with the frames the first camera's mailbox lost.
- A trace test lets the clock jump five seconds and allowed the tick
  after it 160 skipped ticks for the jump's 150. An engine that is
  behind when the clock jumps skips that too, and beside the busy loops
  on the fast clock it is up to a second behind: 181 in the suite's run,
  and the old test failed 5 runs of 15 beside the loops and every run
  with sleeps 150 ms late. The test now reads the clock as each tick
  after the jump is shown: one of them must have taken the jump whole
  (148 ticks at least), none may be ahead of the clock, and media time
  must add up over every record. That is within a tick and a half of
  the jump on a quiet machine, where the old limit left ten, and it
  caught three planted faults the old test let pass (five ticks too
  many, two too few, the jump taken in two parts).

The suite still fails three tests with every sleep 100 ms late, each for
a reason its docs give: the two silent ingests (ffmpeg's own limit, from
70 ms on) and the faster source, which needs the engine awake within
50 ms. If that one fails on GitHub, give it a measure of the machine's
sleeps like the end-to-end test's.

**How a recording ended, 2026-12-31.** A session the operator stopped
read finished whenever ffmpeg exited well and failed whenever ffmpeg
exited badly or had to be killed, and none of those says what became of
the recording. ffmpeg closes the recording before its stream, so one that
hung on a silent ingest and was killed at the finish's limit had finished
the file seconds before: the session failed, with an alarm, over a whole
recording. An ffmpeg that takes a signal of its own finishes the file and
exits with 255: a Ctrl-C in the terminal of a headless run went to ffmpeg
as well as to the app, and the run read failed over a whole recording. And
when the last writes to a recording fail (the fragment ffmpeg was at and
the index, both written as it ends: a disk that filled in the last
seconds), ffmpeg 6.1 and 7.1 exit well and log nothing. Their MP4 muxer
answers the trailer with the size of the index, and ffmpeg looks at the
write error only where a muxer answers zero (`mov_write_trailer`,
`av_write_trailer`); the tee and the fifo drop the result of the close as
well. ffmpeg 9.1 says so: beside a stream in a line of the tee, alone by
its exit. So the session read finished over a recording without its end.

The encoder now reads the end of the recording's file at every finish,
once ffmpeg is gone and however it went
(`ac-output/src/recording_end.rs`: a finished fragmented MP4 ends with
its index, whose last 16 bytes give the index's length). It asks the
drive once and waits a second at most, and its final statistics say how
the recording ended (`EncoderStats::recording_end`); they come with the
error of a bad exit or a kill too. ffmpeg runs in a process group of its
own, so a terminal's Ctrl-C reaches only the app, which finishes the
output. The engine reads the session's end by the table in
`ac-engine/src/output/ending.rs`: finished without a word only when the
file it was writing was read as complete; failed, with "its end may be
missing", for one that is cut; failed, with "play its end to see whether
it is all there", for one that could not be read (moved during the show,
a drive that does not answer); finished with a note under the Output
card's state when ffmpeg exited badly or had to be killed and the
recording is complete all the same, or when the recording had stopped in
mid-show (its alarm ends with the session, so the note says it again).
The note is a warning in the log and `output.finish_note` of a headless
run as well.

The tests: `ac-output/tests/recording.rs` gives a real ffmpeg a file-size
limit that the header fits under and the first fragment does not, alone
and beside a stream (with 6.1 only the file says so, with 9.1 ffmpeg
does, and the tests pass with both); `tests/stream.rs` has an ffmpeg
killed while its stream waits on a silent ingest; `tests/ffmpeg.rs` holds
the ffmpeg at hand to the index, also for an encode ended before its
first frame, and interrupts one in mid-show; `tests/lifecycle.rs` puts a
named pipe in the recording's place for a drive that does not answer,
and has a stand-in that writes its file only as it ends; and the engine
tests' stand-in ffmpeg ends its recordings as ffmpeg does, leaves the end
out or exits badly when a test says so.

A show whose output stopped by itself is in a file that stops there, and in
several once it was started again. The engine keeps the list of the show's
recording files with how each ended (`ac-engine/src/output/parts.rs`,
`OutputView::recordings`): a part begins when a session's encoder is up with
a recording, reads "being checked" from the poll that finds its encoder dead
(a Stop or a shutdown that finds it so included), and is closed by the
finish of that encoder, as stopped (the operator's Stop, the engine's
shutdown) or as interrupted (the output itself). A recording that ffmpeg
gave up in mid-show while the stream went on reads "stopped during the show"
from that poll on (`RecordingPart::lost`). A file that holds nothing is
removed by the encoder, also one given up before its first byte
(`RecordingEnd::NeverBegun`), and the view's `record_path` is cleared with
it. A session that was given no frame is then forgotten (`Parts::forget`);
one that had frames ran without a recording, and its part stays without a
file (`RecordingPart::has_file`), as does from its beginning a restart that
has to go on without the recording (`Parts::begin_without`). The card says
in one amber line above the files that a part of the show was not recorded
(neighbours count as one stretch; "Nothing of the show was recorded" when no
part has a file), the log "a part of the show was not recorded" for each
(under the file's name, "nothing was recorded", where it had named that file
as stopped in mid-show), the summary `empty` with no `path`, and the note of
a Stop "Nothing was recorded" where the alarm had only said that the
recording stopped ("since the output was last started again" when the show
has a file from before). The REC lamp is amber, REC FAILED, also while a
restart runs without its recording. A restart may take the freed name. The
operator's Start begins a new list and keeps only a file whose end is still
awaited, which then counts as a part like the new ones (the operator started
again within a moment of the output's death), and an engine thread that died
publishes its list with nothing left written or checked. The Output card
lists the files when there is more than one part or the output stopped by
itself while one was written, whether or not its recording had stopped
before, under a heading that says they do not join (`ui/recordings.rs`), the
log has a line for each part once its end is known, and for a recording lost
in mid-show at once (`logs/watch/recordings.rs`), and a headless run's
summary has `output.recordings`. So a Stop while a restart waits, which
reads finished at once, and an ffmpeg that ended by itself and was not
started again now both say what became of the file, and a finish's note
speaks of "the last file of the recording" when the show is in several. The
reason of a failed session passes the stream key's filter only where it
quotes ffmpeg (`output/ended.rs`), as does the tee's reason for a recording
it gave up (`ac-output/src/recording.rs`), so a key that is an everyday word
no longer blanks the app's own words; the filter leaves a mark that is
already there whole.

A window that the operator closes during a show says how the output ended
(`ui/farewell.rs`, `ui/shell/leaving.rs`). The shutdown gives back what the
engine's newest snapshot says of the output (the state, the finish's note,
the files as the Output card lists them, the one file that the card would
not list, and their folder) whenever the operator has not had that end in
front of them: the shutdown itself ended the session, or the end had been on
screen, unchanged, for less than five seconds in all
(`ui/farewell/witness.rs`; a Stop followed by a quick close ends on either
side of the shutdown by chance). Only time in which the window was drawn
counts, between frames at most half a second apart, and only frames that had
the Output panel's words of the end wholly in sight
(`Console::end_in_sight`: not scrolled out of the side panel, no form over
the console) in a window that had the keyboard (egui's `focused`). The last
is there because the app repaints every 30 ms whatever lies over its window,
and eframe stops drawing only a window that is minimized or that the system
reports as wholly covered. A window in front that another program's floating
window lies over, or that hangs half off its screen, still counts: the app
cannot know. With the tests' studio the window as it opens (1440 by 900)
cuts off a list of two files under a failed output, so that end is said
again at the quit unless the operator scrolled to it. Every such farewell
goes to stderr. When it is anything but a clean finish (the output failed, a
note, a show in more than one part, a file that needs a look), the window
stays up on a card with it. The card settles for a second and a half,
counted from the first frame after the shutdown's, in which it holds a close
request back and its button is not live, so that what was pressed while the
window waited for its engine does not take it away; after that Quit Auto
Camera or a new close request lets the window go. While the card is up, the
repeats of a close key that is held down are taken out of each frame's
events before egui makes close requests of them (egui marks a press as a
repeat when it has not seen the key released; winit forwards the release of
a key pressed with Cmd, which macOS does not send by itself), so a held quit
key asks once however the system's key repeat is set. A close request that
follows one held back by less than half a second is held back too, for
someone who hammers the key or the close button; one a second apart is an
answer. The button answers all the while. A termination signal takes the
card away at any time, and it and the system's own Quit bring none up.

The engine publishes a snapshot as soon as its output has ended, before the
steps of its shutdown that can hang (`runtime/engine_thread.rs`). An engine
that is given up after 30 s is therefore read from its newest snapshot.
Where that shows the output ended, the farewell is the usual one. Where it
shows the session still under way, the engine never came to say how it ended
(it hangs in front of its output, which then ends once the app has quit):
that farewell says that how the output ended is not known, goes to the log
as well, and never keeps the window, since an operator who closed the window
and left must not leave a stream connected behind a card.

**A Start that could hang on a Mac, 2026-12-31.** GitHub's Mac job failed
once in a test that starts a recording: the output stayed "starting" for its
20 s and then could not be stopped within 12 s. The most likely cause is a
fault of the app's, in main since the engine holds the Mac awake. It fits
every number of that run, and the run was not made to happen again. macOS
has no call that makes a pipe and marks it close-on-exec in one step, so the
standard library makes the pipe and marks it with two more calls, and a
program that another thread starts between them inherits the pipe. The
engine started `caffeinate` in the instant in which the start's helper asked
ffmpeg for its encoders, with `Command::output`, which reads to the end of
the pipe and has no limit. With that pipe in `caffeinate`'s hands, the end
comes only when the session's hold is released. Every program is now started
through the new crate `ac-proc`. It lets one program be started at a time,
so that no start falls between a pipe's making and its marking, and it has
one time-limited run that takes a tool's exit as its end, not the end of its
pipes: a tool whose pipe someone else still holds gives its whole answer. A
start waits for another that is under way for ten seconds at most and then
fails with words that name the start it waited for. The keep-awake hold,
which the engine thread takes, waits a twentieth of a second: the engine
thread composes every frame, and a start that the system does not finish (a
first launch that it checks for seconds) must not hold it up. A hold that
waited to no end is tried again a second later and not at the next tick, and
the window's log says when a session that it noted as not held is held after
all, once that hold has lasted five seconds: a `caffeinate` that ends at
once is started again and again, and is never said to hold. No lock is held
across a start, and a stop needs no turn: a process group is killed by a
system call (`rustix`, the one new dependency, which also lets a run ask for
a tool's exit without waiting on it, so that the tool keeps its process id
until what it left behind was killed). A tool that a signal has only stopped
counts as still running, whatever the system answers for it. The crates'
three time-limited runs (the device listings, `-version`, ffmpeg's test
runs) and the two questions that had no limit at all are that one run now.
What an operator can meet that is new: an ffmpeg that does not list its
encoders within ten seconds fails the start in words ("ffmpeg did not answer
(-encoders): ...") instead of leaving it "starting"; an ffmpeg that hangs at
`-h long` costs ten seconds and the measured bitrate; a tool that has
answered and exited while something it started still holds its output has
that program killed a second later, with a warning in the log (target
`ac_proc`); a decoder whose start gave way to another program's for ten
seconds fails without the advice to install ffmpeg, and the readiness check
says of such a tool that it was not started, not that it does not run; and a
terminal's interrupt no longer reaches ffprobe, a device listing or one of
ffmpeg's questions, each of which now runs in a process group of its own, so
a headless run interrupted while it probes a file on a disk that stopped
answering ends when the probe's ten seconds are over and not at once. Clippy
refuses `Command::spawn`, `output` and `status` everywhere else, the tests
included (`clippy.toml`; `ac_proc::Guarded` gives a command `start`,
`finish` and `answer` in their place), and `ac-proc`'s own code and tests
fail the lint run when that file stops naming any of the three. The lint
sees only code that some lint run compiles, which is why the camera test
behind `capture-hw` is in the workflow's Mac-target run. It does not see
`Child::wait_with_output`, which three of the app's tests use on the app
itself, on purpose: an app that left a program behind with its output in
hand should not pass them. Linux cannot show the race, since it marks its
pipes as it makes them. What every system shows is the consequence, a tool
whose output stays open after it has gone: `ac-proc`'s tests,
`ac-output/src/abilities/tests.rs`, and a start in
`ac-engine/src/output/tests.rs`. `ac-proc`'s
`programs_started_together_inherit_nothing_of_each_others` asks programs
what they inherited: it tells (with `--nocapture`, as the workflow's Mac job
does in a step after its tests) how many of those started around the gate
inherited a pipe of another's, and requires that none started through it
did. On Linux that second half passes whatever the gate does. The gate does
not reach a program that a library starts by itself. On a Mac none of the
app's libraries does (their sources were searched: the file dialog and the
link opener can, on Linux only). The run covers that case all the same: the
answer is taken at the tool's exit, two seconds later than otherwise, and a
warning in the log (target `ac_proc`) names the tool and says that a process
outside its process group holds its output. A run keeps the first mebibyte
of each output and says when that is not all (`Finished::cut`, and a
warning); a test's `answer` fails then, so that the beginning of an output
is not compared for the whole, and it fails when an output was still open a
second after the tool's exit, whether the kill of the tool's group then
ended it (`Finished::leftover`: most likely the tool left a program of its
own running, which is concluded from when the pipe ended, not seen) or not
even that (`Finished::held`), which `Command::output` used to wait for.
`run`, `status`, `finish` and `answer` give their program nothing to read
and a process group of its own. A terminal's interrupt does not reach such a
program, so a tool that a test started runs to its own end when the test run
is interrupted. Not covered: sockets, which have the same gap (the app's one
socket is the encoder's sound input, whose writer ends it by a shutdown that
the reader sees whoever else holds the socket); `ac_proc::alone` runs a
closure with a start's turn, for code that ever has to make a pipe or a
socket by hand. A test that keeps the turn for long holds up every start of
its test program, so those tests are test programs of their own
(`ac-proc/tests/turn.rs`, `ac-output/tests/keep_awake_turn.rs`). Two tests
keep it for a fraction of a second inside shared test programs (the engine's
retry rule, the run's own hold): every stand-in there waits twenty seconds
for its turn, and a new test that started a program with the hold's own
twentieth of a second would fail now and then, beside them or beside any
start on a busy machine. A detector sidecar that the system no longer knows
as the app's child is not signalled by its id, as no tool is
(`ac_proc::not_ours`); after any other failure of that question the child is
still the app's, and is killed. A session's start takes its hold before it
launches the helper that starts ffmpeg, so that the engine thread does not
meet that start (no test can tell that order from the other).

The first runs of this on Macs found two older tests out. The two stream
tests that stop while the stream waits on a silent ingest
(`ac-output/tests/stream.rs`) stopped in the first instant of a connection
attempt and required ffmpeg to end by itself. Whether it does hangs on the
machine's timer there: ffmpeg's fifo has up to sixty packets to drop before
it can end, one after each sleep of 10 ms, and when that outlasts the two
seconds between attempts it begins another attempt of five seconds and is
killed at the finish's limit (with sleeps that end 70 ms late, every second
run, on the code before this change as on it; once on GitHub's macOS
runner). They stop well into an attempt now, when the fifo has overflowed
and is thrown away as the attempt fails, and require that ffmpeg began no
further attempt: 28 runs without a failure, on timers exact and coarse,
beside busy loops, and with ffmpeg 6.1, 7.0 and 9.1.

**An ffmpeg that takes no notice of a signal, 2027-01-01.** Run as the app
runs it, without a keyboard, ffmpeg 7.0 to 7.1.1 and 8.0 act on a `SIGINT`
or `SIGTERM` only once a second one has come (`fftools/ffmpeg.c`; 7.1.2 and
8.0.1 put the look at the first back). The development Mac has such a one
(7.1.1). The app sends ffmpeg no such signal, so nothing of the app's hangs
on it, and someone's `killall ffmpeg` costs a show nothing there: it goes on
in its one file, and at its end the output says that the recording is
complete and that ffmpeg exited with 255. Two tests failed with such an
ffmpeg, because they waited for it to end by itself:
`an_interrupted_ffmpeg_exits_badly_over_a_recording_it_finished`
(`ac-output/tests/ffmpeg.rs`) and the show whose encoder is told to end
(`apps/auto-camera/tests/end_to_end.rs`). Both take what the ffmpeg at hand
does now and hold the app to the whole of either outcome, and a new one
gives the app a stand-in that takes no notice (a shell around the real
ffmpeg), so that this outcome is run on every machine. The other kind has no
stand-in: an ffmpeg that takes no notice finishes its file only at the end
of every input, and its sound comes on a connection of its own. An ffmpeg
that ends when told to is therefore shown end to end only where the real one
does (GitHub's machines today, with 6.1 and 9.1). The whole suite passes
with a 7.0.2. That one was a statically linked build, which crashes as it
opens an MPEG-TS file unless `GCONV_PATH=/nonexistent` is set
(`docs/testing.md`): two tests of `ac-sources/tests/segment.rs` fail without
it. What Homebrew or a Linux distribution installs is not of that kind.

**What a restart forgot of the output, 2027-01-01.** The engine keeps how
its last output session ended until the next start, and the Output card, the
header and the window's farewell read it there. An Apply in Sources or
Settings starts another engine, which has had no session: the card went
blank the moment an operator who had just stopped a show changed a prompt
for the next one, and with it went where the recording is, the list of the
show's files and the note of a finish that needs a look. A window closed
after such an Apply said no farewell of an end that nobody had read, since
its engine knew of none. Now the app of the studio that is stopped hands on
how its output had ended (`ui/recall.rs`, `Recalled::of`: only an output
that finished, or failed with no restart pending), and the app of the studio
that starts lays it over every snapshot it reads while its own engine's
output has had no session (`Recalled::over`), for its frames and for its own
shutdown. What is laid over is the session's own (state, destinations, note,
files, statistics, loudness, frames); the mute, the sound offset and whether
the machine is held awake stay the running engine's. The operator's next
Start ends it, as it ends what an engine keeps of its own. The witness of
what the frames showed goes over with it, without the time the restart took,
so the five seconds of a reading count across a restart as one. The end is
handed on as well when the change does not start and the old studio runs
again; when neither starts it goes with the rest of what the window held,
and the stopped app has said it on stderr if it was unread. Tests: the rule
alone (6, `ui/recall/tests.rs`), two apps with a real recording between them
(4, `ui/app/tests/recall.rs`: shown, said word for word if unread, not said
when read before and after together, gone at the next Start) and through the
window's Apply (3, `ui/shell/tests/recalled.rs`). Planted faults: 33 of 33
caught. Not carried: the engine's alarms of that output, which the new
engine never raised, and anything at all across a relaunch of the app.

**A flash that no picture showed, 2027-01-01.** The end-to-end shows asked
each file for every whole flash of the sync clip, whatever the machine. A
flash is three frames long, and a file source whose sleep ends a tenth of a
second late hands out all three of its pictures and the one after them at
once: the flash is never the newest picture when the engine looks, and the
recording is right to lack it. GitHub's Mac runner lost three flashes of ten
that way in one show, with every frame on its grid. At a desk
`scripts/coarse_timer.py 100` lost one or two in four shows of nine and 130
in every show; 70 lost none, nor did 24 busy loops. The count now follows
what the run measured, as the windows do (`Load::flashes`): every whole
flash while no tick ran late and the machine's sleeps ended less than a
frame and a half late, one fewer for each tick late or skipped, and one
alone where sleeps were later than that. An engine made to look at its
sources for 100 ms of every 350 still fails it on a quiet machine, with 4
flashes where 8 were wanted. As before, a quiet run is asked for all but the
flashes at a file's two ends: a fault that cost a show one flash would pass.

Left out, and next: a show that could not be saved as the window closed is
in the log only. (A close request that reaches a window which draws no frame
was not asked about when this was written; it is now, see "A window out of
sight" above.) The window's process exits with status 0 whatever the
farewell says. A Stop that finds its ffmpeg gone already reads "finished"
with a note that begins "As it finished", as if the Stop had ended it; the
list beside it says the file stops where the output stopped. A file listed
as one that could not be checked is gone when it later proves empty, and
while a session runs whose recording was given up, its file reads "stopped
during the show" although it may hold nothing. A file whose end is read less
than a poll of the log's watcher (250 ms) before the operator's next Start
has no line in the log. A part that left no file and of which no loss was
told while it ran has its log line without the name that the line of its
start gave. A restart without its recording that is given no frame stays on
the list all the same. A stream alone whose ffmpeg is killed during an
outage still fails its session. The finish's limit of 8 s is short for a
stop in the first seconds of an outage (ffmpeg follows its first failed
attempt with a second at once, ten seconds in all): that kill costs only the
note, since the recording is finished first. After a second Ctrl-C nobody
finishes or kills ffmpeg: it ends by itself when its inputs close (1.5 s as
measured, recording complete); one stuck on a drive stays. And on a drive
that reports a failed write only when the file is closed (some network
shares) a recording can end with its index and still have lost data: neither
ffmpeg nor the check waits for that. The keep-awake hold is still a start on
the engine thread: its wait for a turn is a twentieth of a second at most,
but the start itself and the kill that ends a hold have no limit of their
own there; a thread of its own for the hold would take both away. A headless
run whose own hold could not be taken says so at its start and never takes
it back, though the engine goes on trying for each session: only the window
has the notes that say when a session is held after all. That a tool left a
program running is concluded from when its pipe ended; a look at the pipe
itself, whether anyone still holds it, would make it a fact. A quit while a
file on a disk that stopped answering is probed waits for the probe's limit,
since nothing ends a probe early. And the test of a source whose frames stop
(`ac-engine/tests/alignment.rs`) waits for five of its clip's sixty frames
to be shown, which a machine with six times as many busy loops as processors
did not manage in 1 run of 30; it says what the source showed when that
happens again. A Stop in the first second or two of a connection attempt of
an outage can outlast the finish's 8 s as well, on a machine whose timer is
coarse (the stream tests, above, say how): that kill, too, costs only the
note. A Stop that killed ffmpeg as soon as the recording's file is complete
while the stream waits would end both waits, and is not built.

## The camera's following, 2026-12-26

A shot's camera trailed anyone who walks. A framer axis is a critically
damped spring (half-life 0.45 s) behind a dead zone, capped at 0.4 crop
widths a second: behind a steady walker it lags by 0.65 s of their walk,
so they stand off the place their shot is composed for, on the side they
are heading for, and anyone faster than the cap walks out of their shot.

What is built (`ac-framing`: `axis.rs`, `pace.rs`, `Spring::follow`; the
module docs give each rule and its reason):

- While a pan or tilt axis moves it **carries its target's pace**: the
  spring runs in the frame of a goal travelling at that pace and answers
  only to what is left. At rest the dead zone rules as before.
- **The pace** is read off the ideal crops themselves: the smaller of a
  slow (0.35 s) and a fast (0.12 s) average of the frames' steps when
  they agree in direction, nothing when they do not; a step faster than
  two crop widths a second (a box the detector re-seats) is left out.
  Three rules more, for rows of targets that fooled that reading (limits
  2 and 4 below): a target that stays is waited for as long as its
  source's beat, and its step read over the time it took; a leap
  against the pace ages it, and the reading is held to the target's
  travel as a whole, leaps included; a fast average that has just
  turned round reads as nothing. A frame with no time and a target that
  is no number are passed over.
- What is carried is at most `framing.max_follow_speed` (new key, crop
  widths a second, default 1.0) and changes by at most 4 a second each
  second. The pan cap bounds the spring's own travel on top of it.
- **A subject that is not seen is not gone back for**: a camera that
  carried their pace glides to a stop along their way and stays there,
  instead of running past the place they were last seen and coming back
  to it.
- **A centre that follows is slowed before an edge of the picture**, by 2
  crop widths a second each second, and comes to rest on it. Before, an
  edge stopped a camera within one frame, also a long reframe's.
- `max_follow_speed = 0` is the camera as it was, to the last bit:
  replayed on the clip of people walking on, the trace is main's, tick
  for tick. Nothing in the window sets the key; a show needs no change.

Replayed on the three stage clips (five minutes each, director on Auto;
before is main, after is this build; shots of people, across):

| | sermon | people walking on | band |
|---|---|---|---|
| camera behind a moving subject, mean, crop widths | 0.100 to 0.041 | 0.305 to 0.073 | 0.049 to 0.055 |
| the same, 95th percentile | 0.223 to 0.094 | 0.951 to 0.284 | 0.150 to 0.096 |
| too little of the subject in the crop, of tracked time | 0.01 to 0.00 % | 15.70 to 3.91 % | 0.00 to 0.06 % |
| share of the time at rest | 90 to 91 % | 79 to 81 % | 87 to 88 % |
| turns a minute | 2.14 to 3.16 | 2.93 to 4.67 | 7.20 to 8.20 |
| of them not the subject's, 0.02 crop widths or further | 0.08 to 0.47 | 0.27 to 0.80 | 0.95 to 1.08 |
| hardest thousandth of its accelerations, crop widths a second each second | 0.8 to 1.5 | 2.9 to 4.0 | 1.1 to 1.7 |
| top speed, crop widths a second | 0.41 to 0.79 | 0.45 to 1.21 | 0.40 to 0.58 |

The program: on the clip of people walking on (two replays) the wide is
on air 5.9 % of the time instead of 9.8 %, 14 of 78 cuts lose their
subject on air instead of 20 of 82, 8 stretches are shorter than four
seconds instead of 20, and a person is on air 18.7 % instead of 16.2 %.
A person's shots are without a picture 134 times instead of 156, and 73
of those begin with the box outside the crop instead of 94. On the
sermon and the band the program is the same: as many cuts for the same
reasons, and every subject on air as long to within a second. On the
demo stage (two minutes, Auto) the wide falls from 30.4 % to 4.1 %
(Talk) and from 18.8 % to 4.2 % (Music), and cuts that lose their
subject on air from 6 to none in both.

The second pull request (how the pace is read: limits 2 and 4 below),
2026-12-30, the camera as first merged before and the new reading after.
On the three clips, by the port on their recorded targets: for people at
the full rate nothing changes (behind a moving subject 0.041 and 0.041
on the sermon, 0.073 and 0.075 on the clip of people walking on, 0.055
and 0.054 on the band, and as many turns); for the things on the
sermon's stage the camera turns back after a re-seated box 13 times
instead of 30; and with the walk-on clip's targets shown on every third
frame, as from a source at ten frames a second, people are 0.088 behind
instead of 0.164 and too little in the crop 4.4 % of the time instead
of 8.2 %. Those are the port's numbers for the reading as first
written, which remembered two beats and not three and was not yet
reviewed. The reading as merged has run on the demo stage (next
paragraph) and not yet on the clips: replaying them with it is the
first thing to do next (`follow20.py` gives the port's numbers, and
`--ports` checks the port against the build's own crops).

On the demo stage both builds ran in the evaluation runner, which gives
them the same tracking tick for tick (the demo studio with `mode =
"auto"`, `eval-runner --config ... --seconds 120 --latency-ticks N` for
N of 1, 2, 3, 4 and 6, both director profiles). A shot is without a
picture for half a second or more, its box outside the crop, 28 times
instead of 42. Of the spells that long on air, 3 of 39 begin with the
camera behind a moving box instead of 10 of 41; the rest begin with a
subject the tracker does not vouch for, or with a box that leaps. The
programs lose a subject on air as often (36 of 107 cuts, 34 of 109).

**Do not compare two builds on the live demo** (`--demo --headless`):
its tracking depends on the tick a discovery answers in, which is the
threads' timing and differs from run to run and from build to build. A
Talk run of the new build there had one cut that lost its subject where
the build before had none, and it was the tracking's run, not the
camera: in the runner, at the latency whose tracking that run had, both
builds have that cut.

The reading of the specification: its peak pan speed (C.4, 0.25 to 0.5
crop widths a second) is taken as a limit on how fast a shot reframes,
not on how fast it may go with its subject; as a limit on all travel it
leaves everyone who walks faster outside their shot, against C.3. The
evaluation's default `max_pan_speed` is therefore 1.5 (0.5 and the pace
carried); a show whose cameras carry nothing should be judged at 0.5 in
its own thresholds file. The scorer measures the picture's speed, so it
no longer tells a reframe that is too fast from a walk that is followed:
a measure of the camera's speed across its subject is not built.

What it costs and what is not done:

1. The camera turns more often (table), and a sudden stop is overshot by
   what the camera needs to stop: 0.055 crop widths from 0.3 a second,
   0.11 from 0.6, 0.2 from the fastest pace carried. It then comes back.
2. **Leaps in a row** (`pace.rs`, "Leaps"), cured in a second pull
   request: a box that leaps on every frame, or creeps one way and is
   re-seated the other over and over, held or biased the reading, and
   the camera stood two thirds of a second of the pace off its subject
   for as long as that lasted. Now, after a walk at half a crop a
   second, a flicker of a tenth of the crop has the camera run on 0.14
   and back within 0.05 in two seconds (it stood 0.3 off); a creep of a
   tenth in six frames and back, 0.02 off (0.31); a box that steps back
   and forth under the leap line lets it rest (it never did). The
   price, each row with a test of its own: one re-seat backward in a
   walk slows the camera for a second or two (0.014 crop widths behind
   two seconds after a re-seat of a tenth, 0.046 after one of 0.3); a
   leap far against the pace silences it for longer (two crop widths
   against 0.3 a second: 1.9 s); a leap is held for a second or two
   against a walk the other way that begins after it (0.04 further
   behind a second into the walk); and a walk that goes on under a box
   that leaps on every other frame loses its pace within two seconds
   and is followed by the spring alone (at half a crop a second under a
   flicker of a tenth: 0.09 behind after one second and 0.39 after
   four, still 0.3 nearer than the camera that carries nothing). Not
   built for that last one: a pace aged toward the rate the leaps
   themselves leave, in place of toward nothing. It is the thing to try
   if footage shows such a walk.
3. Against its subject's way a reframe is bounded by the two caps
   together, not by the pan cap (`axis.rs`, "Two caps"). Since the
   second pull request what is carried is held to its cap on every
   frame, after its change is bounded and not before: a crop that
   narrows quickly after a stalled frame takes it down at once, where it
   was over the cap for a few frames.
4. **A source slower than the program** (`pace.rs`, "A target that
   stays"), cured with it: a target that is exactly the one before read
   as nothing and then as twice the pace, so that a walk shown on every
   third frame was all leaps and was lost. Such a target is now waited
   for as long as the longest of its last three times between changes
   (a quarter of a second at most), and its step read over the time it
   took: a walk at 0.8 crop widths a second, shown on every third frame,
   is followed 0.04 behind, 0.03 of it the age of what is shown, and a
   walk from a camera at 25 frames a second under a program at 60 (new
   targets after two, two, three, two and three frames) is read within
   6 % of its speed. Left: the first change of a walk, and a time longer
   than the three before it, are read frame by frame as before (27
   frames a second under 60: a walk reads up to 28 % slow); a re-seat
   that a slower source shows is waited for like a step, so that over a
   beat of three frames one of under a fifth of the crop passes for a
   step (one of 0.15: the camera moves at up to 0.33 crop widths a
   second where the spring alone moves at 0.17, and ends 0.006 past its
   place); the spring's goal is as old as the frame shown. The engine
   telling the framer when its source had a new frame, in place of the
   test for an equal target, would cure the first and the last of
   these. The re-seat it would not: in one step a sprinter shown on
   every third frame moves as far, and only the frames after tell them
   apart.
5. Not built: look room ahead of a walker and a lead by their speed, a
   pace kept up while the subject is not seen, a cap on the camera's
   acceleration, a shortest hold at rest (all C.4).
6. At the start and at each turn of a walk the camera is about a tenth
   of a crop behind for a moment (the dead zone, then picking up the
   pace). That is the director's line for a settled camera, so a take
   that falls there may still wait its half second.

Tests: `ac-framing` `spring.rs`, `pace/tests.rs` with `tests/stays.rs`,
`tests/leaps.rs` and `tests/rates.rs`, `axis/tests.rs`,
`controller/tests/follow.rs` with `follow/edge.rs`, `follow/lost.rs`,
`follow/noise.rs` and `follow/slow.rs`; `ac-engine`
`config/tests/framing.rs`, and the director's stage tests
(`core/tests/turns.rs`, `turns/doubt.rs`) with both cameras. Of 199
faults planted by hand in this code, 198 fail a test and one is the same
program (`/mnt/project-files/handover/mutate_follow.py`). An independent
review of the second pull request found nine things: each is either
changed in the code or a limit above with a test of its own. The numbers
above come from `follow16.py`, `stand12.py`, `stand13.py`, `stand14.py`
and `same16.py` beside it, which read traces; `follow16.py` also holds a
port of the axis for trying a rule on recorded targets before building
it, and `follow20.py` the port with the later rules as built, each of
which can be switched off.
The port is within a thousandth of a crop of the build's crops on
the sermon and the band, and within a fortieth on the clip of people
walking on, whose subjects sit on the picture's edges (a trace does not
hold the zoom's speed, which a camera on an edge is given).

**A time step that is no time, 2027-01-01.** The framer promises that its
crop lies inside the picture after every step, and said so "for every finite
time step". That was not true of all of them. Over a step of more than about
1e300 seconds one term of the spring's closed form is past the largest
number while its decay has long been nothing, nothing times that is no
number, and a spring that took the result kept it: a crop without a
position, for good, since every later step starts from it. A step of
infinity, or one that is itself no number, did the same, and under a speed
cap below nothing the value moved by the cap's size on every step, past a
goal that was nearer. No show could meet this: the engine's clock is a
`Duration`, the longest step it can make is 1.8e19 seconds, and the spring
is sound far beyond that. It was a fault of the crate's promise, found by
asking the promise for what it says.

Now (`spring.rs`, "Steps and goals that are none"; `axis.rs`;
`controller.rs`) a step whose result is no finite number ends on the goal at
the goal's pace, which is what the formulas tend to as the step grows; a
step that is no time and a goal or pace that is no number move nothing; a
cap that is no speed is no cap; the goal of a subject not seen stays a
number over a step without end; a wall that moved within a step too short to
tell its speed by counts as one that stands; a target that is no number is a
frame without a target; and a new framer is given a place by any crop (the
widest for a width that is none). The promise now reads: for every time step
and every crop. Ordinary steps are the ones they were: ten million random
steps of the spring, with and without a pace, a cap and a half-life, gave
the same bits as the code before.

Tests: every combination of fourteen kinds of number (ordinary, the ends of
what a float holds, infinities, none) for the goal, the pace, the step, the
half-life and the cap, from thirty finite springs, 16 million steps that
must each leave a finite spring; the named cases; an axis walked through
48,000 steps of which one in seven is odd, with targets that are no number,
springs that snap and walls that jump; and the whole framer through eleven
odd steps, seen, unseen and shown a crop that is none, each followed by two
ordinary minutes that must end at rest on the target. Twenty-six faults
planted by hand in the change each fail a test.

## The director's choice of shots, 2026-12-25

On stage footage the director on Auto showed things that stand still (a
guitar, a monitor speaker) and almost never the person who walks: 0.8 % of
program for the walking speaker in five minutes. Cause: a shot's quality
was the tracker's fit times how close its camera is to its ideal framing.
A person who walks and turns fits their template 0.80 at the median
against 0.97 to 0.99 for still things, and a camera that follows someone
trails them and is never "settled". Neither says the shot is worse.

A first cure (quality as below, equal scores taking turns) put the walker
on air (21 % of program in eight turns) and lost the lower prompts: with
every good shot at exactly 1, a prompt level with seven or more shots
refilled the 60 s of the recency penalty by itself, and no lower prompt's
shot ever led (a band's drummer had no turn; guitars went from 34 % to
none). What is built now:

- **Quality** (`ac-engine` `catalog/score.rs`) is whether the picture
  shows the subject: 0 unless the subject is believed
  (`SourceVision::is_sure`), else the share of what the shot is meant to
  show that lies inside the crop, ramped so that it is exactly 1 for a
  shot that shows its subject. A camera at rest (its ideal crop within
  the framer's dead zones, `ShotFramer::slack`) counts as showing all it
  is meant to; one that travels is measured by its bare crop.
- **Turns** (`ac-director` `turn.rs`): whose turn it is goes by claim,
  weight times time off program, the weight being quality times 1.5 per
  priority level. Subject shots that show their subject come before the
  wide, the wide before poor shots. The suggestion changes only when
  another shot has led it by a tenth for 0.75 s. Proved in the module
  docs and checked by property tests, for shots that stay eligible: no
  shot is left out (a bound on the wait), and a heavier shot never has
  fewer turns than a lighter one. A shot never on program counts as
  having waited a minute more.
- **Doubt** (`ac-director` `doubt.rs`): a shot whose quality drops under
  the fallback floor counts, for up to half a second, as it was before
  the drop, wherever it stands in the queue; nothing is taken on a tick
  the suggestion is in doubt. Without it a tracker that blinked on every
  other frame cost its shot every turn.
- **Settling** (`ac-director`): a due take waits up to 0.5 s while the
  suggested camera is short of settled (0.6). Settledness is in no score.
- **Yielding** (`ac-director` `director/take.rs`, where the take rules
  now live): a due take does not go to a suggestion that a shot of a
  better tier leads; it waits for that shot, one hold (0.75 s) at most.
  Before, a cut that fell due while a subject shot was a moment from
  replacing the wide as the suggestion went to the wide, which was left
  for that shot at its minimum dwell.
- Tests: `ac-director` `director/turn_tests.rs`, `doubt_tests.rs`,
  `rotation_proptests.rs` and the oracle in `proptests.rs`; for the take
  rules `settle_tests.rs`, `take/tests.rs` and `take/proptests.rs`
  (random stages, every tick a due take did not go on explained);
  `ac-engine` `catalog/score/tests.rs`, `vision/tests/sure.rs`,
  `core/tests/turns.rs`
  (a drawn stage with a real tracker: a walker and a stander share the
  air; in `turns/doubt.rs` the tracker blinks) and
  `core/tests/settle/director.rs`. Faults planted by hand in each rule
  fail a test (the pull request lists them).
- Known limits, in the order they are to be cured. The module docs of
  `turn.rs` state each (*New shots*, *Jump cuts*, *Few shots*).
  1. **Newcomers.** The fixed credit of one window is wrong at both ends:
     in a round shorter than the window a subject found again under new
     numbers has a turn per number, and on a full stage a person who
     walks on waits minutes (164 s among twelve shots in the Talk
     profile). And a subject the tracker has only just found again goes
     first the moment it is good, because its claim grew while it was
     lost: on a replay of people walking on, 9 of 41 turns ended on the
     wide within 4 s, 5 of them on shots that had been good for under
     3 s. To build: a shot stands in the first tier only once it has been
     good for a few seconds, and leaves it under a lower line; a newcomer
     is credited with the longest wait among the good shots at its first
     sight; a newcomer whose picture was on air lately under another
     number inherits that wait; and a claim does not grow while its shot
     is not good.
  2. **A shot that is a jump cut from every other good shot is never cut
     to.** Three people side by side on one camera with one framing each:
     the outer two alternate, the one in the middle has no turn, whatever
     the priorities. With two framings each the six shots share evenly
     (`turn_tests.rs`). The cure is built and held back: a jump cut bars
     a cut, not a turn; the barred shot with the largest claim is owed a
     turn and is reached by way of the wide
     (`/mnt/project-files/handover/ways-on-main-feb26b2-2026-12-25.patch`,
     one commit on feb26b2). Replayed on the stage clips it changed
     nothing where every subject has two framings. On the clip of people
     walking on it put the wide on air more (11.3 % against 9.7 % over
     nine replays each): a shot whose claim had grown while its subject
     was lost (limit 1) was owed a turn, the wide went on air for it, and
     the subject was lost again before the turn came. To merge once
     limit 1 is cured, after the same replays.
  3. **The suggestion is chosen a turn ahead**, when the shot before it
     goes on air, so a heavier shot's faster-growing claim is read a turn
     early. On a small stage a priority level counts for less than the
     arithmetic says (among five shots, two levels up give every third or
     fourth turn where the weights say 32 %; among three, one level gives
     nothing), and a take that falls a tick late can swap two near-level
     claims. The cure to try: compare the claims as they will stand when
     the take falls due, `weight x (waited + time left to the longest
     dwell)`, which does not change during a dwell.
  4. **A subject that changes its look where it stands** (turns round, or
     the stage lights change) stayed "not sure", and so off air, for as
     long as the detector's boxes agreed with its box: an agreeing
     detection re-anchored the box and left the tracker with its old
     template. Cured 2026-12-26: the look that finds a subject whose
     tracker has let go of it starts that tracker again on what the
     subject looks like now (`ac_subjects::associate`,
     `SubjectRecord::has_let_go`), and the subject is sure again from
     the frame that answer arrives on (`vision/tests/renewed.rs`).
     Replayed on the three stage clips (five minutes each, director on
     Auto) it does no harm and little good, because the clips hardly
     hold the case. Sermon: the program is the same tick for tick; the
     shots of the prompt "person" are without a picture 32 times instead
     of 42, once instead of 5 times for half a second or more. Band: one
     subject lost on air in 37 cuts and 1.7 % wide, as before. The clip
     of people walking on, two replays: 20 of 82 cuts lost their subject
     on air against 19, wide 9.8 % against 9.4 %, a person on air 16.2 %
     in both; microphones were given 80 numbers instead of 86 and went
     from tracked to lost 87 times instead of 116. What those losses are
     instead: that clip is the sermon cropped to a window the speaker
     walks into and out of, so its people are lost at the window's
     edge, and of a person's 156 spells without a picture 94 begin with
     the box outside the crop (the camera, not the tracker). The long
     spells of guitars, nearly all with the box inside the crop, are as
     many as before (12 on the sermon, 38 on the band), so they are not
     a tracker left with an old picture: either the detector did not
     find the guitar for three seconds, after which a subject is not
     believed whatever its tracker says, or the tracker cannot tell it
     from a look-alike. The trace does not say which; it should carry
     why a subject is not believed. Two tracker settings tried on the
     same replay, neither kept: a working picture 640 wide (wide 6.0 %
     against 9.0 %, as many losses on air, a person on air 11.9 %
     against 16.2 %) and a template that learns from fits of 0.65 (worse
     on every count: wide 14.4 %, 19 losses on air against 9).
- Done since: a camera keeps up with someone who walks ("The camera's
  following" above), so it no longer counts as travelling all the way
  and their takes no longer wait; a take that falls on the start or a
  turn of a walk still may. Not done: a term for activity (who moves or
  speaks); turns by subject rather than by shot.

## Sound at the start of a session, 2026-12-25

A show's sound could sit out of step with its picture from the first frame
to the last, either way, with nothing later to correct it. Both are cured
in the pacer (`crates/ac-engine/src/audio.rs`, "Starting"):

- **Late.** A source that was late when the output started (a file's audio
  decoder still starting, a stall) brought, with its backlog, audio from
  before the session's first frame, and it stayed in up to the lead limit:
  every beep of an end-to-end show whose audio decoder starts a second
  late was 133 ms late. That audio is now cut, to the frame.
- **Early.** On a busy machine the tick before the session's first took
  its audio late, the session began that much short, and within the 100 ms
  slack no silence made it up. The output controller now tells the pacer
  how late that tick was, and beyond 20 ms the session begins with silence
  of that length.
- Not covered (the module docs say why): a source less than 100 ms late
  whose backlog then trickles in, and a sound board's timestamp glitch
  within about a tenth of a second of the output's start.
- The end-to-end shows and the stalled-drive test no longer fail on a busy
  machine for what the design allows there. They read the run's own counts
  of late ticks and dropped frames, keep the exact claims for a run that
  had its CPU, and bound the rest.

## Production pass, 2026-12-21 and 22

Branch `claude/project-thread-ihvhfg`, one pull request against `main`
([#39](https://github.com/NoahIsCool/auto-camera/pull/39)). It contains the
source picker (PR #37) and the stage detection fixes (PR #38) and builds on
them. Everything below was built and tested in the cloud on Linux with
ffmpeg 6.1 and stand-in detectors. On 2026-12-22 the head of that morning
(`e2c2df7`) was also built, tested and run on Noah's Mac with OWLv2 on
CoreML and the two stage clips; see "Mac run" below for what that found and
what was changed since. **Still not run anywhere: a camera, the window (the
Mac's screen was locked), a real ingest, and footage of someone walking
onto the empty real stage.**

What it changes, by what the operator sees:

- **People who walk on are followed.** A detector's answer is up to three
  seconds old. The tracker now remembers the frames since and walks a new
  subject through them, instead of looking for it where it stood when the
  detector looked. Subjects survive two missed detector passes at any
  cadence, so cameras sharing one model need no tuning. The subject store
  admits, re-identifies and displaces by rules that hold with twelve
  subjects, objects, groups and hidden subjects.
- **Small and far-away subjects.** OWLv2 can also look at magnified tiles
  of the picture ("Look closer for small or far-away subjects (slower)" in
  Settings, on for a new studio). A pass is then about three looks.
- **Settings in the window.** Sound input, detector and output are set in
  Settings…, sources in Sources…; both keep the operator's prompts and
  typed text across the restart, refuse while the output is live, and put
  the studio file back when a change does not start.
- **The window always opens.** A studio that cannot be read or started
  opens on a card with the reason and the ways out. The app finds its
  studio from any folder, and a plain launch opens the saved show.
- **The output looks after itself.** ffmpeg that dies mid-show is started
  again with a backoff; a recording drive that fails or hangs does not
  take the stream with it; an existing recording is never overwritten; a
  silent ingest is given up after five seconds; the stream key is hidden
  wherever it could be printed.
- **Alarms that say what to do.** No detector results, a slow detector, a
  stopped engine, a failed recording and an output restart each say so in
  plain words.
- **Quitting cannot hang or lose the recording.** Every join has a limit,
  the recording is finished before anything that can hang, Cmd-Q asks
  during a show, and the window says "Closing Auto Camera…" while it
  waits.

### Mac run, 2026-12-22

Run headless on `e2c2df7` in a worktree under `scratch/pr39` of the Mac
checkout, with `.runtime/showcase/{sermon,band}/wide.mp4` read from the old
prototype folder. The report and the per-run traces are on the Mac in
`scratch/mac-checks-pr39.md` and `scratch/pr39-run/`.

- The manual gates pass with the Mac's ffmpeg 7.1, apart from two tests in
  `ac-output/tests/recording.rs` that assumed `ulimit -f` counts 512-byte
  blocks in every shell (bash counts 1024). The tests now measure the
  block (2,535 of 2,537 tests passed before that fix).
- OWLv2 on CoreML takes about 0.19 s a look, and no frame was late.
  "a guitar" and "a microphone" get boxes of their own.
- **Found: subjects were replaced about once a second.** On the sermon clip
  58 detector passes created 63 subjects and retired 51 (the band clip: 25
  and 13). Four prompts shared the twelve slots, three each, and the stage
  has more guitars and microphones than that. The scores were steady (a
  median change of under 0.01 from pass to pass), so it was not noise. The
  chain, read from the store's events:
  1. The speaker's hand-held microphone is about 10 px wide, too small for
     the fast tracker to start on, so nothing moved its subject. Each pass
     found it somewhere new, admitted it again in the slot of the weakest
     microphone on a stand, and left the old box on nothing until it was
     lost five seconds later.
  2. When such a box was lost, its slot went to the first prompt in name
     order with something waiting, the fourth guitar. "A microphone" then
     took a slot back by fair share from a guitar that had done nothing,
     and that guitar took it back a second later: two guitar subjects per
     lost microphone.

Changed since, in eight rounds in `ac-subjects` and one change to the
tracker in `ac-vision` (the reasons are in the module docs of `associate`,
`associate/admit`, `associate/reidentify`, `associate/bystanders`,
`associate/places`, `associate/given_up`, `associate/one_thing`, `trail`
and `scores`, and of `tracker/track`).

The first round (`b5149b0`):

- A subject without a tracker that a pass did not find goes with the
  detection that turned up near by, as far as someone carrying it walks.
- A newcomer must beat the best score a subject had in the last ten
  seconds (`score_memory`), not its newest: one poor look costs nothing.
- A newcomer entitled to a slot takes the one of a box on nothing first.
- A thing that already stood there without a subject (the eighth
  microphone stand) is never taken for a subject that moved.
- A lost subject's slot went back to its own prompt first, and a subject
  that one look admitted, without a tracker, was retired by the next pass
  that did not find it (both reworked in the second round).

The same runs again on the Mac, on `b5149b0`. Subjects created and retired
in the minute of each clip:

| Run | `e2c2df7` | `b5149b0` |
| --- | --- | --- |
| Sermon, Look closer on | 63 and 51 | 21 and 9 |
| Sermon, Look closer off | 53 and 41 | 34 and 22 |
| Sermon, 16 slots | 56 and 40 | 41 and 25 |
| Band, Look closer on | 25 and 13 | 29 and 17 |
| Band, Look closer off | 19 and 7 | 22 and 10 |

The hand-held microphone had 15 subjects in the minute before and 2 after,
all 2,592 tests passed on the Mac, and a look still took 0.19 s. So the
chain above was gone, and the band clip was no better. The events of those
runs showed two more causes:

3. On the band clip "a guitar" also found two faint boxes, each for one to
   three looks at a time. Each time one turned up it took a slot from
   "a person" by fair share, held it for the few seconds a subject is kept
   without being found, and lost it to one of the people waiting.
4. On the sermon clip a subject that was lost for a moment (a guitar on
   its stand while the speaker walked past it, the speaker missed for a
   few looks) gave its slot to something that had stood by, and took it
   back by its better score when it was found again: two subjects made
   and two retired for one walk past a guitar.

The second round (`c2ee0c8`):

- **Another prompt's slot is only for a thing that has been there**: found
  by three looks running (`STEADY_LOOKS`), where it stands or as it walks.
  A candidate of the subject's own prompt still needed only the better
  score, and room or a free slot is still taken at once.
- **A lost subject is expected back** for `reidentify_s` (four seconds):
  its slot goes only to what may be its own thing (of its prompt and size,
  and not something that stood by while it was found), and still counts
  for its prompt.
- **One look is not a subject, but not nothing either.** A subject that
  one look admitted, without a tracker, is lost by the next pass that
  does not find it. Its slot is free at once, and it is retired after
  those four seconds (`RetireReason::Unconfirmed`) unless it is found
  again where it was, as the same subject.

The runs again on the Mac, on `c2ee0c8` (2,626 tests passed there; a look
still 0.20 s):

| Run | `e2c2df7` | `b5149b0` | `c2ee0c8` |
| --- | --- | --- | --- |
| Sermon, Look closer on | 63 and 51 | 21 and 9 | 23 and 11 (again: 22 and 10, 22 and 10) |
| Sermon, Look closer off | 53 and 41 | 34 and 22 | 25 and 13 |
| Sermon, 16 slots | 56 and 40 | 41 and 25 | 38 and 22 |
| Band, Look closer on | 25 and 13 | 29 and 17 | 16 and 4 (again: 23 and 11, 17 and 5) |
| Band, Look closer off | 19 and 7 | 22 and 10 | 12 and 0 |

Read these with care: the same build and settings gave 16, 17 and 23
subjects on the band clip, because the detector is ready at a slightly
different moment each run and its looks fall on other frames. A few
subjects between two single runs mean nothing. What the events and the
detector's own numbers showed (the Mac also logged how often each thing
was found):

- Everything that holds a slot and is found by four looks in five or more
  kept one subject for the whole minute.
- What is left sits in things found by one to three looks in five (thin
  or faint boxes), and in the two things that move on the sermon clip:
  the walking speaker and the microphone in their hand.
- Each clip is 30 s long and loops. At the loop the speaker jumps across
  the stage, which costs about two subjects each time and repeats every
  event one loop later. A service does not do that.
- A lost subject's slot, kept for it, went on the very next look to
  something else of its prompt and size that the detector had found for
  the first time: a stand's microphone for the one in the hand, a faint
  box beside a guitar while the speaker walked past it (and that cost two
  more subjects when the guitar came back).
- Two looks instead of three (`STEADY_LOOKS`) made no difference that
  could be measured on these clips.

A second independent review of that round found no crash and nothing it
made worse, and gaps that show where small things without a tracker are
found by fewer than about four looks in five. The third round closes
them.

The third round (`894522f`):

- **One look takes nobody's slot.** A slot that is somebody's, a
  subject's that is there or a lost one's that is kept, goes only to a
  thing that an earlier look had already left over. Before, a
  better-scoring thing found on every other look took the weakest
  subject's slot with each look that found it and lost it with the next:
  two subjects made and two retired every two seconds on a stage where
  nothing moved. Room and free slots are still taken on the first look.
- **What stands by is remembered for longer.** A thing that two looks
  found without a subject is remembered for `retire_after_s` (30 s), not
  for three seconds, so a stand the detector finds now and then is not
  new each time: the subject next to it does not hop onto it, and it does
  not take a slot kept for a lost subject. What a single look found is
  still forgotten after three seconds (six in a studio).
- **A thing's own trail does not bar it from its subject**: what was left
  over on a subject's way is forgotten when the subject is found again.
- **Steady is three of the latest four looks**, so one look that misses a
  walk-on does not start their count again.
- Between two prompts that hold as many subjects, a fair share takes from
  the one given a subject last. A score above 1 or that is no number is
  dropped with its box.
- A headless run's summary says why subjects were retired
  (`subjects_retired_by` per source), which a build with an added print
  was needed for on the Mac before.

What this costs someone who walks on: nothing while there is room or a
free slot. On a stage whose slots are all held by things of their own
prompt, which they outscore, they are framed with the second look that
finds them (a second after the first, at one look a second). Where the
slots are all held by *other prompts'* things, with the third look, or
the fourth if one look in between missed them.

A third independent review, of that round, found four more ways in which
subjects are replaced on a stage where nothing moves. Each was reproduced
before anything was changed; the fourth round fixes three of them, and
the fifth takes more than half of the last away once a show has run for
some minutes.

The fourth round (`5f73b90`):

- **The boxes of a look are matched to what the store knows in one step**
  (a new phase, `associate/places.rs`). A microphone is about ten pixels
  wide and the detector puts its box a few pixels to one side from look
  to look, so two boxes on it hardly overlap. A subject's own box, six
  pixels aside, was taken for the stand next to it: barred from its own
  subject and given another microphone's slot, which left two subjects
  on one microphone and retired a steady one. Now the boxes that overlap
  no subject are assigned together, per prompt, to the narrow subjects
  the look has not found yet and to the things standing by, so each box
  goes where the look as a whole fits best.
- **A second box on one narrow thing is dropped.** The detector's own
  duplicate filter works by overlap and lets a second box through on a
  thing that narrow; it used to become a second subject.
- **Only the box that continues a thing standing by is that thing.**
  Someone found again beside a person who stands by, their boxes
  overlapping by a third, was taken for that person, got a new subject a
  look later in somebody else's slot, and the old one was retired.
- **Only a subject found somewhere else forgets a trail.** A subject
  found again where it was used to wipe the history of whatever had been
  left over since its look before. That cost a waiting guitar its looks,
  and a walk-on up to two seconds.
- What only a late result (about an older frame) had found handed looks
  on to whatever the next look found near it; it hands on none now.

On the review's simulated stages (twelve slots, four prompts, eight of the
microphones in pairs 19 px apart, every box shaking from look to look),
subjects retired a minute: with a shake of 4 or 5 px 0.02 to 0.04
(before: 0.11 to 0.53), with 6 px 0.15 to 0.29 (before: 0.63 to 1.11).
Its walk-on measurements stand: among things of their own prompt the
second look, among other prompts' the third, one look later after a
look that missed them, 300 runs of 300 each.

The fifth round (`0bbc292`) is the review's largest finding:
a thing the detector finds only now and then traded slots with steady
ones. Two looks made it known, it took the slot of a subject of its
prompt that it outscored, the looks missed it for a few seconds, its
subject was lost, the slot went to whatever waited, and it started again.

- **The store counts the looks running that find each subject.** After
  five (`PROOF_LOOKS`) the subject has *stayed found*, and keeps that:
  the detector does find its thing.
- **A place where such a thing let two subjects down is remembered**
  (`associate/given_up.rs`). A subject is *given up* when two looks had
  found it, five running never had, it was then lost for as long as a
  slot is kept, and its slot went to something that waited. The first
  time the store only remembers the place. When the next subject there
  is given up as well, the place owes: what its prompt finds standing
  there takes nobody's slot until five looks running have found
  something there, and is offered room or a free slot only after
  everything else. The place is forgotten when a subject found there has
  stayed found, or when nothing is found there for `retire_after_s`
  (30 s).
- **Someone who walks is not held to it**, and neither is a performer who
  was hidden: a place owes only to what is found standing there, and a
  subject that stayed found gives no place up.

A first version held a place after one eviction, of any subject that two
looks had found. Another independent review, of that version and before
it was pushed, built what the 246 measured stages lack: performers who
are hidden for six to nine seconds now and then. Whoever came back had
been given up, and waited for five looks running: a slot after 2.5 looks
on average where it had been 0.8, and after 4.7 instead of 1.2 when four
looks in five found them, three such returns in ten taking more than
five looks. That version was dropped. Five others were measured on the
review's stages and on the 246. Two of them left returning performers
where the fourth round had them, and the one above keeps more of the
saving of those two:

- Performers hidden for six to nine seconds have a slot again after 0.8,
  0.9, 1.0 and 1.2 looks on average when 100, 95, 90 and 80 % of looks
  find them, as in the fourth round (1.23 against 1.20 in the last case,
  where four returns in a thousand take more than five looks instead of
  two).
- Every one of the review's walk-on rows, by the wings where others
  left, is as in the fourth round.
- Of the 246 measured stages none is worse than in the fourth round and
  46 are better, and the walk-on measurements there are unchanged.

What it costs: a real thing found standing at a place that owes has a
slot with the fifth look running that finds it, instead of the second or
third. That takes two subjects given up at one spot, the second while
the first is still remembered, and neither of which five looks running
had found: a performer hidden twice in their first seconds on stage, each
time for longer than a slot is kept, or a guitar put down where a faint
box came and went.
With a detector that finds them on four looks in five, five running take
ten looks on average. Only in a full store with no slot free.

On the review's simulated stages where nothing moves (26 to 28 things
for twelve slots), subjects retired a minute with the studio's settings:

| Share of the things found by 20 to 60 % of looks | Fourth round | Fifth round |
| --- | --- | --- |
| A quarter, first minute | 1.5 to 1.6 | 1.5 |
| A quarter, after five minutes | 1.2 to 1.6 | 0.55 to 0.6 |
| Half, first minute | 3.6 to 3.9 | 3.6 to 3.8 |
| Half, after five minutes | 3.2 | 1.5 to 1.6 |
| None | 0.01 to 0.05 | the same |

With the default settings (a subject without a tracker kept three seconds
instead of six), after five minutes: 0.7 to 0.8 instead of 2.1 to 2.2,
and 2.1 to 2.2 instead of 4.8 to 5.0. The first minute gains nothing
because each such thing has two rounds before its place owes. The first
version came to 0.35 to 0.4 and 1.1 after five minutes with the studio's
settings, a quarter more saved, at the price told above.

The Mac measured the third round on 2026-12-22 and reported it when it
woke on 2026-12-24 (2,652 tests passed there; a look 0.20 s, with Look
closer 0.6 s, none late). Subjects created and retired in the minute:

| Run | `c2ee0c8` | `894522f` |
| --- | --- | --- |
| Sermon, Look closer on | 23 and 11, 22 and 10, 22 and 10 | 14 and 2, 19 and 7, 16 and 4, 21 and 9, 15 and 3 |
| Band, Look closer on | 16 and 4, 23 and 11, 17 and 5 | 15 and 3, 19 and 7, 15 and 3, 19 and 7, 16 and 4 |
| Sermon, Look closer off | 25 and 13 | 27 and 15 |
| Band, Look closer off | 12 and 0 | 13 and 1 |
| Sermon, 16 slots | 38 and 22 | 30 and 14 |

The sermon clip with Look closer on went from about ten subjects replaced
a minute to about four. The band clip stayed where it was, and the sermon
clip without Look closer did not improve (ten of its fifteen retirements
were displacements). What the events showed:

- On the sermon clip every retirement was the walking speaker's (four)
  or their microphone's (one): two at the clip's loop, and two because
  the speaker's subject had been lost for just over five seconds, longer
  than a slot is kept.
- About a quarter of all retirements fall within three seconds after the
  loop (9 of 30 on the sermon clip, 7 of 28 on the band clip), so these
  clips overstate what a service would show.
- The microphone in the speaker's hand had one subject a run where it had
  four, and still none on 13 to 26 of the 58 looks: its subject stays
  where the microphone was, while the microphone moves three to eight of
  its widths from look to look. Why its detection does not take the
  subject along is not known yet.
- On the band clip a guitarist whose tracker had lost them two seconds
  before (at the loop) gave their slot to a faint box at the lower edge
  of the picture that "a person" had found. The guitarist answered
  "a person" too, so by prompt and size that box was what may be the lost
  subject's own thing.

The sixth round (`254a13c`) is about that last one:

- **A subject that was followed keeps its slot, whatever turns up.** A
  subject was *followed* when the silence of its fast tracker lost it
  and the detector had found it no longer before that than a slot is
  kept (`record.rs`, "Followed"). Its thing was where its box is until a
  second ago: what turns up within a walk of there takes the subject
  along, and anything further away is something else, which waits out
  the four seconds like everybody. Before, any box of a prompt the
  subject answers and of about its size, anywhere in the picture, took
  the slot with the second look that found it.
- **Every other lost subject is as it was**: its slot goes to what may be
  its own thing. That is a subject no tracker ran on (the microphone in
  a hand goes further between two looks than the store follows it), one
  whose tracker reported on while no look found it (a tracker on the
  background: the engine stops passing its boxes on after three seconds,
  and the subject is lost a second later), and a duplicate.

Measured on simulated stages only: six slots, four performers each hidden
for two to four seconds every forty, two faint heads, 100 runs of ten
minutes each. Share of the hidden performers who came back to the subject
they had:

| What else turns up | Fifth round | Sixth round |
| --- | --- | --- |
| Nothing | 100 % | 100 % |
| A faint box for two or three looks, every 30 s | 93.3 % | 100 % |
| The same every 10 s | 85.2 % | 100 % |
| The same every 10 s, one look in ten misses a performer | 83.0 % | 98.9 % |
| Someone strong who walks on and stays, every 20 s | 93.9 % | 95.5 % |
| Walk-ons every 30 s and faint boxes every 15 s | 84.2 % | 96.7 % |

The 246 static stages are as in the fifth round to the last digit, and
the stages of its review (performers hidden for up to twenty seconds,
walk-ons by the wings) within 0.01 subjects a minute, row by row. What
the Mac measured for this round is below, with the fifth round's.

What it costs: a followed thing that does turn up out of reach within
those four seconds (a guitar carried across the stage behind somebody's
back) has its old slot only once that is free, unless it is entitled to
a slot anyway. What is left in the last two rows of the table: someone
new who is first found within a walk of a performer hidden at that
moment takes the performer's subject over (below, "Position is all the
store has"). And a performer hidden for longer than the four seconds
still comes back to a new number whenever something waited for a slot. A
longer wait for followed subjects would keep more of them and make
newcomers take the slots of subjects that are there instead. Not tried.

The Mac measured the fifth, sixth and seventh rounds on 2026-12-24
(2,715 tests passed there on `0bbc292`, 2,719 on `254a13c` and 2,730 on
`4111a39`, one fewer than the cloud counts each time, and the 205 of the
detector feature; a look 0.20 s, with Look closer 0.6 s, none too old).
Subjects created and retired in the looped minute, twelve slots unless
said:

| Run | `894522f` | `0bbc292`, Mac busy | `0bbc292`, Mac quiet | `254a13c`, Mac quiet | `4111a39`, Mac quiet |
| --- | --- | --- | --- | --- | --- |
| Sermon, Look closer on | 14 and 2, 19 and 7, 16 and 4, 21 and 9, 15 and 3 | 24 and 12, 17 and 5, 20 and 8, 18 and 6, 19 and 7, 20 and 8 | 17 and 5, 14 and 2, 16 and 4 | 16 and 4, 18 and 6, 16 and 4, 15 and 3, 15 and 3 | 18 and 6, 17 and 5, 18 and 6, 18 and 6, 17 and 5 |
| Band, Look closer on | 15 and 3, 19 and 7, 15 and 3, 19 and 7, 16 and 4 | 20 and 8, 21 and 9, 20 and 8, 18 and 6, 20 and 8, 17 and 5 | 17 and 5, 17 and 5, 22 and 10 | 16 and 4, 16 and 4, 16 and 4, 17 and 5, 20 and 8 | 19 and 7, 19 and 7, 18 and 6, 19 and 7, 19 and 7 |
| Sermon, Look closer off | 27 and 15 | 25 and 13, 17 and 5, 22 and 10 | | 20 and 8, 15 and 3, 22 and 10 | 17 and 5, 20 and 8, 20 and 8 |
| Band, Look closer off | 13 and 1 | 13 and 1, 16 and 4, 13 and 1 | | 15 and 3, 12 and 0, 12 and 0 | 13 and 1, 13 and 1, 12 and 0 |
| Sermon, 16 slots | 30 and 14 | 26 and 10 | | | |

On the looped minute the third, fifth and sixth rounds cannot be told
apart: on a quiet Mac each makes about 16 subjects and retires 4, on
both clips. The fifth round's first runs came out higher because macOS's
own services loaded the Mac then (load average 5 to 21), which moves the
frames the looks fall on; three more runs of the same build on the quiet
machine gave the third round's numbers. So a comparison of two builds
there needs the load written next to it. The seventh round retires about
two more there with Look closer on (18 and 6, 19 and 7), in all five
runs; on the band the extra ones are displacements. Five runs of one
minute of footage are one sample of what happens in that minute, not
five, and the minute holds the loop's jump, where everything on the
stage changes place at once and a rule that sends a subject after the
box beside it sends it after something else. Whether the two fall there
is asked of the Mac. To take the jump out, each clip was also played
forwards and then backwards for five minutes, one run per build and two
for the seventh round. Subjects retired:

| | `e2c2df7` | `5f73b90` | `0bbc292` | `254a13c` | `4111a39` | `4111a39` again |
| --- | --- | --- | --- | --- | --- | --- |
| Sermon, in five minutes | 218 | 30 | 28 | 26 | 21 | 23 |
| Sermon, a minute (minutes 2 to 5) | 42.8 | 6.3 | 6.5 | 5.3 | 4.3 | 4.8 |
| Band, in five minutes | 84 | 21 | 20 | 17 | 15 | 21 |
| Band, a minute (minutes 2 to 5) | 16.3 | 3.5 | 4.0 | 3.3 | 2.8 | 3.8 |
| Subjects on the hand-held microphone | 65 | 14 | 11 | 8 | 7 | 8 |
| Looks that left it without one, of 291 | 138 | 84 | 73 | 68 | 52 | 50 |
| Looks on which the speaker has a subject | | | 91 % | 95 % | 95 % | 92 % |

The first four columns are single runs, and the seventh round's two runs
differ from each other by as much as the rounds differ (4.3 and 4.8; 2.8
and 3.8): between the last four columns the retirements prove nothing.
What does stand out is the microphone, without a subject on 50 and 52
looks where every round before had 68 or more. The speaker still has two
or three numbers in most minutes.

- Every retirement was an eviction or a displacement, about half each:
  the store was full throughout.
- The three seconds after each turn of the clip hold no more retirements
  than any other three. So about six subjects replaced a minute on the
  sermon and four on the band is what the fourth and fifth rounds leave,
  where the first run had 43 and 16.
- The fifth round's memory of given-up places never came into play on
  the sermon. On the band one place came to owe, a thin upright box at
  the left edge that "a guitar" finds on a third of the looks: 66
  detections of it were held back, and it had no subject for the last
  2.7 minutes, after three in the first three. (In the sixth round's
  run three places came to owe and 110 detections were held back.)
- Of the sermon's 16 evictions six took a slot that was kept for a lost
  subject: each time a microphone's, given to another microphone a
  quarter to four tenths of the frame away at the same height. What "may
  be its own thing" asks for is the prompt and the size, not the
  distance. On the band, none of ten.
- **The sixth round's rule seldom has to act on these clips, and does
  what it should when it does.** Of the subjects lost in the five
  minutes, 10 of 42 on the sermon and 3 of 31 on the band were followed
  (found by the detector 1.0 to 3.4 s before). Nine and two of them were
  back under their own number within 1.3 s, and one each was evicted
  when its four seconds were over. A kept slot was refused to a
  candidate once in about twelve minutes of footage, a microphone's, and
  that subject was back under its number 1.6 s later. Most losses, 27
  and 26, are of subjects whose tracker had run 4.5 to 4.7 s without a
  detection (the engine stops passing such a tracker's boxes on after
  three seconds, and the store loses the subject a second later); 5 and
  2 had no tracker and had gone 6.0 s without one.
- **Kept slots of subjects that were not followed still go to boxes far
  away.** On the sermon 5 of 14 evictions in the sixth round's run: four
  from one microphone to another 0.39 to 0.41 of the frame away, the
  victims without a tracker, and one from a person to a person 0.28
  away. On the band a person's subject at the lower edge, whose tracker
  had gone 4.6 s without a detection, gave its slot to a faint "person"
  box (score 0.157) a tenth of the frame aside and two tenths higher;
  and a thin "guitar" box at the left edge gave its slot to a guitar
  three quarters of the frame away, which gave it back four seconds
  later. The Mac has since looked at each: on the sermon the candidate
  was the victim's own thing that had moved (the microphone in the
  speaker's hand, which the rule is for), on the band something else.
  The cases are with the seventh round's numbers below.
- **One cause for two of the faults**, from prints of every look: a
  tracker that reports a box its thing has left. The speaker turned at
  the end of a walk, and the tracker kept the piece of stage where they
  had turned. The next look found the speaker two thirds of a box width
  on (a fifth of an overlap, which matches nothing), and because a
  tracker held the subject, nothing took it along. The speaker's box was
  left over, and with the look after it took another subject's slot: one
  speaker, two subjects, three to five new numbers a minute. The
  microphone in their hand is four pixels wide at the tracker's working
  size, just enough to start on. The tracker slid onto the hand within a
  second and followed that, three to five hundredths of the frame below
  the microphone, and the microphone's own box was left over for four
  looks at a time.

The seventh round (`4111a39`) is that cause:

- **What the detector finds right beside a tracker's box takes the
  subject along.** A subject whose tracker runs, and which a look did not
  find where the tracker has it, goes with a box of its prompt, level
  and size that the look found within one box width of there, measured
  on the frame the look is about. The tracker is started again on that
  box. One width and no more, because a tracker that reports saw its
  subject a moment ago. The detector knows what a thing is; the tracker
  knows where a patch of the picture went.
- **A tracker that has fallen silent gives the walk it gives once its
  subject is lost**: one width and three for every second of silence,
  from its last box. Someone who walks on while the looks come faster
  than once a second, and whom the tracker never gets hold of, so keeps
  one subject. Before, every look until the second was over made a new
  one.
- Subjects on air and pinned ones go along within the same one width,
  silent or not. Theirs is the shot that matters most when a tracker
  stays behind.
- As before: never to something that already stood there without a
  subject when the detector last found this one, never a hidden subject,
  and a result about a frame no later than the last box the detector or
  the operator gave the subject moves nothing.

Measured on simulated stages only (trackers that stick to the backdrop
or slide off a narrow thing, 60 runs of five minutes each), subjects
replaced a minute:

| Stage | Sixth round | Seventh round |
| --- | --- | --- |
| A speaker pacing at one box width a second among thirteen things for twelve slots; the tracker sticks once in twenty seconds | 3.6 | 0.07 |
| The same, sticking once in seven seconds | 6.8 | 0.15 |
| The same two, at two widths a second | 4.5 and 9.4 | 3.4 and 7.5 |
| A microphone in the speaker's hand whose tracker slides off it every three seconds | 13.7 | none |
| The same, and the speaker's tracker sticks once in twenty seconds | 19.3 | 5.3 |

In the first row the speaker has a new number 0.24 times a minute
instead of 2.0 (0.2 is one number for the whole run), and in the fourth
the microphone has a subject on 97 % of the looks instead of 88 %. Of
the 246 static stages 241 retire as many subjects as in the sixth round
and five, all with paired microphones, 0.01 to 0.05 a minute fewer. The
stages with hidden performers and walk-ons are within 0.02 subjects a
minute, as many performers come back to the subject they had (within a
tenth of a percent), and they wait 0.01 to 0.04 looks less for it.

What it costs is the other reading of the same look. When a look misses
a performer whom the tracker holds rightly, and finds something of their
prompt, level and size within a width of them that no look had found
before, their subject goes to that thing. If the next look does not find
the thing again, the subject comes straight back; if it does, the
performer gets a new number. On a stage built to show it (four
performers, a box of their prompt beside one of them for a look or two
every ten seconds, one look in ten missing each performer) a performer
came to one more number every twelve to twenty minutes; with every look
finding the performers, to none. And a brisk walker is not helped: at
two widths a second they are more than a width from the box their
tracker kept by the next look.

The engine's own demo studio (coloured blocks that slide through each
other every few seconds, real tracker, a detector that finds every
block on every look) is the one place where the whole chain runs in the
cloud. Five minutes of it per build: with three blocks 27 subject
numbers are made instead of 39, with five 31 instead of 53; the blocks
are covered as often (77 % and 69 %, the crossings cost the rest in
both); the director may suggest a shot of as many blocks (1.44 and
1.45 on average) and has a sixth fewer shots on offer whose subject is
on no block, its box overlapping none by half (1.16 and 1.40: see "the
shot of nothing" below). Three tests of the
director in `core/tests/operator.rs` failed with this round all the
same: they skipped a suggestion at one moment of that demo and needed a
second good shot at that tick, which the sixth round's subjects
happened to offer. The ten tests of that file now play a studio whose
subjects stand still (`Rig::standing_still`), with no assertion changed;
they pass with and without the round.

What the Mac measured of this round on 2026-12-24 (two five-minute
runs of each clip played forwards and backwards, about 22 minutes of
footage; the tables are above):

- **The rule moved a subject whose tracker was running 32 times**: 30 on
  the sermon (the microphone 17, the speaker under "speaker" or "a
  person" 8, a guitar 5) and 2 on the band, both a guitar. The box it went to was 0.6 widths
  away at the median and 0.97 at most. None of the subjects was on air
  or pinned.
- **None of the 17 moves of the microphone was wrong or taken back.**
  That is the gain the tables show: the microphone is without a subject
  on a sixth of the looks instead of a quarter.
- **Three moves were wrong**, each of a guitar's subject from the
  guitar's box onto one less than half as wide in or beside it, a third
  to a half of a width away and overlapping it by an eighth to a quarter.
  One or two looks later the detector had the guitar at the old box
  again. Two of the three are one moment of the clip in two of its
  cycles. A guitar's shot is reframed onto part of it for a second or
  two; before this round such a box was one look's candidate and nothing
  moved.
- **Eight were taken back**: a look later the subject's box was at or
  near the old place again. Two were a guitar given a box of another
  shape. Six were subjects of the speaker in five moves, and three of
  the five are one moment of the clip in three cycles: the subject went
  to the speaker's box 0.6 to 0.7 widths to the left and was back at the
  old place a second later. After the first of them it was not found again,
  was lost four seconds later, and the speaker, by then a quarter of the
  frame further left, got a new number. So at that moment the rule moves
  the subject and the tracker does not stay on the speaker. Why is not
  known: whether the restarted tracker walks back by itself is asked of
  the Mac frame by frame. One other of the five reads differently, from
  the boxes alone: the speaker at 0.72 on the look's frame, the tracker
  at 0.67 when the answer came and at 0.63 a look later, which is a
  steady walk that the tracker followed all along. There the look was
  only older than the tracker's box, and the store's guess of where the
  box had been at the look's time was off (see "Next").
- In one of those cycles two subjects had the same box there, one whose
  prompt is "a person" and one whose prompt is "speaker". Two subjects on one
  thing, each found by its own prompt on every look, are never brought
  together: the store makes a second prompt's box an alias of a subject,
  and demotes a subject that sits on another only when the look did not
  find it. How often that happens and how the second one comes to be
  there is asked of the Mac.
- **What one width leaves out.** On the looks that missed a tracked
  subject and moved nothing, a box of its prompt, level and size lay one
  to seven widths away on 26 and 30 looks of the sermon's two runs, and
  on 7 and 8 of those a new subject was made there within two looks. On
  the band, 43 and 38 looks and one new subject. Most of the rest was a
  neighbour that had stood by all along (the next guitar on its stand,
  the next person in a row of seats). Within one width nothing was
  refused except boxes that had stood by (17 on the sermon), and the
  level rule refused 87 on the sermon, 18 of them the speaker's picture
  on the big screen.
- **A larger smallest box for the tracker does not help the
  microphone.** With `[tracker] min_box_px = 8.0` instead of 4 a tracker
  still ran on it on 17 % of the looks (41 % before), and it had 12
  subjects in five minutes instead of 7 or 8, and was without one on 58
  looks. Left at 4.
- **Kept slots taken by what may be the lost subject's own thing**,
  looked at one by one, 21 cases over the last three builds. On the
  sermon all 15 were the same thing: 13 times the hand-held microphone,
  which had gone up to four tenths of the frame with the speaker while
  no look found it for six seconds, and twice the speaker. On the band
  all 6 were another thing: two faint guitars three quarters of the
  frame apart that took one slot from each other four or five seconds
  apart, and people a fifth of the frame higher or lower. The two groups differ in
  height and in nothing else that the store sees: the sermon's are
  within 0.08 of the frame's height of the lost subject (13 of 15 within
  0.02), the band's 0.12 to 0.22 from it.
- **The band's displacements** (6 and 11 in its two runs; the displaced
  thing had a subject again within half a minute in 4 of 17). Twelve are
  a seated person whom nearly every look finds at a score of 0.15 to
  0.20, displaced under the fair share for a "guitarist" or a "guitar"
  that scores 0.31 to 0.45 and that 3 to 5 of ten looks find. The
  person goes on being found and gets no subject back. Five are two
  guitars taking turns by score.

What the Mac found next on `4111a39`, asked and answered on 2026-12-24
(Parts H to J of its report):

- **A walk onto an empty picture, from footage for the first time.** The
  sermon clip cropped to a window that the speaker walks into and out
  of: all 20 entries got a subject, half of them within 0.4 s of the
  speaker being halfway in, the slowest after 2.7 s. "Not found" did not
  happen. Cropped like this the speaker fills a fifth of the picture, so
  it says nothing about someone small or far away, which is what Noah
  saw on the real stage and what only footage of that stage can show.
- **Two or three subjects on the one speaker**, in two ways. A subject
  that was lost where the speaker now stands took one of the speaker's
  boxes back: matching offered a look's boxes to lost and tracking
  subjects alike, and a lost one lying exactly there is the cheaper
  match. And the same box under "a person" and under "speaker" made two
  subjects: each prompt's boxes were matched to that prompt's subjects
  before any box could become an alias.
- **Every new number of the speaker begins with the tracker leaving
  them.** Twelve new numbers in ten minutes, and each of the twelve
  starts with the fast tracker going from the speaker to a place where
  they are not.
- **Why it leaves.** The tracker's picture of the speaker is 5 to 9
  pixels wide and 18 or 19 high (it is matched on a level of 96 by 54
  pixels). Three still places fit that picture as well as the speaker
  does: the guitar on its stand at 0.8 of the picture's width, a small
  box of a person at the lower edge near 0.33, and a spot at 0.58. The
  picture learns only from a fit of 0.8 or better and never while two
  places fit alike, so it goes out of date as the speaker turns, until a
  look-alike fits better than they do: some frames reported as
  ambiguous (five or six at the median, 28 at most), then an accepted
  jump. Two five-minute runs list 50 such jumps, 42 different ones. In
  41 of the 50 the place jumped to had fitted just as well on the last
  frame on which the tracker still had the speaker, and in all 41 the
  speaker's own place still fitted well enough to be accepted (0.56 or
  better) and went on doing so for 30 and 24 frames at the median of
  the two runs. One of the 41 may have been a right move. Among the
  other nine: three times the tracker rightly caught up with the
  speaker, two jumps to the guitar whose fit had crept up by a hundredth
  more than the margin, and three short moves.

The eighth round (subject store, `6da4b5b`) closes the two ways to a
second subject, and stops guessing where a box had been:

- **A box that a tracked subject is on is that subject's.** It is not
  offered to a lost subject that lies there, in matching, in aliasing or
  at admission. "On" is half an overlap with the box the subject had on
  the look's frame, for a box of its own prompts, and more than 0.8 with
  the same extent for another prompt's. A subject speaks for one box,
  the one it is most on, and for a box under another prompt that
  coincides with that one (`associate/one_thing.rs`). The ninth round
  narrows this (below).
- **The same box of one look under two prompts is one thing.** A box
  that coincides with one this look has already given to a subject is
  that subject, seen under another prompt, before the subjects of its
  own prompt are asked. The exception is a subject on air, pinned or
  hidden that is tracked on the box and answers its prompt: it keeps the
  box of its own prompt, so a pair the operator holds lives on for as
  long as it is held.
- **The store remembers where each box was.** It keeps every subject's
  boxes of the last four seconds (`trail.rs`) and answers "where was it
  on the look's frame" from them, instead of taking the newest box back
  along the speed of the last third of a second. Whoever stopped,
  started or turned since the look's frame is compared with where they
  were.
- **A person's box does not leap.** A confident report of the tracker
  that lands clear of the subject's box, further than twice a walk
  covers since that box (six widths a second sideways, six heights up
  or down), is refused and the tracker is stopped. The next look then
  finds the subject where it is, by overlap or by the walk since. It
  catches a jump only when the two boxes do not touch. Things are
  exempt: what a hand holds moves as fast as the hand. The ninth round
  takes this rule out again (below).

Measured on the simulated stages (the Mac's run with it is further
down; the harnesses and logs are with the research notes, see "Checked
in the cloud" below): all 246 static stages are
within 0.03 subjects a minute of the seventh round, and the stages with
hidden performers, walk-ons and short hides, the rebuilt real stage (its
first minutes and after 310 looks) and the stuck-tracker stages with a
microphone, a row of seats and false boxes are the same to the last
digit. On the stage with a pacing
speaker whose tracker sticks, with sixteen slots and at two box widths
a second, the number on the speaker changes 1.9 and 4.7 times a minute
instead of 3.2 and 7.0 (the two rows of that stage), and two subjects
are on the speaker on 0.1 and 0.7 % of the looks instead of 2.2 and
4.5 %. At one width a second it is 0.12 and 0.48 changes a minute
instead of 0.24 and 0.92. The cost shows on the same stage: 1.6 and 3.2
new subjects a minute instead of 1.2 and 1.8, because a lost subject no
longer takes the speaker's box back, so its number is not used again.
With twelve slots nothing changes there. None of these stages has a
tracker that jumps to a look-alike. That is the tracker's own fix:

**The tracker (`76084a4`): a place that fitted as well while the
subject was somewhere else is not the subject** (`tracker/track.rs`,
"Old news"; this is the tracker at the head: the ninth round's rework
of it was measured and withdrawn, below).
Each subject remembers the frame it was last known on, the one of its
start or of its latest trusted match, and where it was on that frame. A
placement away from there that fitted that frame as well as it fits the
new one, within the ambiguity margin, shows what was there all along. It
is never the subject, and it no longer makes a fit at the subject's own
place ambiguous. A fit anywhere else is a move and is judged as before:
it has to beat every other fit in the window, look-alikes included.

- By the Mac's listing the rule refuses the 41 jumps above and lets the
  three right catch-ups through, and 117 of the 136 frames reported as
  ambiguous would have been plain matches. That is reckoned from the
  scores the old tracker printed. Measured since (Part K, below): one
  and two wrong jumps off the speaker in five minutes instead of 21 and
  23, and 40 and 9 frames on the speaker reported as uncertain instead
  of 1,089 and 754.
- In the tracker's tests, beside a look-alike that was there all along:
  a subject is followed with full confidence where the old tracker
  reported 0.3 on every frame; one that no longer looks like its picture
  stays where it is, with a fit of 0.5 to 0.8, where the old tracker
  jumped to the look-alike and reported 0.998 from it; one that leaves
  is reported as not found, not from the look-alike; and someone who
  strolls past their look-alike in front of it is followed.
- What stays as it was: a look-alike that comes into view from one
  frame to the next is a rival until the subject is started again (one
  that turns up slowly is not, because every trusted match renews the
  remembered frame). So is one that the subject itself uncovers by
  passing in front of it: with a square 48 pixels wide the tracker held
  on at one and two pixels a frame, and from three it was not sure from
  the frame that uncovered the look-alike. And a subject that passes
  behind its look-alike comes so close that the two are one peak: at
  one pixel a frame the box went over to the look-alike with a good
  fit, and from two the tracker reported that it was not sure. Where it
  does go over, the seventh round has to bring the subject back.
- What it costs: one more score for each peak that is judged, at most
  eight a step, and a subject that is not found on the newest frame
  keeps the frame it was last known on in memory. And a still patch that
  has look-alikes is now held like any other still patch. A box that the
  detector put on a patterned backdrop with nothing in it used to be
  reported as ambiguous from its first frame, by accident, and its
  subject was lost a second after the detector stopped finding it. Now
  the tracker reports it with a good fit, and the subject is lost when
  the engine stops believing a tracker the detector no longer vouches
  for, three seconds later. One window test stood on that accident (the
  lost-subject caption in `ui/console/tests/settle.rs`, whose stage
  shows no person at all); it now waits for the engine's rule. How
  often a subject is tracked where no look finds its kind has not been
  counted on footage (see "Next").

In the cloud the eighth round passes 2,780 tests and the tracker's rule
on top of it 2,800, with 205 and 225 detector tests, and every other
manual gate. The tracker's benchmark (`examples/track_bench.rs`) cannot
tell the two apart: 5.2 to 5.4 ms and 5.4 to 5.7 ms for a 1080p frame
with eight subjects, three runs each.

Both were then reviewed and measured, on 2026-12-24.

Two independent reviews, each with scenes of its own, found no fault in
the code and three ways in which the two changes do worse than the
seventh round:

- **The tracker stays on the wrong thing.** The remembered frame moved
  with every trusted match. Once the box was on the wrong thing (carried
  along by someone who passed in front, or after a jump), that frame
  showed the real subject "fitting as well as before", and the subject
  was passed over for good. In the review's 288 synthetic scenes the box
  ended on the wrong thing with a good score in 112, against 31 without
  the rule. A loose box on a backdrop that repeats held the empty place.
- **Two people of one prompt who overlap become one subject.** With an
  overlap of 0.54 and one box a look between them, the box was spoken for
  by whoever was tracked, and the other's subject followed its performer
  on 4 of 24 looks, against 24 of 24 in the seventh round. With two
  prompts the order of the prompts decided which neighbour took the box
  of a performer the look had found.
- **The leap rule stops trackers when the camera pans.** With people
  0.012 of the frame wide and a pan of 0.39 of the frame in a second,
  their own numbers framed them on 10 of 270 frames, against 269.

The Mac measured the seventh round, the eighth, and the eighth with the
tracker's rule side by side (Part K of `scratch/mac-checks-pr39.md` in
the Mac checkout), two five-minute runs of the sermon clip each:

| | seventh `4111a39` | eighth `6da4b5b` | with the tracker's rule `76084a4` |
| --- | --- | --- | --- |
| new numbers on the speaker after the first | 8, 7 | 4, 0 | 1, 2 |
| wrong jumps of the tracker off the speaker | 21, 23 | 19, 23 | 1, 2 |
| frames on the speaker reported as uncertain | 1,089, 754 | 806, 897 | 40, 9 |
| looks with two subjects on one thing, of 290 | 12, 41 | 0, 0 | 3, 0 |
| people lost | 13, 18 | 18, 11 | 4, 5 |
| microphone subjects lost | 6, 6 | 14, 10 | 10, 11 |
| looks without a microphone subject, of 291 | 47, 31 | 70, 59 | 54, 58 |

On the walk-on clip all three found 10 of 10 entries, the slowest after
2.67, 1.48 and 1.50 s. The tracker takes about 0.95 ms a frame in all
three. Tests on the Mac: 2,797, and 225 with the detector. So both
changes pay on the speaker, the microphone is lost more often since the
eighth round, and the fault the review found in the tracker shows on the
footage too. Two runs of one build differ a good deal, and the band clip
does not tell the builds apart.

Part L traced the microphone and checked the measure the repair below
uses:

- **No single rule of the eighth round loses the microphone.** With each
  switched off alone (the remembered boxes, "spoken for", "seen under
  another prompt", the leap rule) a run still loses 9 to 15 microphone
  subjects; with all four off it loses 6 and 8, the seventh round's
  level. Every extra loss is the microphone in the speaker's hand: 0.009
  of the frame wide, about 3 pixels at the tracker's size. A start on it
  fails five times in six, because the box is under `min_box_px`. When
  one works, the tracker leaves the microphone within a look or two and
  holds something else with a confidence of 0.55 to 0.99. The
  microphone's box is then one to four widths from the tracker's, further
  than the one width a subject with a reporting tracker gets (the seventh
  round), and too far to be re-identified. The losses follow how long
  such a tracker is left running: the remembered boxes leave it running
  after 75 to 92 % of matches, the seventh round after 65 %. Each variant
  ran once, and runs of one build differ by up to five losses.
- **The same picture.** A window of the speaker's size, correlated with
  itself one and two seconds earlier, is 0.9 or more on 98 to 100 % of
  frames at the still places that look like the speaker (the guitar, a
  place at 0.58 of the width), on 77 and 69 % at a place on the bottom
  edge, and below 0.9 on most frames just after the speaker has left a
  place.

The ninth round set out to repair what the reviews found: the store in
`15a0886`, the tracker in `5c91915`. The Mac measured both the same day
(Part M, below). The store's part holds. The tracker's part does worse
on the footage than the rule it replaced and was taken out again in
`dea2dc1`. What it was is kept here because the next attempt starts
from it.

In the store (`associate/one_thing.rs`):

- **The leap rule is gone.** The remembered boxes stay.
- **A box is theirs who are most on it.** A tracked subject speaks for
  the one box it is most on. Those whose overlap comes within 0.2 of the
  most stay speakers, so two tracked people in one box are both asked,
  and so is a tracked subject whose last detected box coincides with the
  box.
- **Known apart.** Two subjects that one look gave a box each are known
  to be two things (`SubjectRecord::apart`). A lost subject is offered a
  box that is spoken for only where it is known apart from every
  speaker, lies on the box more than the speaker does by 0.2, and the
  speaker stood on the look's frame: the tracker has it where the
  detector last found it. That box is then left for it and not offered
  to the others. If it does not take the box after all, the places phase
  assigns the box as before.

The reviews' scenes, each run on the seventh round, the eighth and this
one: the close pair keeps both subjects on 24 of 24 looks in all five
variants (eighth: 4 of 24 in four of them). Two neighbours under two
prompts keep their numbers in all four cases (seventh: a second subject
on one performer in each; eighth: the order of the prompts decides in
two). After a pan or a knock every person is framed by their own number
on all 270 frames in all eight cases. In the simulated duets of one
prompt each performer has a subject within two points of the seventh
round in all twelve rows, and far more often where the seventh round
lost one: at an overlap of 0.67 with one box a look both have a subject
on 97 % of looks, where the seventh round had 99 and 58 % and the eighth
47 and 56 %. With two prompts, in all 24 rows both have a subject on 83
to 100 % of looks and nobody has two, where the seventh round put two
subjects on one performer on up to 75 % of looks, and the eighth left
one of the two with a subject on none of the looks at the largest
overlap and on 30 to 70 % at the smaller ones.

In the tracker as it was in `5c91915` (`tracker/place.rs`; withdrawn):

- **Two witness frames.** A subject keeps the frame it was started on,
  with the place whoever started it gave, and a frame of one to two
  seconds ago on which a trusted match had the box (`settle_s`). The
  start frame is the one frame whose place the tracker did not work out
  by itself.
- **One principle**: a place that shows the same picture as on a witness
  frame holds what it held then. The same picture is a correlation of
  the two windows themselves of 0.9 or more (`same_picture`), which the
  Mac's measurement above supports.
- **Old news.** A placement is never the subject when a witness frame
  that had the subject somewhere else shows the same picture there, also
  where the box is now, or when the template fitted it on such a frame
  as well as it does now.
- **Still there.** Where a witness frame had the subject and the place
  shows what it showed then, the subject has not moved, whatever else
  fits: the match is certain, and it stops the box. It is asked only
  inside the search window, the start frame first, and the remembered
  frame is not believed about a place the start frame knows for scenery.
  The box is put on the template's best fit within two pixels of the
  place, because to the correlation a picture stays the same over a
  pixel or two.

Measured on the reviews' synthetic scenes and more of their kind (444
scene lines with 1,878 boxes; scratch code, kept with its results in the
project's files, see "Checked in the cloud"): the box ends on its
subject with a good score in 1,312, on something else in 210, and
uncertain in 356. The tracker's first rule (`76084a4`) ends 901, 560 and
417, the tracker before it 659, 593 and 626 (with the three and four
boxes that end changing between the two counted as uncertain). Frames
reported with a good score from the wrong place: 28,146, against 75,987
and 72,358. Someone
who looks like the subject and strolls past ends with the box on the
subject in all ten scenes in front of it and all ten behind it (first
rule: three and ten; before: four and nine).

Where it did worse on those scenes and what it cost are written in the
module docs of `tracker/place.rs` as of `5c91915`. One fault came out
only through three of the engine's tests (`core/tests/priority.rs`)
while it was built: a first version of "still there" put the box on the
very placement the witness frame had, and a subject that had crept two
pixels from it was reported from the wrong place for good. None of the
scenes could show that, because they ask only whether the box is
confident. So on any change to the tracker, run the engine's tests and
measure where a slow subject's box is (`probe_t.rs` in the project's
files).

On the simulated stages of the subject store the ninth round comes out
as the eighth to the last digit on the stuck-tracker stages, hidden
performers, wings, mixed, short hides and both core stages. Of the 246
static rows eight differ at all, none by more than 0.03 subjects a
minute. In three of them, the microphones 16 pixels apart whose boxes
shake 5 or 6 pixels, two subjects are on one microphone on 0.6, 2.1 and
1.8 looks a run, against 0.4, 1.8 and 1.7. That is the price of no
longer offering a tracked subject a box that others speak for: with
that one condition switched off, the three rows are the eighth round's
again.

In the cloud the ninth round's store passes 2,813 tests and its tracker
on top of that 2,833, with 225 and 245 detector tests, and every other
manual gate. The head, with that tracker taken out again, is the
store's tree and its 2,813 and 225.

**Part M: the Mac's run of the ninth round (2026-12-24).** The eighth
round with the tracker's first rule (T, `76084a4`), the ninth round's
store on it (S, `15a0886`, which is the head's code) and the ninth
round's tracker on that (N, `5c91915`). Other work loaded the Mac
throughout (load average 2 to 50), so the sermon clip was run three
times for each build, in the order T S N three times over, five minutes
each:

| | T `76084a4` | S `15a0886` | N `5c91915` |
| --- | --- | --- | --- |
| new numbers on the speaker after the first | 0, 3, 1 | 3, 2, 1 | 0, 3, 0 |
| wrong jumps of the tracker off the speaker | 1, 0, 1 | 1, 2, 3 | 5, 6, 3 |
| frames on the speaker reported as uncertain | 60, 44, 50 | 102, 50, 57 | 249, 176, 119 |
| looks with two subjects on the speaker, of 290 | 0, 0, 0 | 0, 0, 0 | 0, 0, 0 |
| "speaker" subjects lost | 0, 15, 0 | 1, 2, 0 | 1, 8, 0 |
| "person" subjects lost | 0, 2, 1 | 2, 1, 1 | 2, 3, 1 |
| microphone subjects lost | 9, 8, 14 | 13, 8, 10 | 9, 13, 9 |
| looks without a microphone subject, of 291 | 59, 67, 59 | 84, 56, 52 | 52, 72, 61 |
| subjects retired a minute, minutes 2 to 5 | 1.8, 4.0, 3.3 | 3.3, 2.8, 2.5 | 1.3, 4.5, 2.3 |
| late ticks | 599, 0, 48 | 43, 8, 0 | 0, 0, 438 |
| load average at the end of the run | 10.7, 6.8, 4.8 | 4.2, 5.3, 16.3 | 4.6, 1.8, 14.8 |

On the band clip, two runs each, N reports three to four times as many
uncertain frames over all subjects (T 197 and 303, S 261 and 216, N 811
and 779), and lost and retired counts do not tell the builds apart. On
the walk-on clip all three find 10 of 10 entries, the slowest after
1.35, 1.53 and 2.75 s. The tracker takes 0.88, 0.88 and 0.82 ms a
frame. Tests on the Mac on `82dea44`: 2,832, and 245 with the detector,
none failing.

What it says:

- **The store's ninth round holds.** Nobody is doubled in any run, the
  microphone's numbers are unchanged, and what S loses is within what
  runs of one build differ by. Only N's wrong jumps and uncertain
  frames separate the builds in every run.
- **The tracker's ninth round keeps the speaker's number and jumps off
  the speaker more often**, three to six times in five minutes. Of its
  fourteen jumps, each listed with its boxes in the Mac's report, six
  go to the guitar's place just after the speaker has walked past it
  (after five of them the box stays 1.5 to 4.1 s, and three end in a
  new number), four to a place at 0.33 of the width while the speaker
  stands at 0.42 (back after 0.4 to 0.9 s), and three to the place at
  0.58 (back within a second; T and S jump there too).
- **Why those places are fresh to it**, from a fourth run that printed
  what each witness frame said. At the guitar and at 0.58 the speaker
  stood on the place on the witness frame, so that frame is not asked
  (12 of 20 fresh peaks at the guitar, 49 of 50 at 0.58). The first
  rule asks the frame of a moment ago, on which the speaker has just
  left the place and the look-alike already shows. At 0.33 neither
  frame had the speaker there, but the place itself had changed within
  the second or two: its two windows correlate at 0.76 to 0.78, under
  the bar of 0.9, and the template fits it at 0.83 now against 0.68
  then. A frame of a moment ago follows such a change, a frame of a
  second or two ago does not. (This is reasoned from the peaks judged
  in that fourth run, not from a jump caught in it.)
- **"Still there" hardly helps a person and vouches for a look-alike.**
  With the speaker standing, their own place against the remembered
  frame correlates at a median of 0.69 and never reached 0.9 on 58
  uncertain frames. The rule decided 963 to 1,375 of about 9,200 steps
  of the speaker's subjects a run; on 211 of them, four stretches of 17
  to 84 steps at the guitar's place in one run, the speaker was three
  to five widths away and the scores were 0.71 to 0.78.
- **The walk-on's two slow entries are one fault.** 0.8 and 1.5 s after
  the start the box jumped back to the place it was started on, judged
  fresh at 0.70, and stayed while the speaker walked on. Both witness
  frames are the start frame at that point, and neither is asked about
  its own place.
- **A box that stays behind is in every build.** A tracker on the
  speaker stays about four seconds on a place the speaker has left four
  times in T's three runs, six times in S's and three times in N's,
  each time until the subject is lost. T's and S's begin without a
  jump; N's three begin with the jump to the guitar's place. Frames on
  which a subject is tracked with a good score where no look finds its
  kind do not single a build out either (people: T 88, 864 and 148, S
  321, 222 and 152, N 220, 418 and 157; a guitar's on 2.5 to 3.6 % of
  its tracker's frames and a microphone's on 9 to 14 % in every build).

So the synthetic scenes mispredicted the footage. Their subjects and
backdrops are still to the last pixel, which makes "the same picture"
tell far more than it does of a person who gestures, and in none of
them does the subject walk past a still look-alike that it hid a
moment before. **The tracker is back at the first rule (`dea2dc1`
reverts `5c91915`), and the head is the build S of the table.** The
ninth round's tracker, its tests and its scenes are in the history and
in the project's files.

**Parts N to Q: exact replays, what holds the box behind, and the rule
that came of it (2026-12-24 and 25).** Two real-time runs of one build
differ as much as two builds do, so the Mac now measures on replays.
`apps/eval-runner` records the detector's answers for a clip once
(`--record-detections`, `--latency-ticks 16`, `--seconds 300`) and
replays them per build (`--replay`, 75 to 90 seconds): the same build
gives the same trace to the byte, so every difference between two traces
is a difference between two builds. The recordings (sermon, band,
walk-on) are in the Mac checkout under `scratch/pr39-run/partN/`, the
report is `scratch/mac-checks-main.md`. Replayed, the builds T and S of
the table above are equal to the byte on all three clips: the ninth
round's store changes nothing there, and the differences Part M counted
between them were run-to-run noise. N stays worse (5 wrong jumps
against 1, 182 uncertain frames of the speaker against 43).

What holds the box behind, from three stays printed tick by tick:

- The tracker compares the speaker at about 9 by 17 pixels. That picture
  fits plain stage at 0.55 to 0.70, as well as it fits the walking
  speaker. A fit at the place where the subject was last known needs
  only `accept_score` (0.5), so the box is accepted on the stage the
  speaker has left on every tick, with a score that is constant to three
  decimals.
- The store sees a tracker that reports with confidence and gives the
  subject one width around its box. The speaker is 1.1 to 1.4 widths
  away at the first look, is left over, and the subject is lost only
  when the engine stops believing the tracker, 4.5 seconds after the
  detector last found it.
- A picture of the empty stage does not tell the two apart: a walking
  person differs from it on every tick, a person who stays put fits it
  at 0.99 to 1.00.

The rule (Part O measured it on main's store before it was written
here): a trusted step whose box stands and whose score has not changed
for eight steps, below `update_score`, after the box had moved in the
second before, is scenery and is reported uncertain. On the sermon
replayed at detector latencies of 16, 13 and 25 ticks, stays that end in
a loss went from 1, 2 and 3 to none, the longest stay from 105, 120 and
131 frames to 16, 16 and 19, and the speaker's new numbers from 1, 1 and
3 to none. It fired on 63, 57 and 124 subject-ticks there, 13 on the
band and 247 on the walk-on, with those two clips' outcomes unchanged.
Five steps were too eager and fifteen too slow. Without the test for
movement the outcomes were the same with more firings (108, 75 and 158),
and a guitar on its stand was called uncertain for up to 30 ticks
running. A finer picture (`template_size` 48) was clean on the sermon
and worse on the other two clips, for reasons not found; 64 and 96 were
worse everywhere.

It is in `ac-vision` as `tracker/still.rs` (`[tracker] still_steps` and
`still_travel`; `still_steps = 0` switches it off), with what the
measurement does and does not show in its module docs. The store's half
was written after that measurement and has its own (Part Q, below):

- An unconfident report is remembered as a silence in the subject's
  trail. A look about a frame of a silence, applied while the tracker
  is unsure again, reaches as far as the subject may have walked since
  the tracker last held it (`SubjectRecord::let_go_at`,
  `associate/reidentify.rs`, "A tracker that stayed behind").
- When the rule fires, the tracker says since which frame its box has
  stood where it stands (`TrackObservation::unsure_since`), and the
  store takes the boxes from that frame on out of the trail, except
  what a detection bore out (`trail.rs`, "Taken back"). The subject's
  box and the time it was last seen stay, so a take-back on a subject
  that the next look finds where it is costs nothing.

In two of the printed stays the first look after the tracker left was
refused by a fraction of a width (1.13 and 1.09 widths against one);
with the store's half both are within the walk.

**Part Q: both halves on the replays.** Thirty replays of main, of the
rule alone, of the rule with the store's half, and of each with the rule
switched off by config. The rule as written gives the traces of the
patch Part O measured, to the byte, and switched off it gives main's.
The sermon at latencies of 16, 13 and 25 ticks:

| | main | rule alone | rule and store |
|---|---|---|---|
| stays that end in a loss | 1, 2, 3 | 0, 0, 0 | 0, 0, 0 |
| longest stay, frames | 105, 120, 131 | 16, 16, 19 | 16, 16, 19 |
| the speaker's new numbers | 1, 1, 3 | 0, 0, 0 | 0, 0, 0 |
| people subjects lost | 3, 4, 5 | 1, 1, 3 | 0, 0, 0 |
| subjects created | 19, 19, 34 | 16, 16, 26 | 16, 16, 24 |
| wrong jumps | 1, 2, 3 | 1, 2, 3 | 1, 2, 2 |
| the speaker's uncertain frames | 40, 33, 41 | 40, 33, 49 | 50, 32, 43 |

With the rule alone a people subject is still lost and found again
after a stay; with the store's half the look that arrives while the
tracker is unsure takes the subject along, and nothing is lost. The two
printed stays end as expected. The first: the look of frame 187.033,
with 0.73 s of walk from the box of 186.300, 0.66 widths; a subject is
on the speaker again after 0.47 s, where main needed 1.5 s and a new
number. The second: the look of frame 18.600, after the tracker took
back nine boxes, 1.01 widths against a reach of 1.9. The band's
outcomes are the same in every build. On the walk-on clip one people
subject fewer is lost and one fewer made, and uncertain frames go from
1,309 to 1,322. The microphone's rows do not move.

The store took a pair along through the new path fourteen times in the
five replays, and all fourteen went to the subject's own thing, judged
from what follows in the trace. One cost was found, once (sermon,
latency 13, at 283 s). After a take-back the trail holds a box before
the silence and one after it; matching reads the look's frame off the
line between the two, and that line lay on the speaker's detection
where the boxes taken back had not. The look agreed instead of
restarting the tracker, and the box sat badly on the speaker for one
second longer than with the rule alone. No number changed. With the
rule off and the store's half on, one replay differs from main: a
silent microphone tracker's subject is taken to the microphone in the
speaker's hand by a look that main refuses.

A wall-clock test file (`ac-engine/tests/alignment.rs`) fails on the
Mac under a load of 85 from other work and passes alone; none of the
new tests is of that kind.

**The microphone in the speaker's hand is open.** Nothing in the ninth
round is aimed at it. A rule to try, not built: after two looks that miss
a subject where its tracker has it, give the subject the walk of a lost
one (one width and three widths a second) from where the detector last
found it, instead of one width around the tracker's box. Its risk is the
neighbour's microphone: with the store full, about six of nine
microphone boxes a look have no subject. A larger `min_box_px` was tried
on the seventh round and did not help (above). The lasting answer is a
finer picture for narrow things, which is a larger change.

Known and left as they are, each written down under "Limits" in
`associate/reidentify.rs`, `associate/bystanders.rs`,
`associate/places.rs`, `associate/given_up.rs` or `associate/admit.rs`,
or in the module docs of `associate/one_thing.rs` and
`tracker/track.rs`:

- A subject that was lost where a tracked performer now stands stays
  lost, pinned or not: the store cannot know that it is the same
  person. When it was, their old number is not used again.
- A performer who is found under two prompts and held by the operator
  as two subjects stays two for as long as one of them is on air,
  pinned or hidden.

- A thing found now and then still has two rounds: twice it takes a
  slot, and costs the subject it displaces its number, before its place
  owes. One that half the looks find stays found for five looks about
  once in thirty tries, clears its place, and starts again.
- The memory is of a place. A thing found at a new place each time, a
  microphone in a hand, is held to nothing, and a faint box that jumps
  about within a walk of itself passes for someone walking.
- Seen on the review's mixed stage and not looked into (twelve slots,
  seventeen things, the performers hidden now and then): three more
  things that 20 to 60 % of looks find, each outscoring every performer
  of its prompt, make a performer's return take 2.9 looks on average
  instead of 0.8, and one in ten more than five. The fourth round does
  the same. A slot goes by score, and nothing weighs how often a thing
  is found against it.

- Two narrow things of one prompt closer than 13 px (of 1280) at one
  level are one place and get one subject: a pair of microphones side by
  side on a lectern, in a shot of the whole stage.
- A microphone in a hand carried past one on a stand that close is a
  second box there on that look, and its subject follows a look later.
  On a look that misses the stand it is taken for the stand. A rule to
  try if the Mac shows this: a box that continues a thing standing by,
  while a subject of its prompt that this look missed is within a walk
  of it, takes nobody's slot on that look.
- Someone whose tracker stayed behind, and whom the next look finds more
  than a box width from its box (a brisk walk), still takes the slot of
  the weakest subject of their prompt instead of their own. The old
  subject frames nothing until the engine stops believing its tracker,
  three seconds after the detector last found it.
- A look that misses a performer whose tracker holds them rightly, and
  first finds something of their kind within a box width of them, moves
  their subject there (the seventh round, "What it costs").
- Two prompts that find the same narrow thing a few pixels apart make
  two subjects: prompts become aliases by overlap.
- When one look leaves more than 128 things without a subject, the ones
  left over last are not remembered, and a newcomer among that many
  takes nobody's slot until fewer are left.

- Position is all the store has. A microphone in a hand that passes one
  on a stand at the same height can trade subjects with it, and someone
  who walks up beside a subject that is lost for a moment takes it over.
- A walk is counted sideways and at one level: someone coming down stairs
  or towards the camera, or a microphone in the hand of someone walking,
  is new with every look until it stands still.
- A thing found by one look and not again within three seconds is new
  when it turns up again.
- With `reidentify_s` set to 0 a subject that one look admitted is retired
  by the next pass that misses it, as before the second round.

Next. The Mac has measured the ninth round (Part M, above). Part I's
fifteen minutes of the band and where the looped minute's extra
retirements fall are in the Mac's report (`scratch/mac-checks-pr39.md`
in the Mac checkout) and are not worked into this document. What is
open:

- **The speaker's shot.** One person pacing a stage with two or three
  numbers in most minutes was what an operator notices before anything
  else. With the tracker's first rule the Mac counts none to three new
  numbers on the speaker in five minutes and none to three wrong jumps
  (eight runs of the two builds that have it). What an operator still
  sees: four to six times in fifteen minutes the box stays some four
  seconds on a place the speaker has left, until the subject is lost
  and found again. These begin without a jump. What holds the box
  there is printed and answered (Parts N to Q, above): with the
  still-picture rule and the store's half the sermon replays have no
  stay that ends in a loss, no new number on the speaker and no people
  subject lost, at any of three latencies. The ninth round's tracker
  did not cure it and added jumps (Part M). What is left of the
  speaker's shot after that: the wrong jumps themselves (one or two in
  five minutes). A subject on air or pinned, which gets no walk; every
  replay so far had the wide shot on program, so that branch has never
  run on footage (replays with the director on auto are asked of the
  Mac as Part R1). A subject that is lost, which is measured from the
  box it was lost in and forgets what its tracker took back: 0.8 widths
  less reach, and nothing of the store's half behind a detector whose
  answers take longer than about 1.2 seconds. Matching, which reads a
  look's frame inside a silence off the line between the boxes around
  it (Part Q's one cost). And a source that stalls or repeats frames,
  which is one picture to the rule. The module docs of
  `tracker/still.rs` and `associate/reidentify.rs` list these under
  Limits. Built since (2026-12-26, measured under limit 4 of "The
  director's choice of shots"): a look that finds a subject whose
  tracker has let go starts that tracker again on the detection, and the
  tracker keeps what it knew of how the box had moved, so scenery is
  scenery again after the restart (`tracker/still.rs`, *Restarts*).
  Ideas from before the rule, none built, each to be measured on
  replays before it is kept, because the synthetic scenes have
  mispredicted the footage:
  - The ninth round's two witness frames with the frame of a moment ago
    as a third judge of old news, which is what the first rule has. By
    the Mac's prints it would call a place the subject has just left,
    and a place that changes slowly, old news again, and it leaves the
    start frame to say that a still look-alike is scenery wherever the
    box is. The Mac can count from the prints of its fourth run how
    many of the fresh peaks that frame would have refused, before
    anything is built.
  - "Still there" for what the start frame vouches for only, or for
    things and not for people: it is right about what stands still and
    vouches for a look-alike once the box is on it.
  - The tracker's picture of a subject is renewed when a look finds the
    subject where the tracker has it. Today it learns only from a fit of
    0.8 or better, so whoever turns stops being learned exactly when
    their picture goes out of date, which is what lets a look-alike fit
    better in the first place.
  - A finer picture for narrow subjects. The level is chosen so that
    the box's longer side fits `template_size` (32 pixels), which leaves
    a standing person 5 to 9 pixels wide and a microphone in a hand
    about 3. One level finer doubles both sides, at a higher cost for
    each match.
- **The reach.** The walk since the detector last found the subject,
  instead of one width for a tracker that reports, would have kept the
  number in the 7 and 8 cases above. What it would have done on the
  other looks with a box one to seven widths away that had not stood by
  is not known. The rule to try for the microphone (above) is this
  reach for a subject that two looks have missed.
- **Kept slots.** "What may be its own thing" asks for the prompt and
  the size. Asking for the level as well (the rule of a walk,
  `same_level`) splits the Mac's 21 cases as they should be split,
  except one microphone lifted 0.08 of the frame's height, which is the
  rule's limit. What is barred waits, at most the four seconds for which
  the slot is kept, and only when no slot is free; and the lost subject
  is then counted as given up when it is evicted, which is what stops
  two faint things from taking one slot in turn (the fifth round). A
  limit by distance says little: the microphone crossed four tenths of
  the frame in its six seconds.
- **The microphone in the speaker's hand** is without a subject on a
  sixth to a quarter of the looks (after `c2ee0c8` on 26 of 58, after
  `0bbc292` on 73 of 291, with the seventh round on 50 and 52 of 291; in
  Part K on 47 and 31 with the seventh round, 70 and 59 with the eighth,
  54 and 58 with the tracker's first rule), for up to eight looks
  running, and has seven or eight numbers in five minutes. Part L found
  why the eighth round loses it more often (above), and it is open.
  When no tracker starts on it and it moves further than the gates
  follow, its subject stays on nothing until the store gives it up,
  which takes
  `lost_after_untracked` (three seconds; about six in a studio, where it
  follows the detector's cadence). Until then the microphone gets a slot
  only with a look that outscores another microphone's subject. A rule
  to try: an untracked subject that the detector has not found since
  what may be its own thing turned up, steady, gives that thing its slot
  at once.
- **The band** replaces three subjects a minute, most of them a seated
  person for a guitarist that every third look finds, and back. That is
  the fair share at work between a prompt that finds a row of people and
  prompts that find one faint thing. Fifteen minutes will show whether
  the memory of given-up places ends it by itself.

After that, the shot of nothing. A tracker stuck on the backdrop is very
steady, so its subject's shots settle, and the director may suggest one
(in Auto mode, take it) until the engine stops believing the tracker,
three seconds after the detector last found the subject, and the store
loses it a second later. The seventh round sends such a subject after
its performer when a look finds them within a width; further off it
lasts those four seconds. In the demo studio such a shot is on offer
more often than not (the 1.16 above). Not measured on footage. A rule to
try: a subject that the newest look did not find where its tracker has
it is not suggested or taken, or counts for less, until a look finds it
again. Its cost is a good shot dropping out of the suggestions for one
look whenever the detector misses a performer.

Checked in the cloud: every rule switched off or bent in turn fails a
test. For the eighth round that is 89 single changes, of which one
changes nothing (guessing backwards from a subject's newest box, which
is never asked for: the memory of boxes answers for every time up to
it). The first run of them found a hole, since closed: an older lost
subject lying in exactly the speaker's box still got it in the aliasing
phase, by its lower number. For the tracker's rule it is 38 changes, of
which one changes nothing (a window's edge is no peak by two rules at
once). For the ninth round's store it is 63 single changes, of which
two change nothing (two further limits on which lost subject a box is
left for, in cases where that subject cannot take the box and the
places phase hands it on as before). The withdrawn tracker of that
round was checked with 96, of which six changed nothing that a test
showed. For the seven rounds before: 339 single changes;
four more change nothing the app can show:
running the places phase after the shadow check instead of before it,
what `followed` says before a subject was ever lost, and two ways of
reckoning the seventh round's reach that differ only when two looks are
applied with no frame's tracks between them, which the engine's order of
calls never does). Two of the earlier changes slipped through once the
seventh round was in, because it does the places rule's job for a narrow
subject in plain view; `associate/tests/places.rs` now also plays both
with a subject whose shots are hidden, which only its place finds.
600 random sequences of looks keep the rules that must hold whatever the
detector says (`associate/tests/random.rs`), the reviews' scenarios are
tests (`associate/tests/flicker.rs`, `associate/tests/places.rs` and
`associate/tests/given_up.rs`), the two faults the Mac's prints showed
are played in `associate/tests/stayed_behind.rs`, the eighth round's in
`associate/tests/one_thing.rs`, `spoken_for.rs` and `seen_under.rs`,
the ninth's in `known_apart.rs`, the tracker's look-alikes in
`ac-vision/src/tracker/tests/old_news.rs`, and the measured stage is
rebuilt in `associate/tests/crowded.rs`. The
reviews' simulated stages and the tracker's scenes are scratch
harnesses and not in the repository. They are kept with their logs,
and how to run them, in the project's files, which cloud threads see at
`/mnt/project-files/research/subject-store-sims/` and
`/mnt/project-files/research/tracker-probes/`. **The run on the Mac
with the head is the proof that counts.** On the Mac,
`scratch/pr39-run/rerun.sh COMMIT LABEL` builds a commit and repeats all
the runs above in about 13 minutes; since Part N a build is compared on
replays of the recorded detector answers instead (above), which is
exact. Reasoned, not tuned on footage: the
narrowest bearer (2% of the frame's width) and a hand's lift (8% of its
height) in `associate/reidentify.rs`, and the three looks of four. Seen
once and not looked into: "a person playing drums" matched nobody in one
pass of the band clip with Look closer on.

To check on the Mac before a show:

1. Done on `e2c2df7` (above); run again on the head: the manual gates
   below, with the Mac's ffmpeg 7.1.
2. The real-stage footage with OWLv2: a person walking onto an empty stage
   is framed and followed (no such footage was at hand on 2026-12-22);
   "a guitar" and "the lectern" get boxes; with "Look closer" ticked, read
   the time per look in the source's status line (`detect 850 ms`). A look
   of 2.25 s or more raises the slow-detector warning, and a result older
   than 3 s is dropped (`too old` in the same line): untick the switch
   then.
3. Settings…: the audio inputs macOS lists, the detector choice, the
   output form. Sources…: cameras. Each restart keeps the prompts.
4. Output to the real ingest: kill the encoder during a show
   (`pkill -f 'ffmpeg.*-f tee'`, which leaves the cameras' ffmpeg alone)
   and watch it start again; unplug the recording drive and watch the
   stream stay up; VideoToolbox as the encoder; `caffeinate` held.
5. Cmd-Q and Cmd-W during a show ask first; the closing notice shows; the
   launcher opens the same studio from the Finder and the Dock.
6. Keyboard shot switching (`1` to `9`, Space, Enter), never confirmed.
7. The two-hour soak of the production bar.

Not done in this pass:

- The tracker can still jump from a low-contrast subject (a shadow) onto a
  nearby performer when the stage light drops. A contrast check needs the
  footage to tune; the detector's vouching drops such a subject within a
  few passes meanwhile.
- Draft PR #6 is not merged. The round-3 finding it left open in the
  framing (a person cut at the knees pinning Medium and Medium close at
  the zoom ceiling) is fixed here on current `main`. Its bottom-cut
  framing was ported afterwards, on 2026-12-24 (`ac-framing`,
  `person::assumed`; ADR 0003's update of that day): a person the bottom
  of the picture cuts and nobody saw whole is cut from the crown on an
  assumed head, where the fill rule framed their whole visible body.
  Its alias evidence was built anew on 2026-12-25
  (`ac_subjects::shot_queries` and the engine core's shot planning; ADR
  0003's update under Presets): one stray detector pass no longer gives a
  subject another prompt's shots, and a prompt that starts to match a
  subject no longer renames one of their shots while it is on air. A
  second prompt's shots come with the second pass that finds the subject
  under it, within eight passes of the first, and go after 120 passes
  running that find the subject without it. The numbers were read against
  the detection logs of three recorded stage clips; a prompt that boxes a
  subject wrongly but regularly still gets its shots there, as before.
  One of the draft's fixes is left, its tracker contrast check (the
  light-drop jump above), whose fault still reproduced on `main` with
  synthetic pictures when the draft was gone through. Its tests are the
  reference: `tracker/tests/contrast.rs` in ac-vision, on
  `origin/round2-fixes`.
- Detector workers that hang are still stopped one after the other, five
  seconds each. The recording is finished first, so only the quit is slow.

## Project and standing rules

- Work in `/Users/nover/repos/auto-camera` on Noah's Apple Silicon Mac.
  Never modify the old prototype at `/Users/nover/Documents/ChatGPT/Auto camera`.
- The external specification is `research/lay-of-the-land.md`; architecture
  decisions are in `docs/adr/`. The [README](README.md) describes the product.
- GitHub Actions was unavailable for weeks because of billing and ran
  again on PR #39 (2026-12-22). A green run is welcome and not the gate:
  do not rerun Actions, set up a runner, or repeatedly comment about CI.
- Run the manual gates below on the exact PR head before merging, with a
  merge commit. Never force-push or rewrite branch history.
- Leave no app, ffmpeg, sidecar or test processes running.
- Noah's unrelated `platonic` computation takes priority. Do not pause or
  otherwise change it to make timing checks pass.

## Software changes

- [Camera PR #32](https://github.com/NoahIsCool/auto-camera/pull/32) releases
  every completed rawvideo frame promptly. FIFO test writers can stop during
  open or write. Decoder reaping retains ownership until the child exits;
  log-session locks are explicitly released after the buffered writer closes.
- [CoreAudio PR #29](https://github.com/NoahIsCool/auto-camera/pull/29) selects
  device inputs by exact UID, reconnects without substituting another
  microphone, and reports rate mismatches and discontinuities. The Stamper
  now uses a robust recent phase reference and prior-noise thresholds. It
  preserves noisy real rewinds, avoids cumulative movement from jitter and
  ramps, and treats split first callbacks correctly.
- [Drift PR #30](https://github.com/NoahIsCool/auto-camera/pull/30) corrects
  independent device clocks and protects a confirmed step's level while its
  fit settles, including returning excursions and variable blocks crossing
  that interval. It includes the current late-tick pacing fixes and the
  completed end-to-end scenario battery.
- The engine's phase lock now compares consecutive, timely reference reads.
  After an engine stall, it resumes on its original tick grid. The 30 fps
  regression covers both skipped ticks and a burst of catch-up ticks.

The implementation and regression commits include `bbdf1c9` (camera release
and shutdown ownership), `0564dfa` (Stamper), `4171104` plus `d5c7557` (drift
guard), and `4c4f0cc` plus `e453e31` (battery). The PR bodies record final
integration validation and the remaining board checks.

The full release battery passes 12,030 identifiable scenarios and 24 separate
startup-ambiguity policy cases. The latter have identical observable inputs
for competing histories and are not exact-loss reconstructions. Assertions
also measure raw PTS movement, final audio displacement and net inserted/cut
frames independently of the stamped timeline. Baselines were run against both
older Stamper implementations; neither passed the full battery.

Reproduce the wide battery:

```sh
AC_STAMPER_SWEEP=full cargo test --locked --release -p ac-engine --lib battery -- --nocapture
```

Changed-module branch coverage measured separately: Stamper timing 59/60,
excursion 14/14 and anchor 13/14; drift estimator 45/48 and epoch 29/32.
These are module results, not full-project coverage. Verus was unavailable;
no formal verification is claimed. Native CoreAudio compilation and synthetic
recording checks do not establish physical-board behavior.

## Manual gates

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
ORT_SKIP_DOWNLOAD=1 cargo clippy --locked --workspace --features auto-camera/onnx --all-targets -- -D warnings
cargo clippy --locked --target aarch64-apple-darwin --workspace --features auto-camera/coreaudio,ac-sources/coreaudio-hw --all-targets -- -D warnings
AC_REQUIRE_FFMPEG=1 cargo test --locked --workspace
cargo +1.92 check --locked --workspace --all-targets
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --document-private-items
ORT_SKIP_DOWNLOAD=1 RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --document-private-items --features auto-camera/cuda
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --document-private-items --target aarch64-apple-darwin --features auto-camera/coreaudio,ac-sources/coreaudio-hw,ac-sources/capture-hw
python3 -B scripts/module_size.py
python3 -B scripts/licence_manifest.py
python3 -B -m unittest discover -s scripts -p "test_*.py"
cargo test --locked -p ac-vision --features onnx
```

On Linux with Xvfb and xdotool installed, add `AC_REQUIRE_X11=1` to the
test line, so that the window's test on a real X server cannot skip
(docs/testing.md).

The last line links ONNX Runtime, which the build downloads. Where it
cannot, point it at a library on the machine, such as the one in Python's
`onnxruntime` package: `ORT_LIB_LOCATION=<folder with libonnxruntime.so>
ORT_PREFER_DYNAMIC_LINK=1`, and the same folder in `LD_LIBRARY_PATH`. It
was not among these gates until GitHub's onnx job failed on `5f73b90`: a
test in `onnx_owl/tests/tiled.rs` compared two detector runs to the last
bit, and they were one rounding step apart in one score. It compares up
to rounding now.

When sidecar files change, also run their unit tests and Ruff checks. Known
load-sensitive tests include the restarted-receiver stream test and camera
alignment checks (the real-time loudness test was one until its readings
followed the silence that its run counted, see the top of this file).
Investigate an idle rerun and an unchanged-main comparison before declaring
a regression; do not weaken their assertions to accommodate contention.

## Roadmap record

Keep roadmap information in this file, as Noah requested on 2026-10-30.
The original private roadmap is the
[Claude artifact](https://claude.ai/artifact/V6Cx7mh64gG6AvphP6aecs).
Its contents and current row statuses could not be read: it required sign-in
and a CAPTCHA. After the verified merges, Noah explicitly said **"Leave the
roadmap for later."** We did not edit the external artifact; its update is
deferred. The local statuses below record completed software, not a claim
that the Claude rows were updated or physical hardware was validated.

| Package | Local software status | Merged work | Remaining validation |
|---|---|---|---|
| A6 — CoreAudio board input | Done | [PR #29](https://github.com/NoahIsCool/auto-camera/pull/29), gated head `fbdd18b`, merge `feea725` | Board UID/channel/rate listing; physical capture; unchanged sample rate; readiness; unplug/replug without default-microphone substitution. |
| A5 — Audio clock-drift correction | Done | [PR #30](https://github.com/NoahIsCool/auto-camera/pull/30), gated head `d4a34ea`, merge `db4658a` | Hour-long clap/alignment check within 20 ms; correction/reset/step telemetry; reconnect recovery; rate-change warning and output restart. |

Camera capture and shutdown fixes also merged in
[PR #32](https://github.com/NoahIsCool/auto-camera/pull/32), gated head
`bbdf1c9`, merge `1152553`. Final integrated `main` at `db4658a` has the same
source tree as the gated A5 head: all required manual gates passed, with
1,964 Rust tests/doc-tests, 42 script tests, the 12,030 identifiable scenarios
and 24 separate ambiguity-policy cases above. Native CoreAudio builds and
synthetic recording smoke tests passed; the final recording had zero drops.
The PR checklists retain the exact physical-board commands and acceptance
steps. Detailed local evidence is in
`scratch/handoff-2026-10-30/RESULTS.md` (ignored scratch, not tracked in Git).

When the external update is resumed, A6 and A5 should be marked Done for the
merged software while retaining the outstanding hardware checks. No other
roadmap package statuses were read or inferred. The known follow-ups and
decisions waiting on Noah remain listed below.

## Next work

1. Noah: the Mac checks of the production pass above, then merge its pull
   request.
2. Noah: complete #29's physical-board checklist, then #30's hour-long A/V
   alignment, reconnect and sample-rate-change checks.
3. Keep the local roadmap record above current. Leave the external Claude
   update deferred until Noah resumes it.
4. Close draft PR #6 once its last finding is fixed or judged not worth
   fixing: the light-drop jump, which its tracker contrast check
   addressed (the footage run decides); see "Not done in this pass" above.
   Its bottom-cut framing is ported, and its alias evidence is built anew.
   Its checklist remains `git show origin/notes/mac-checks:mac-checks.md`.

## Known follow-ups

- After a fresh source restart, pacer recovery can cut a late tick's audio,
  leaving it early by up to about 80 ms.
- Measure `-thread_type slice` throughput on the Mac's ffmpeg; the older
  ffmpeg 6.1 measurement showed a 4K throughput cost of about 20%.
- Timestamp classification remains heuristic. Events inside the learned
  noise envelope and indistinguishable startup histories cannot always be
  recovered exactly.

Still waiting on Noah: evaluation footage, cameras/streaming platform/priority
subjects, ADR 0003's open framing and zoom decisions, and a spec amendment
before raw multitrack audio work.
