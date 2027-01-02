# The operator window

In the window: type prompts such as `a person speaking` or `speaker upper
body` in the Prompts panel; click a tile or press `1` to `9` for preview;
`Space` cuts and `Enter` (AUTO) transitions it to program, or drag the
T-bar; Output starts the recording and, with an RTMP URL, the stream.

## Starting the app

On a Mac set up with `scripts/install-mac.sh`, from the repository root:

```sh
cargo run --release -p auto-camera --features onnx,coreaudio
```

With no `--config`, the app opens `config/show.toml` (not in git: each
machine has its own), wherever it is started from: in the working folder
when the studio or the example configs are there, else in the checkout
the app was built in, which it then makes its working folder (and says so
on stderr and in the log), so the Finder, the Dock and a terminal in any
folder all open the same studio. The installer also writes
`Auto Camera.command` into the checkout, a launcher to double-click. If
the studio is missing, the window opens on the source
picker: choose a video file (Choose…, a typed path, or drop it on the
window) or tick the cameras macOS lists, and Open studio writes
`config/show.toml` from `config/file-source.example.toml` and starts.

You never need to edit that file: everything an operator chooses is in the
window, and what **Save show** saved (the prompts, the director's
mode, the transition) is back the next time the app starts.

- **Sources…** opens the same picker later, to switch to another file or
  set of cameras.
- **Settings…** sets where program sound comes from (the video's own
  sound, a soundboard or microphone picked from the audio inputs macOS
  lists, an audio file, or none) and how much later than the picture it
  is put ([Sound delay](configuration.md#sound-and-picture-in-step)), the
  detector (none, OWLv2 or SAM 3.1; one
  this machine cannot run is greyed with the reason) and the output
  (picture size, frame rate, video bitrate, encoder, and the stream address
  and recording file, which are then remembered).
- **Areas to ignore…**, above the list of subjects, marks what a camera
  leaves out ([below](#areas-to-ignore)); it restarts nothing.

The first two write the studio file that is open (`config/show.toml`, or the one
given with `--config`), changing only what they are about and keeping the
rest of it, comments included. Applying restarts the studio, so both are
off while the output is live; the prompts you added, the director's mode,
the transition and what you typed in the Output panel are carried over the
restart. So is what the Output panel says of a show that has ended (how it
ended, its recording files and its numbers), until you press Start again.
The window says "Restarting the studio…" and does not answer for
the few seconds that takes (cameras and the detector are opened again). If
the changed studio does not start, the file is put back and the
studio runs on as it was. The demo studio (`--demo`) is not changed from
the window. When a new studio is made on a machine without the detector's
model files, its detector is left off: the window says so once, and the
Prompts panel says "No detector is running" until one is turned on in
Settings….

### A studio that does not open

A studio that does not open never leaves you without a window. When the
studio file cannot be read as a studio, or the studio cannot start on this
machine (a detector whose files are gone), the window opens on a card that
says why and offers the ways out that fit: **Sources…** and **Settings…**
on that file, **Start a fresh studio** (a new one in its place; the file
you had is kept beside it, as `show.kept.toml`, never deleted), or **Try
again**. A headless run and `--check` say what is wrong and stop.

`--check` lists anything missing; a headless run without the file says how
to make one and stops. Nothing ever falls back to the demo. The first run after a build spends
2 to 3 minutes on the detector's CoreML compile ("preparing detector").

## The layout

The window is always dark and set in Inter, laid out after broadcast
switchers (vMix, ATEM Software Control, OBS) and sized for an operator
sitting back from the screen. A header bar carries Sources…, Settings…,
Save show, **Mute** (in a studio with program sound: one click fades the
sound out of the stream and the recording at once, whatever sound delay is
set; the button stays red and reads Muted until it is clicked again, the
sound then returns after the sound delay, and no key presses it) and the tally
lamps: the director's mode, ON AIR
(red while the stream is connected, amber while it connects, reconnects,
stalls or is down) and REC, each with the time the output has run, and
the studio clock; if the engine stops, a red banner says nothing is going
out, and if it stops responding (the picture freezes while everything
still looks live), a red banner across the top says so within two seconds,
until it answers again. Below it are the preview (green) and program (red) monitors, each
framed in its tally colour with the shot name laid over the picture, with
the transition (Cut, Mix,
Dip and its rate), CUT and AUTO (AUTO lit red while a transition runs) and a
T-bar between them; under them the
multiview of every shot with tally borders, tracking status and quality
(how much of its subject the shot shows: `tracking · 100%` normally, less
while the subject is leaving the picture, 0% while the tracker is unsure
where the subject is).
On the right: the director (mode Off/Suggest/Auto, profile Talk/Music, the
current suggestion and why, Accept and Skip, and Release while a shot you
staged holds preview), the prompts (remove one, or unfold **Add a query**
for a new one with its framings; it is unfolded already in a studio
that has none), the subjects (pin, hide or show them) and, once the
output has been started, its statistics (where it goes, frames, the
encoder's numbers and, while it streams, the stream's connection:
"stream connected · 3980 kbit/s", or in amber "stream reconnecting
(attempt 2) · 1 outage" after the ingest went away). These scroll when
the window is too low for them. The output itself does not: its RTMP
URL, recording path, Start or Stop and its state stand at the foot of
the panel, always in sight and always in the same place, however many
subjects are listed above. The panel is as wide as you drag its edge
(360 points as the window opens, 300 at its narrowest) and no card
makes it wider: a long prompt reads on under its name, and a subject
whose row has no room puts its state under its name, while its Pin and
Hide buttons keep their place at the panel's right edge. Under the
prompt a live
line says how it reads, for example "Detector sees: a person speaking ·
Framing: Medium, Medium close (person)", and the framing checkboxes follow
the prompt's shot words until you tick one yourself (see
[Prompts](prompts.md)). Under each live query, a line says what the newest
detector pass found for it ("3 matches · best 0.71", or "no matches" in
amber; with several cameras, a line for each, named after it), so a
prompt the detector does not understand shows up at once. Boxes in a part of the picture that the
camera leaves out are named apart ("· 2 in an ignored area", see
[Areas to ignore](#areas-to-ignore)). A tile whose preset's zoom ceiling keeps it looser
than its size carries an amber LIMITED badge in the corner of its picture,
and the monitors and the director's suggestion name it "Speaker 1 Close
(limited)"; its hover text says when it looks the same as another of the
subject's shots (two sizes both drawn at the ceiling).

## Areas to ignore

A camera often sees more than the show: the audience, a screen that
repeats the speaker, a photo on the wall. **Areas to ignore…**, above the
list of subjects, opens the camera's picture. Drag a rectangle over what
is not the show (up to 8 per camera), and what a prompt finds inside makes
no subject from then on. A box counts as inside when four fifths of it
are, so a speaker who stands in front of a marked screen stays.

The picture is the camera's wide shot. A camera of another shape than the
program (4 by 3 under 16 by 9, say) has a wide shot that shows only the
middle of what it sees; the form draws the rest as dark bands, and an
area can be dragged there too, since subjects are found there.

Nothing happens until Apply. Before it, the picture outlines the camera's
subjects, and a line says how many the areas would give up. A subject on
program or preview, or pinned, is not given up, so marking takes nothing
off the air; the detector no longer finds it there, and it goes like any
subject that is no longer found.

The same form opens from a wide tile's right-click menu, on that camera,
and from a subject tile's menu ("Ignore the area it is in…"), with a
rectangle already drawn around that subject. Apply restarts nothing, so
it also works while the output is live, and it writes the areas into the
studio file beside their camera
([`ignore`](configuration.md#areas-to-ignore)). Where the window does not
change the studio file (the demo, a studio written as JSON, a show that
brings its own cameras), the form says so first, and the areas then last
until the app is closed or that camera is changed in Sources. If the file
cannot be written, the status bar says so: the areas are in use all the
same, and the next Apply saves them too (the form offers it even with
nothing drawn).

## The status bar and its alarms

The status bar shows source frame rates, tick timing and dropped frames.

Above it, the status bar lists alarms (spec M14), one row each, for as long
as their cause lasts: the program black for 2 s while the output runs, the
program on a subject lost for half a second, the program's source sending
no new frame for over half a second, encoder drops, a failed output (and
one whose encoder stopped in the middle of a show, which the engine starts
again by itself after 1 s, doubling to 30 s: the alarm then counts down
and gives the attempt; an encoder that stopped is told with what ffmpeg
wrote as it ended, the cause first, with that it was killed or crashed
if it was, and with its exit status if it wrote nothing), the stream
reconnecting,
stalled (the ingest takes no packets) or down, a recording that stopped
while the stream goes on (the disk is full, the drive is gone), a
recording without audio (no audio track, or no source audio for 2 s),
program audio unheard (it connected, or came back, at another rate than
the output was started with: restart the output), and a muted program,
for as long as the output runs muted. Most clear only once
their cause has been gone for a while (a second for the picture and
audio, five for drops and for a stream taking packets again),
so they do not flicker; a failed output clears when the output starts
again (one the engine started again, once that has held for half a
minute), and a stream that is down or a recording that stopped when the
session ends. Acknowledge dims an alarm and removes its button,
but it stays listed until its cause clears; one that comes back is new.
With `start_on_wide = true` in the `[switcher]` table the first source's
wide is on program from the start (it shows black until the source
delivers), so a studio restarted after a crash goes out on a clean wide
instead of black. Scoring a trace of such a run (`ac-eval`) counts that
black as the start-up wait, not as a loss on program.

Two more rows watch the detector, for each source that looks for prompts.
*Detector not delivering*: no detection result has been applied for five
seconds (longer when a source's looks are spaced further apart: a low
`discovery.rate_hz`, or several sources taking turns on one detector), so
nobody new is found, though the people already framed are still followed
and the window otherwise looks healthy. The row says why in plain words (a
look takes longer than its result stays usable, the detector fails, its
process is starting again, or it does not answer) and what to do about it.
*Detector slow* is a warning in the same list: results are still applied,
but a look has taken at least three quarters of the time a result stays
usable (`discovery.max_result_age_s`) for five seconds, so new people are
found late. Neither is raised while the detector is preparing (a first run
compiles the model for two to three minutes; one still preparing after
ten is reported), for a source without prompts or off the air, or for a
detector's first look, which a model answers slowly; both clear after
five seconds of results, or of fast looks.

## Mouse, keys and quitting

| Input | Action |
|---|---|
| click a tile | stage it on preview |
| double-click a tile | cut it straight to program ("Cut now") |
| right-click a subject tile | pin, hide or re-acquire the subject, or mark the area it is in to ignore |
| right-click a wide tile | mark areas of that camera's picture to ignore |
| `1`–`9` | stage tile 1–9 on preview (during a transition, for its end) |
| `Space` | cut (during a transition, cut it short); refused if preview changed since you saw it |
| `Enter` | auto transition (during one, queue a take of the shot staged meanwhile); refused likewise |
| `Esc` | leave a focused field or control, so the shortcuts work again |

The tiles move when a subject comes or goes. A press that is made within
a quarter of a second of such a move was aimed at what stood there before
it, so it does nothing, and the status bar says "the shots had just moved,
so that press did nothing: press again". That holds for a click or a
double click where another shot has just taken the tile or the tile has
just gone, for a number that has just passed to another shot, and for
`Space`, `Enter`, CUT, AUTO or Accept right after such a press. A click
is judged where and when its button goes down, and a click that follows
another at once, as the second click of a double click does, goes with
the one before it: after a press that did nothing, wait a moment and
press again. A tile that is still under the pointer takes its click as
ever, and so does everything once the tiles have stood for that quarter
of a second. Scrolling the tiles yourself holds nothing back.

The same holds where the room of the tiles has just changed (an alarm
that comes up under them, or goes), and when the window stood still
while you clicked: a click that it could not give to the tile it was
made on stages nothing, and neither CUT, AUTO, Accept, `Space` nor
`Enter` takes anything when it followed such a click before the window
drew again. (A window that stood still can still hand such a click to
another control that the pointer came to rest on, the T-bar among
them.) `Space` after a click on a tile cuts that tile, however quickly
the two follow each other. A button that is held for most of a second,
or dragged, makes no click, on a tile as on any button.

Shortcuts are paused while a field or control has the keyboard (a prompt or
number being edited, or a control reached with `Tab`), and the status bar
then says "shortcuts paused"; they are also ignored on key repeat and with
Ctrl, Alt or Cmd held. While the output is starting or running, closing the
window or clicking Stop asks first, so a stray click cannot end the show; a
termination signal (Ctrl-C, `SIGTERM`) still quits without asking. On the
Mac, Cmd-Q and Cmd-W are the window's close button (Ctrl-Q elsewhere), so
they ask too. A close request that reaches the window while it is
minimized or wholly covered asks as well: the window comes to the front
with the question. The app puts no menu of its own in the Mac's menu bar (its
Quit would end the app without asking), so there is no Hide; what macOS
itself ends the app for (Quit in the Dock's menu, logging out, shutting
down) does not ask either, but ends the stream and finishes the recording
as any other way out does. Quitting
finishes the recording first: ffmpeg has 8 s to end by itself and is
stopped after that, and the app waits no longer than 12 s for the output
in all, also when ffmpeg is stuck (say on a recording drive that stopped
answering). The recording is a fragmented MP4, so what was written plays
either way.

After every Stop the app reads the end of the recording's file. The
Output panel reads "finished", with nothing under it, only when the file
it was writing was written to its end. When the end is not there (the
disk filled up in the last seconds, which ffmpeg itself often does not
report), or the file could not be read just then (it was moved, or its
drive did not answer), the output reads "failed" and says which; what was
written before plays. An ffmpeg that had to be killed was most often only
held up closing its stream (the server had stopped answering), long after
it had finished the file: the output then reads "finished", with "The
recording is complete." and what became of ffmpeg under it. A recording
that stopped in mid-show, as its alarm said then, is said again there:
"The recording stopped during the show", or "Nothing was recorded" when
no file is left of it.

When the output stopped by itself, the show's recording is in a file that
stops there, and in several files once the output was started again:
nothing is recorded while the output is down. The Output panel then lists
them under its state ("Recorded in 2 files, with a gap between them:"), a
line a file with how it ended: "complete", "stops where the output
stopped unexpectedly: its last moments may be missing", "being written"
for the one that runs, "stopped during the show (the disk is full)" for
one whose recording stopped while the stream went on. A file that needs a
look is amber. A file that held nothing was removed and is not listed.
Where the output ran without recording, because the recording was given
up before its first byte or the output had to be started again without
it, an amber line above the files says so: "A part of the show was not
recorded (the disk is full)", or "Nothing of the show was recorded" when
there is no file at all. From ten files on the oldest are counted in one
line. The list stays
until the next Start, also after a Stop that came while the app waited to
start the output again (which reads "finished" at once, as there is no
encoder to end); an Apply in Sources or Settings empties it, as it starts
the engine anew. The log has a line for each listed file, with its
folder, once how it ended is known, for a recording that stops in
mid-show at that moment, and for each part that was not recorded (under
the file's name where the log had named it as stopped in mid-show, and
nothing was in it after all).

A window that is closed during a show says how the output ended once the
engine has finished it, unless the Output panel had already shown just
that for five seconds, all of it in sight (it is at the foot of the side
panel, where only a long list of files can be cut off) and with Auto
Camera's window the one in front. After a clean finish it goes at once.
After anything else (an
output that failed, a finish with a note, a show in several files, a
file that needs a look) it stays up on a card, "How the output ended",
with the state, the note and the files as the Output panel gives them,
and the folder they are in. Quit Auto Camera on the card lets the window
go, and so does closing it once more. For its first second and a half
the card answers neither, so that a key or a click made while the window
was busy does not take it away unread. A quit key that is still held
down does not close it however long it is held, only one pressed anew;
and presses that follow each other by less than half a second are all
held back, until one comes after a pause. A termination signal and the
system's own Quit show no card. Nor does an engine that hangs before it
has ended the output: that output ends once Auto Camera has quit, and
stderr and the log say that how it ended is not known and name the files
to play. The card's lines go to stderr too, and the log has its own line
for the end of the session and for each file.

## During a transition

A running transition does not block the controls. A shot staged during
one waits for its end and then lands on preview (the preview caption says
"next …"); Auto queues a take of it, which fires once, when the transition
ends, if the shot is still available, and is otherwise dropped with a
notice saying why. Cut cuts the transition short: the shot it brings in,
which the preview monitor shows, lands on program at once, provided it is
still available; a shot staged meanwhile then lands on preview, and a take
queued of it is cancelled. A double click on a tile still puts that tile
on air at once, ending the transition in the same step. The T-bar and the
clock never share a transition: the T-bar cannot take over a running Auto,
and while the T-bar holds a transition CUT is disabled, and `Space` and a
double click on a tile are refused with a notice (the lever finishes or
abandons it; the double click's first click still stages the tile for the
end).

## Preview, takes and the director

Preview is the operator's. Cut and Auto (the buttons, `Space` and `Enter`)
take the shot the window showed on preview when you pressed (or the shot
you had just staged, while the picture has not caught up), and Accept the
suggestion the panel showed; if that changed in between (the director
restaged preview or moved its suggestion on a moment earlier), the take is
refused with a notice, so none of them puts on air a shot you did not see.
The T-bar is not fenced: it takes whatever preview holds when you start to
move it. A shot you stage holds preview against the director: in Suggest
mode it never stages a suggestion over yours until you take it or click
Release, and the status bar says what it held back. Skip leaves the current
suggestion out of the suggestions for `skip_s` seconds. While the director
runs in Auto mode the program monitor carries a red AUTO badge, and your
own switching (a key, a click on a tile, Cut, Auto or the T-bar) takes over
as `takeover` says: by default it drops the director to Suggest; `"pause"`
holds its takes for `pause_s` seconds after each action, counted down on
the badge; with `"director"` it carries on and stages its shot over yours.
A notice says which happened.

The director suggests a shot that shows its subject, never the one on air
or one too like it. Such shots take turns, the one longest off air first;
a higher-priority prompt's come round sooner, and none is crowded out.
Someone who walks gets their turn like someone who stands, and a subject
the tracker doubts for a moment keeps its place in the queue. In Auto mode
the director takes the suggestion when the shot on air has had its time,
waits up to half a second if the suggested camera is still travelling to
its subject or its subject is in doubt, a little longer if a better shot
is about to take the suggestion's place, and cuts back to the wide when
the shot on air has lost its subject for half a second.

## Settle before take

Settle-before-take is off by default. With `[switcher.settle]`
`enabled = true`, a Cut, Auto or Accept pressed while the preview crop is
still travelling to its subject (its settledness below `threshold`, 0.6 by
default) waits for it to settle, at most `max_wait_s` (0.5 s by default and
at most), and the preview caption says `waiting for preview to settle`.
Press again (`Space`, `Enter`, CUT, AUTO or Accept) to take it at once; a
press in the half second after the take went on air by itself counts as
that second press and does nothing (but `Space` lands a mix still
running), so it never cuts straight back.
Staging another shot puts the waiting take on air first, as it would have
gone at once without the rule. A double click on another tile is a staging
and then a Cut now, so the waiting shot is on air for the length of the
double click before the tile cuts in. A T-bar move never waits and replaces
a waiting take, unless it does nothing (the lever at its rest end). If
preview changes while a take waits, it is dropped with the same notice as
any fenced take. The director's own takes are not held by this setting
(they have the half-second wait above, always). Whether or not it is
on, the preview caption turns amber and says `subject N lost` when the
preview shot's subject is lost; it only warns, and the take goes ahead.
