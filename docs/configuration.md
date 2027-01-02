# Configuration files

You never need to touch a config file. Everything a show needs is set in
the window, which writes these files itself: **Sources…** chooses the video
file or the cameras, **Settings…** the sound, the detector and the output,
and **Save show** keeps the prompts, the director's mode and the transition
(see [The operator window](window.md)). This page is for automation
(headless runs, `--check`, scripts) and for the curious. A studio file can
also hold more than the window sets: priorities for the prompts, and tuning
for the tracker, the subjects, the framing, the switcher and the director.

## Studio configuration

A studio is one TOML file (or JSON, by extension). It starts with
`schema = 1`, the layout its keys follow. A file without the key (any file
written before it existed) still loads, as schema 1, with a warning on
stderr and in the window's status bar to add it; a newer or unknown schema
is an error that says which one this build reads, so an older build never
half-reads a newer file. Every section but `sources` is optional, unknown
keys are errors, and relative paths are resolved against the config file's
directory, except `output.ffmpeg` and `output.record_path`, which, like a
path typed at Start Output, are taken from the working folder (a bare
`ffmpeg` from `PATH`); for a launch without `--config` that is the app's
own folder, whichever folder it was started from. A recording path may
start with `~` for the home
folder (`~/Movies/show.mp4`); its folder is made when the output starts,
and a recording that is already there is kept (the new one becomes
`show-2.mp4`). Beside a stream, the recording's drive may stop answering
for up to half a minute without the stream noticing (the recording
catches up, with nothing missing, when the drive answers again); a
longer stall holds the stream up as well, and a drive that fails ends the
recording with an alarm while the stream goes on. A studio fed by a local video
file ([`config/file-source.example.toml`](../config/file-source.example.toml)):

```toml
schema = 1

[[sources]]
id = "cam-1"
name = "Rehearsal"
kind = "file"                # or "synthetic" (width, height, fps, subjects), or
                             # "capture" (a camera; see "Cameras and capture devices")
path = "../media/rehearsal.mp4"
loop_playback = true
max_width = 1280
audio = true
# ignore = [{ x = 0.0, y = 0.8, w = 1.0, h = 0.2 }]  # see "Areas to ignore"

[[queries]]
name = "Speaker"
prompt = "a person speaking at a lectern"
presets = ["medium", "close"]  # wide is always there; also full, medium_close,
                               # or { id, name, size, headroom, max_zoom }
priority = 4                   # 1 to 5, higher first: ahead of the drummer (3)

[[queries]]
name = "Drummer"
prompt = "drummer wide"        # no presets: the shot word "wide" picks Full, and
                               # the detector is asked for "a person playing drums"

[detector]
kind = "owl"                 # "sidecar" (SAM 3.1, see detectors.md), "synthetic" (ground truth) or "none"
model = "../models/owlv2-base-onnx/model.onnx"
tokenizer = "../models/owlv2-base-onnx/tokenizer.json"

[discovery]
rate_hz = 1.0                # detector passes per second per source

[director]
mode = "suggest"             # off, suggest or auto
profile = "music"            # talk or music
takeover = "suggest"         # what your switching does in Auto mode: suggest, pause or director
pause_s = 10                 # with takeover = "pause", seconds each action holds its takes
skip_s = 30                  # seconds a skipped suggestion stays out

[output]
width = 1280
height = 720
fps = 30
audio_source = "cam-1"       # program audio from this source
# audio_delay_ms = 120       # sound this much later than the picture
# rtmp_url = "rtmp://live.example.com/app/STREAM-KEY"
record_path = "recordings/show.mp4"
```

A query's `priority` ranks its subjects for the director: a whole number
from 1 to 5, higher first. When no query gives one, the list order is the
ranking: the first query has 5 and each later one a level less, down to 1.
Once any query gives one, a query without one has 3. Shots take turns, the
one longest off air first, and each level a subject's query stands above
another's makes its shots' waiting count one and a half times. So a higher
prompt's shots come round sooner: about one and a half times as often per
level on a full stage, less on a small one, where turns come whole (among
five shots, one two levels up has every third or fourth turn; among three,
a level changes nothing). No prompt is crowded out, however many shots
the others have. A shot
counts in full when its picture shows its subject, whether the subject
stands or walks; one that shows only part of it waits longer, and one that
shows under five sixths of it goes on air only when there is neither a
better shot nor a wide to go to. A subject that has just appeared is
treated as having waited a minute: on a small stage it goes next, on a
full one it can wait minutes behind shots that have waited longer. The
director never cuts between two pictures of one camera that largely
overlap, so people who stand side by side on one camera need two
`presets` each (a medium and a close overlap little): with one each, the
one in the middle is not shown. A subject is ranked by the query that
first found it, not by other prompts that also box it (one stray box would
otherwise rank the wrong person up). Only differences count: queries that
all share one priority are directed as with no ranking at all, and a query
that finds no one changes nothing. The wide stands outside the ranking: it
opens the show and is where the director goes when no subject shot is good
enough. A query added in the window joins the end of the list (or gets 3
when priorities are given), and a priority outside 1 to 5 is a
configuration error.

Further sections tune the `tracker`, `subjects` (limits and lost/retire
times), `framing`, `switcher` (default transition, `start_on_wide`,
settle-before-take), `monitors` (monitor and multiview tile sizes and
rates) and `lexicon` (see [Prompts](prompts.md)); see
`crates/ac-engine/src/config.rs`. Every
value is checked when the file loads; the `output` table with the
encoder's own ranges (even sizes up to 7680x4320, 1–120 fps,
`video_bitrate_kbps` 100–100000, `audio_bitrate_kbps` 32–512,
`keyframe_seconds` 1–10, an `rtmp://` or `rtmps://` URL), so a bad value
fails at load rather than when the output starts.

A source that cannot be opened when the engine starts (a file that is not
there yet) does not stop it: the other sources run, the window's status
line shows that source `OFFLINE` (or `RECONNECTING`) with the reason, and
it is retried with a backoff of 0.5 s doubling to 8 s, so it goes on air
once its input appears. A source that loses its input while running (its
ffmpeg killed or crashed) is reopened the same way. If it is the
`audio_source`, an output started after it came on air carries its audio.
Only a source setting no retry can fix (a synthetic pattern that cannot be
made, a `max_width` below 2, a capture request no camera could deliver)
stops the start.

### Areas to ignore

A camera that looks at a stage also sees the audience, a screen that
repeats the speaker, a photo on the backdrop. A source leaves such things
out with `ignore`: up to 8 rectangles of its picture, each with `x` and
`y` (its top left corner), `w` and `h` as fractions of the picture. The
window writes this key when you drag the rectangles on the camera's
picture ([Areas to ignore](window.md#areas-to-ignore)); by hand it looks
like this:

```toml
[[sources]]
id = "cam-1"
kind = "capture"
unique_id = "0x14200000046d085e"
ignore = [
  { x = 0.0, y = 0.8, w = 1.0, h = 0.2 },    # the audience: the lower fifth
  { x = 0.62, y = 0.05, w = 0.3, h = 0.3 },  # the screen
]
```

A box that the detector returns with four fifths or more of its area
inside the rectangles makes no subject and speaks for none. A face on the
screen goes; a speaker who stands in front of the screen stays, being
taller than it. Under each prompt the window says how many boxes of the
newest pass lay there ("no matches · 2 in an ignored area"), and the
headless summary has the same count (`ignored`) and the source's list.
The rectangles are the camera's, so a show file does not carry them.

### Program audio

Program audio is one stereo pair. `output.audio_source` names a source,
for its embedded audio (not a capture source: a camera's audio is not
captured), or an audio input: an audio-only feed such as the soundboard's.
That is the board itself on the Mac (an audio device, below), or a WAV or
RF64 recording of the board, played as a live feed:

```toml
[[audio_inputs]]
id = "board"                 # not a source's id
name = "Soundboard"
kind = "file"
path = "../media/board-rehearsal.wav"
loop_playback = true
channels = [3, 4]            # left and right, counted from 1; [5] puts 5 on both sides
channel_count = 16           # optional: what the input has, checked before use

[output]
audio_source = "board"
```

The picked channels are copied as they are; nothing is mixed. Without
`channels` the program takes channels 1 and 2, or a mono input's one on
both sides at full level. A pick beyond `channel_count` fails the load; an
input that opens without the picked channels, or with another count than
`channel_count`, stays offline with the reason and is retried, like a
source. The log says when an input goes offline, comes back or stops,
with the reason (`audio input board: running -> offline (...)`), and
writes a reason that every retry repeats only once. Program audio reaches
the encoder at the input's own rate (48 kHz while the input has not
connected), and the encoder converts it to 48 kHz AAC. The engine never
waits on an input: a stall is filled with silence and the late audio after
it cut, so the program stays in sync.

An input on its own sample clock (a board's USB interface, typically tens
of ppm off the engine's clock; 100 ppm is a second over three hours) is
corrected for drift: the engine measures the drift from the blocks'
timestamps against their sample counts and resamples the input by that
much, before the pacing above, with a band-limited (windowed-sinc)
resampler whose ratio changes smoothly, up to 1000 ppm. In simulation a
board 100 ppm off stays within 20 ms of the video for three hours with no
silence inserted and nothing cut. A step in the timestamps is never taken
for drift: up to 100 ms (audio a full ring dropped, a short loss) it is
made up once the next few blocks confirm it, with that much silence (or,
for timestamps that step back, that much cut), from a connection's third
block on as later, and the drift measurement carries on; beyond 100 ms (a
reconnection, a long loss) it is a break: the pacing above fills the gap
and the measurement starts again. A loss close to 100 ms can run the
pacing out of slack before the blocks after it confirm the step; it then
fills the gap itself and cuts exactly the silence it filled from the late
audio (splitting a block where the cut ends), so the gap is made up once.
A timestamp that strays and comes back within three blocks (a glitch in
the device's clock) is not a step: no block is edited for it. One that
stays off for four blocks or more (spanning at least 6 ms, should its
blocks be shorter than 2 ms) is taken for a step and made up, then taken
back once four blocks confirm the way back: two short edits of its size
(silence and a cut), audio off by that much for about as long as the stray
lasted, and no lasting offset. Audio the pacing drops at its 100 ms limit
while that silence is in is given back as silence once it is out, if that
is within a second of the drop, while the pacing owes no silence of its
own, and with audio then no more than 50 ms ahead (where it was before the
step); otherwise it stays dropped, and the program plays that much early.
What is not corrected: blocks within a dead band of 2 ppm pass through bit
for bit, as a file input on the engine's clock always does; a source's
embedded audio is never resampled, and drift of the video itself (a camera
against the engine) is not corrected; drift beyond 1000 ppm is left to the
fills and cuts. The output's statistics in the window show the program
input's
correction (below zero for a board whose clock runs fast), its resets and
the steps made up, with the trouble a running input delivered through
(a device's discontinuities) on a weak line under it. While the input is
not running, it shows its state and why instead, in amber; while it is not
heard for its rate, it shows only why. A headless summary reports them for
every input (`audio_inputs`: `id`, `name`, `program`, `correction_ppm`,
`drift_resets`, `drift_steps`).

On the Mac the board is an input of `kind = "device"`: its USB audio
interface is a CoreAudio device, and so is anything else with a CoreAudio
driver (a Dante Virtual Soundcard, an AVB or MADI interface). It is named
by its CoreAudio UID, which stays the same when it is replugged. In the
window, **Settings…**, Sound lists the input devices with their channels
and rate and writes this entry for the one you pick, with the two channels
that make left and right, so the UID is never typed. For a studio file
written by hand, `--list-audio-devices` prints it for every input device,
ready to paste:

```sh
cargo run --release -p auto-camera --features coreaudio -- --list-audio-devices
```

```text
2 audio input devices:
  MacBook Pro Microphone (the default input): 1 input channel at 48000 Hz
    uid = "BuiltInMicrophoneDevice"
  SQ: 32 input channels at 48000 Hz
    uid = "AppleUSBAudioEngine:Allen&Heath:SQ:1A2B3C:1"
The window's Settings... lists these devices and stores the one you pick.
For a studio file written by hand, copy a device's uid line into its [[audio_inputs]] entry, with kind = "device".
```

```toml
[[audio_inputs]]
id = "board"
name = "Soundboard"
kind = "device"
uid = "AppleUSBAudioEngine:Allen&Heath:SQ:1A2B3C:1"
channels = [1, 2]            # the board's stereo bus on its USB channels
channel_count = 32           # optional, as for a file
```

The device is captured with all its input channels at the rate it runs at,
and each block carries the time it was captured, on the engine's clock:
the host time CoreAudio stamped it with, less the device's latency as the
connection's first buffer had it (a few to tens of milliseconds, the same
for every block of the connection, so only how the times advance
matters). The rate is kept, but the cpal library that opens the
stream switches a device that offers a 32-bit float format at that rate to
it: a setting of the device that stays after the show and that Audio MIDI
Setup shows. Only the device with exactly that UID is opened: one that is
not connected leaves the input offline, retried like a source, so the
board comes on air within seconds of being plugged in, and back after it
was unplugged; the default microphone is never opened in its place. On
air, it is heard if it runs at the rate the output was started with: the
board's own if it was connected then, 48 kHz if the output started before
it was. A board at another rate (one plugged in at 96 kHz after the output
started without it, or one whose rate was changed during the show) is not
heard until the output is restarted, which its error and the alarm
"program audio unheard" say. The log says why it is offline, with the
UIDs of the devices that are connected, and says it again when that list
changes. A glitch the input delivers through (audio dropped because the
input fell behind its device, a jump in the device's timestamps, an
overload CoreAudio reports) keeps it on air: it is counted, kept as the
input's error (`audio discontinuity (3 so far; the device reported 2 overloads): ...`)
and written to the log, at most a line every 10 s. Overloads are counted
and logged apart from what the input measures, since one that lost audio
also shows as the gap it left, and the line saying how much it lost must
not wait behind the overload's. A timestamp jump outside the recent
jitter range (at least a millisecond) is reported half a second after it,
once it has lasted; timestamps that are off for a few blocks and then
back, in one step or
several, are one timestamp glitch, with no audio missing and the input's
timeline as it was, and timestamps that only scatter by more than a
millisecond move nothing for good. A recent median timeline prevents
short noise bursts or late ramps from moving the map, while a lasting
rewind remains a rewind under the noise already present. The first
callback stays provisional even when it is split into smaller blocks.
A device that sends nothing for 2 s is reopened. Device inputs need
macOS and a build with
`--features coreaudio`, which is opt-in like `onnx`; any other build
loads the config, `--check` reports the input as a problem saying how to
build, and the input stays offline with that message. macOS asks once
whether the app (or the terminal it runs in) may use audio input;
refused, the input runs on silence, until it is allowed in System
Settings, Privacy & Security, Microphone.

A source's embedded audio is mixed to stereo by ffmpeg as it is decoded,
with the matrix the encoder used on it before: a stereo track as it is, a
mono one on both sides at −3 dB, a 5.1 one with its centre and surrounds
folded into left and right at −3 dB and its LFE left out. A config
without `[[audio_inputs]]` therefore sounds as before. One reading
changes: for a track of more than two channels the loudness meter now
reads the stereo mix the encoder is given, not the track's own channels.

#### Sound and picture in step

A camera's picture takes longer to arrive than a soundboard's sound, so
left alone a clap is heard before it is seen. `output.audio_delay_ms`
(**Sound delay** under Settings…, Sound) puts the program's sound that
many milliseconds later than the picture, in the stream and the recording
alike: from -500 to 2000, 0 when not given. To find the value, record a
clap in front of a camera and raise the delay until the clap is heard as
it is seen. Below zero the picture is put later instead, in whole frames,
and the sound makes up the rest (the pictures held may take 1 GB of memory
at most, which only a program beyond 4K at 60 frames a second reaches).
The delay applies from the output's
start; the window's monitors are not delayed, and the output's
statistics name a
delay that is set. Mute is not delayed: it silences the output at once,
and the sound that returns afterwards is delayed like the rest.

### Cameras and capture devices

On macOS a source can be a USB/UVC webcam or an HDMI-to-USB capture
dongle, read through ffmpeg's avfoundation input
([`config/capture.example.toml`](../config/capture.example.toml)):

```toml
[[sources]]
id = "cam-1"
kind = "capture"
unique_id = "0x14200000046d085e"  # system_profiler SPCameraDataType: "Unique ID"
width = 1280                      # the mode to ask the camera for
height = 720
fps = 30
# pixel_format = "nv12"           # optional; uyvy422 otherwise
```

A camera is named by its unique ID, never by ffmpeg's device number, which
changes whenever cameras are plugged or unplugged: before every open and
every reconnect the source lists the cameras (`system_profiler
SPCameraDataType -json` and `ffmpeg -f avfoundation -list_devices true -i
""`) and finds the number the ID has now. Two cameras of one model have the
same name in both lists and are told apart by their order, which the two
lists are assumed to share. A camera that is not connected, or cannot be
told apart, leaves the source offline with an error listing the connected
cameras and their IDs; another camera is never opened in its place. macOS
builds a USB camera's ID from the port it is plugged into, so plug it back
into the same port.

The size and rate are required and, with the unique ID and the pixel
format if one is given, checked when the file loads, so a request no camera
could deliver (an empty ID, a size over 8192, a pixel format ffmpeg's
avfoundation input does not know) stops the start. Without a pixel format
the source asks for uyvy422, which macOS offers for webcams and capture
dongles, rather than leaving it to ffmpeg, whose own default (yuv420p) they
refuse. A mode the camera does not offer fails the source at once, with
ffmpeg's answer as its error: the reason, then the modes the camera has (up
to 64 lines of them; the error is in the log too). A camera whose ffmpeg
exits, or that sends no picture for 3 s (10 s after opening), is reopened
like any failed source. Camera audio is not captured yet.

## Shows

```sh
auto-camera [--config PATH] [--save-show PATH]                # Save show in the window
auto-camera --config sunday.show.toml [--check]               # open or check a show
```

A show is what the operator built on a studio: the queries (with their
presets, literal flags and priorities, those added while it ran
included), the director's mode and profile and the transition. The
window's **Save show** button writes it to a show file; nothing is saved
on a change, and a headless run, which changes none of these, saves
nothing. A show file is TOML (or JSON, by extension) that starts with
`show = 1`, its own layout number, and names the studio file it lies
over:

```toml
show = 1
studio = "/Users/me/studios/sunday.toml"

[[queries]]
name = "Pastor"
prompt = "speaker upper body"
presets = ["medium", "medium_close"]

[director]
mode = "auto"
```

The studio file stays the base. A show never holds the RTMP URL, so the
stream key stays in the studio file alone, and a show that gives
`rtmp_url` is refused. A saved show holds `sources` and `[output]
record_path` only where they differ from the studio file's (a show
written by hand with its own), so a camera added to the studio file, or
a recording path changed there, is in the show the next time it opens.

`--config` and `--check` take a show file as they take a studio file: the
studio file is read, the lists the show gives (`sources`, `queries`)
replace its lists, the keys it gives in `[director]`, `[switcher]` and
`[output]` replace those values, and the result is checked like any
studio config. As with a studio file's `schema`, a show of an older
layout is upgraded as it is read, with a warning (1 is the first), and a
newer one is an error.

Save show writes to `--save-show PATH` when given, back to the show file
the window opened, and otherwise to the `shows` folder of the data dir,
named after the studio file and a short hash of its full path (as in
`sunday-4b3716bc.show.toml`), so studio files named alike in different
folders get shows of their own. The data dir is `AC_DATA_DIR` when set,
which must be an absolute path (a relative one makes Save show fail and
say so), else `~/Library/Application Support/auto-camera` on macOS and
`$XDG_DATA_HOME/auto-camera` or `~/.local/share/auto-camera` elsewhere.
A show that would not open is not written, and a file that is not a
show, a show this build cannot read (one a newer build wrote), the show
of another studio file and the studio file itself are never replaced.
The write goes to a temp file beside the target, readable by its owner
only (`0600`), synced, then renamed over the target, so a failed save
leaves the previous show as it was. The status bar says where the show
went, or why it did not.

A saved show comes back by itself. A launch that names nothing (no
`--config`, no `--demo`, no `--save-show`) opens your studio with the show
last saved for it laid over it, as `--config` on that show file would,
says so once in the status bar, and saves back to the same file; a show
is opened only for the studio file it names. A saved show that no longer
opens (one a newer build wrote, or one that does not fit the studio any
more) never keeps the studio from opening: it is left out, the window says
so, and the reason is in the log. A headless run and `--check` read the
studio file alone, unless `--config` names a show.
