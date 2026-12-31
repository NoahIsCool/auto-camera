//! The engine's published state: one immutable [`EngineSnapshot`] per tick.
//!
//! The engine thread owns all mutable state. Once per tick it assembles an
//! `EngineSnapshot` and publishes it as an `Arc` into a latest-value
//! mailbox ([`crate::mailbox::Latest`]); readers (the operator UI, the
//! headless runner, tests) take the newest one whenever they like, never
//! block the engine and never see a half-updated state. Pictures in a
//! snapshot (monitors and multiview tiles) are `Arc`-backed frames, so a
//! snapshot is cheap to build and to clone; tiles that were not re-rendered
//! this tick are shared with the previous snapshot.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ac_audio::LoudnessReading;
use ac_core::{
    ParsedPrompt, Preset, QueryId, Rect, ShotId, ShotSize, SourceId, SubjectId, TrackState,
};
use ac_director::{CandidateKind, ContentProfile, DirectorMode, Reason, Takeover};
use ac_media::{SourceState, VideoFrame};
use ac_output::{AudioFormat, EncoderStats};
use ac_switcher::{Queued, SwitchError, Transition};

use crate::audio::AudioPacerStats;
use crate::catalog::ShotStatus;
use crate::output::parts::RecordingPart;
use crate::presentation::PresentationStats;
use crate::schedule::TickTimer;
use crate::vision::VisionStats;

/// Tally lamps of a shot, which follow the switcher's exposure.
pub use ac_switcher::Tally;

/// One shot as the operator sees it.
#[derive(Debug, Clone)]
pub struct ShotView {
    /// Stable id.
    pub id: ShotId,
    /// Operator-facing name.
    pub name: String,
    /// Source the shot crops from.
    pub source: SourceId,
    /// Wide or subject shot.
    pub kind: CandidateKind,
    /// The framed subject, for subject shots.
    pub subject: Option<SubjectId>,
    /// The preset id, for subject shots.
    pub preset: Option<String>,
    /// Current crop in normalized source coordinates.
    pub crop: Rect,
    /// Director quality in `0..=1`: how much of its subject the shot
    /// shows, 0 while the subject is lost or not believed, 1 for a wide
    /// ([`crate::catalog::score`]).
    pub quality: f32,
    /// Framing settledness in `0..=1`: how close the camera is to rest on
    /// its ideal framing. It times takes and is in no score.
    pub settled: f64,
    /// The preset's zoom ceiling keeps the shot looser than its size, as
    /// for a close-up of a distant person; the multiview labels it.
    pub limited_by_zoom: bool,
    /// Another shot of the same subject this zoom-limited shot looks like
    /// (both drawn at the ceiling); see
    /// [`ShotEntry::same_picture_as`](crate::catalog::ShotEntry::same_picture_as).
    pub same_picture_as: Option<ShotId>,
    /// Health.
    pub status: ShotStatus,
    /// The shot can be put on air.
    pub available: bool,
    /// Tally lamps.
    pub tally: Tally,
    /// Multiview tile, refreshed at the thumbnail rate.
    pub thumbnail: Option<VideoFrame>,
}

/// One subject, including hidden ones (so they can be shown again).
#[derive(Debug, Clone, PartialEq)]
pub struct SubjectView {
    /// Source of the subject.
    pub source: SourceId,
    /// Id, unique within the source; also its display number.
    pub id: SubjectId,
    /// Primary query.
    pub query: QueryId,
    /// Other queries it answers.
    pub aliases: Vec<QueryId>,
    /// Current box.
    pub bbox: Rect,
    /// Tracking or lost.
    pub state: TrackState,
    /// Latest tracker confidence.
    pub confidence: f32,
    /// Never retired automatically.
    pub pinned: bool,
    /// Shots hidden from the multiview.
    pub hidden: bool,
    /// On program or preview.
    pub protected: bool,
}

/// One prompt query.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryView {
    /// Stable id.
    pub id: QueryId,
    /// Operator-facing name.
    pub name: String,
    /// The prompt as the operator typed it.
    pub prompt: String,
    /// The prompt as read when the query was created: what the detector is
    /// asked for (`parse.model_phrase`), the shot words' sizes and the
    /// basis.
    pub parse: ParsedPrompt,
    /// Framings.
    pub presets: Vec<Preset>,
    /// Prompt feedback (spec M2): what the newest applied discovery pass
    /// of each source found for this query, in source order. A source is
    /// missing until a pass that looked for this query has been applied
    /// there.
    pub matches: Vec<MatchView>,
}

/// What one source's newest applied discovery pass found for one query, so
/// a prompt the detector does not understand shows up as "no matches" (or
/// a low best score) instead of silently framing nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchView {
    /// The source the pass ran on.
    pub source: SourceId,
    /// Sequence number of the frame the pass looked at.
    pub seq: u64,
    /// PTS of that frame.
    pub pts: Duration,
    /// Detections the detector returned for the query.
    pub count: usize,
    /// Highest score among them; `None` when there were none.
    pub best: Option<f32>,
    /// Those at or above the subject store's floor ([`Self::floor`]): only
    /// these can become subjects and shots. When the detector's cut-off is
    /// below the floor, the others are reported but framed nowhere.
    pub kept: usize,
    /// The subject store's lowest usable score (`subjects.min_score`, or
    /// the detector's floor; see `DetectorSettings::score_floor`).
    pub floor: f32,
}

impl QueryView {
    /// True when the prompt names shot sizes that the query's presets do
    /// not follow, because presets were given explicitly (they always win).
    /// Order does not matter: the same sizes in another order follow them.
    pub fn shot_words_overridden(&self) -> bool {
        let sizes: HashSet<ShotSize> = self.presets.iter().map(|p| p.size).collect();
        let words: HashSet<ShotSize> = self.parse.shots.iter().copied().collect();
        !words.is_empty() && sizes != words
    }
}

/// Switcher state.
#[derive(Debug, Clone, PartialEq)]
pub struct SwitcherView {
    /// The shot on air.
    pub program: Option<ShotId>,
    /// The staged shot; during a transition, the shot it brings in.
    pub preview: Option<ShotId>,
    /// Selected transition.
    pub transition: Transition,
    /// A transition is running.
    pub in_transition: bool,
    /// The T-bar holds the running transition, so Cut and Cut now are
    /// refused until the lever finishes or abandons it.
    pub tbar_held: bool,
    /// Overlay shot and its opacity while mixing.
    pub overlay: Option<(ShotId, f64)>,
    /// Opacity of black over the program.
    pub dip: f64,
    /// A shot staged during the running transition, which lands on preview
    /// when it ends, and whether a take of it is queued.
    pub queued: Option<Queued>,
    /// Queued takes dropped because their shot was no longer available
    /// when the transition before them ended.
    pub dropped_takes: u64,
    /// Why the newest of them was dropped.
    pub last_dropped: Option<SwitchError>,
    /// Settle-before-take: the rule in force, the operator's take waiting
    /// for preview to settle, the one that just fired by itself, and the
    /// waiting takes dropped ([`crate::settle`]).
    pub settle: crate::settle::SettleGate,
}

/// Auto-director state.
#[derive(Debug, Clone, PartialEq)]
pub struct DirectorView {
    /// Autonomy mode.
    pub mode: DirectorMode,
    /// Content profile.
    pub profile: ContentProfile,
    /// Current suggestion.
    pub suggestion: Option<ShotId>,
    /// Why, as data.
    pub reason: Reason,
    /// Why, as text for the operator.
    pub reason_text: String,
    /// Takes the director requested so far.
    pub takes: u64,
    /// What the operator's own switching does in Auto mode.
    pub takeover: Takeover,
    /// How long each manual action holds auto-takes with
    /// [`Takeover::Pause`].
    pub pause: Duration,
    /// Time left of a pause of auto-takes the operator's switching started;
    /// `None` when not paused (always outside Auto mode).
    pub paused: Option<Duration>,
    /// How long a skipped shot stays out of the suggestions.
    pub skip: Duration,
    /// The shots skipped and still left out, each with the time left of
    /// its window.
    pub skipped: Vec<(ShotId, Duration)>,
    /// The shot the operator staged, which holds preview against the
    /// director's suggestions until it is taken or released
    /// ([`crate::core`]'s directing rules).
    pub preview_held: Option<ShotId>,
    /// Suggestions the director did not stage because of that hold.
    pub held_back: u64,
    /// The newest of them.
    pub last_held_back: Option<ShotId>,
}

/// How a source's newest discovery request ended, so the window can tell
/// a detector that works from one whose answers fail or come too late
/// (the feedback of the last applied pass stays, and would look current).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassOutcome {
    /// Its detections were applied.
    Applied,
    /// It was dropped as stale (superseded, or older than
    /// `discovery.max_result_age_s`).
    Stale,
    /// The detector returned an error.
    Failed,
    /// No answer came within `discovery.timeout_s`.
    TimedOut,
}

/// Discovery counters of one source, whether its detector is ready, how
/// long the source has gone without an applied result, and the limits its
/// passes are held to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiscoveryStats {
    /// The detector is still loading (a CoreML compile can take minutes):
    /// no requests are sent and no timeouts counted until it is ready.
    pub preparing: bool,
    /// Master-clock time of the tick on which the detector was first ready
    /// (its loader returned, or failed: then every pass errors); `None`
    /// while preparing and without a detector.
    pub ready_after: Option<Duration>,
    /// Requests sent to the worker.
    pub requests: u64,
    /// Results applied.
    pub applied: u64,
    /// Results dropped as stale.
    pub stale: u64,
    /// Detector errors.
    pub errors: u64,
    /// Requests abandoned after the timeout.
    pub timeouts: u64,
    /// Latency of the newest successful pass (applied or stale); a failed
    /// pass is not timed, since a refusal returns at once.
    pub last_latency: Option<Duration>,
    /// Newest detector error.
    pub last_error: Option<String>,
    /// How the newest request ended; `None` before the first did.
    pub last_outcome: Option<PassOutcome>,
    /// Master-clock time since which the source has wanted detection
    /// results and none was applied: the tick on which its passes became
    /// wanted (its detector ready and its first request ended, at least
    /// one prompt, the source delivering), or the later tick that applied
    /// the newest result. `None` while no passes are wanted. A start time
    /// rather than a count, so a reader that samples snapshots (the
    /// detector alarm, [`crate::alarms`]) sees how long detection has gone
    /// without a result without seeing every tick.
    pub waiting_since: Option<Duration>,
    /// The shortest time between two requests (`1 / discovery.rate_hz`),
    /// as configured; zero before the first tick and without a detector.
    pub interval: Duration,
    /// The oldest a result's frame may be for the result to be applied
    /// (`discovery.max_result_age_s`), as configured: a pass that takes
    /// longer than this has its result dropped as stale. Zero before the
    /// first tick and without a detector.
    pub max_result_age: Duration,
}

/// One source's health.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceView {
    /// Stable id.
    pub id: SourceId,
    /// Operator-facing name.
    pub name: String,
    /// Health reported by the source: `Offline` or `Reconnecting` while a
    /// source that lost its input (or was missing at start) is retried.
    pub state: SourceState,
    /// Why the source is not delivering, when an error is the reason (what
    /// keeps it offline, or what stopped it); `None` while it delivers.
    pub error: Option<String>,
    /// Picture width.
    pub width: u32,
    /// Picture height.
    pub height: u32,
    /// Nominal frame rate.
    pub nominal_fps: f64,
    /// New frames per second seen by the engine over the last second.
    pub fps: f64,
    /// Master-clock time since the newest new frame.
    pub frame_age: Option<Duration>,
    /// New frames seen.
    pub frames: u64,
    /// Frames produced but never shown: a newer one replaced them in the
    /// mailbox before the engine looked (the engine fell behind), or, for a
    /// source with a presentation buffer, the buffer passed over them
    /// (counted on their own in [`PresentationStats::skipped`]).
    pub missed: u64,
    /// How the source's presentation buffer has presented it, for a source
    /// the engine aligns to the ticks by PTS (every source but the phase
    /// reference; see [`crate::presentation`]): new frames, repeats,
    /// passed-over frames, and whether it is stale. `None` for the phase
    /// reference, which is shown as it arrives, and in a core driven
    /// without the runtime.
    pub presentation: Option<PresentationStats>,
    /// The source has fresh frames and its shots can go on air.
    pub available: bool,
    /// Live subjects.
    pub subjects: usize,
    /// The source has a detector.
    pub discovery_enabled: bool,
    /// Discovery counters.
    pub discovery: DiscoveryStats,
    /// Tracking and identity counters.
    pub vision: VisionStats,
}

/// Lifecycle of the program output.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum OutputState {
    /// Not started.
    #[default]
    Idle,
    /// ffmpeg is being started.
    Starting,
    /// Encoding.
    Running,
    /// Finishing (flushing the recording).
    Stopping,
    /// Finished; the stats are final. If the session was encoding when it
    /// was stopped, the recording it was writing is whole, as read from
    /// its file, unless no frame was written or
    /// [`OutputView::recording_failed`] says that it had stopped.
    Finished,
    /// Failed to start or exited with an error. While
    /// [`OutputView::restart`] is set the engine starts it again by
    /// itself.
    Failed(String),
}

/// The automatic restart of an output that stopped by itself in the
/// middle of a show (see [`crate::output::restart`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputRestart {
    /// Which restart this is since the output last ran well: 1 for the
    /// first.
    pub attempt: u32,
    /// Why the output stopped last: what ffmpeg wrote as it ended or how
    /// it ended (see `output::ended`), or why the last restart could not
    /// start. The stream key is redacted.
    pub error: String,
    /// Engine time until the encoder is started again; `None` once that
    /// start is under way and while the restarted encoder runs.
    pub retry_in: Option<Duration>,
}

/// Whether the machine is held awake for the output session (macOS
/// `caffeinate`, see [`ac_output::keep_awake`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum KeepAwakeState {
    /// No session is live, so nothing is held.
    #[default]
    Idle,
    /// `caffeinate` runs, with this process id.
    Held(u32),
    /// The engine's own hold is turned off ([`ac_output::Caffeinate::Off`])
    /// because its caller holds the machine awake, as a headless run does
    /// for the whole run.
    HeldByCaller,
    /// The session is live but not held awake, and why: another platform,
    /// or `caffeinate` could not start or did not last. Where there is a
    /// `caffeinate`, the hold is taken again while the session is live, so
    /// this then turns back to [`KeepAwakeState::Held`].
    NotHeld(String),
}

/// Program output state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputView {
    /// Lifecycle.
    pub state: OutputState,
    /// RTMP URL with the stream key redacted.
    pub rtmp_url: Option<String>,
    /// The recording: the path asked for while the session starts, and
    /// from then on the file really recorded to, which is a numbered
    /// sibling (`show-2.mp4`) when the name asked for existed already;
    /// `None` again once that file proved empty and was removed.
    pub record_path: Option<PathBuf>,
    /// Why the recording stopped while the stream goes on, in the
    /// operator's words ("the disk is full"): ffmpeg gave the file up, so
    /// [`Self::record_path`] holds only what was recorded until then, or
    /// the output was started again without it (and names no file). It
    /// can come as late as the finish, when the recording's end cannot be
    /// written; the session is then `Failed`, with this reason in its own
    /// (an ffmpeg that fails there without a word leaves this `None`).
    /// `None` while the recording is written and for a session that does
    /// not record; kept after the session ends, until the next start.
    pub recording_failed: Option<String>,
    /// What the operator should know of a session that is `Finished`,
    /// in whole sentences: that the recording is complete, read from its
    /// file, although ffmpeg exited badly or did not exit in time and was
    /// killed; or that the recording had stopped, or nothing was recorded.
    /// `None` after a finish that needs no words and for a session that
    /// failed, whose state carries the reason; kept until the next
    /// start. A stream key in what ffmpeg wrote is redacted.
    pub finish_note: Option<String>,
    /// The files the show's recording is in so far, oldest first, each
    /// with how it ended: more than one when the output stopped by
    /// itself and was started again. Kept after the show; what begins
    /// a new list is said in [`crate::output::parts`].
    pub recordings: Arc<[RecordingPart]>,
    /// The automatic restart under way: set when an output that had been
    /// running stops by itself, while the engine waits to start it again
    /// (`state` is `Failed`), starts it (`Starting`) and until the
    /// restarted encoder has run for
    /// [`RECOVERED_AFTER`](crate::output::restart::RECOVERED_AFTER)
    /// (`Running`). `None` otherwise: also for a start that fails at once,
    /// which is not retried, after the operator's Stop, which cancels a
    /// restart that waits or is being started, and in the last snapshot
    /// of an engine whose thread died ([`EngineSnapshot::fatal`]), where
    /// nobody is left to restart it.
    pub restart: Option<OutputRestart>,
    /// Encoder statistics (final once finished).
    pub stats: Option<EncoderStats>,
    /// Program audio pacing, when the output carries audio.
    pub audio: Option<AudioPacerStats>,
    /// The format the live session's program audio is pushed in, the one
    /// its encoder was opened with; `None` while no session is live, and
    /// for a session without audio.
    pub audio_format: Option<AudioFormat>,
    /// Program loudness and peaks (EBU R 128) of the session, measured on
    /// the paced audio, when the output carries audio; final once the
    /// session has ended.
    pub loudness: Option<LoudnessReading>,
    /// Program frames handed to the encoder this session.
    pub frames_pushed: u64,
    /// Whether the program's sound is muted (spec M12): the encoder is
    /// given silence in its place until the operator takes the mute back.
    /// It is theirs, not a session's, so it holds across starts.
    pub muted: bool,
    /// The sound offset the studio sets (`output.audio_delay_ms`): how
    /// many milliseconds later than the picture a session's sound is put.
    /// It is the setting, also while no session runs and for a session
    /// without sound, which holds nothing back.
    pub audio_delay_ms: i32,
    /// Whether the studio names a program sound (`output.audio_source`),
    /// live session or not: without one there is nothing to mute or move.
    pub has_sound: bool,
    /// Whether the machine is held awake for the session.
    pub keep_awake: KeepAwakeState,
}

impl OutputView {
    /// True while the output's session is the operator's to lose: it is
    /// starting or running, or it stopped by itself and the engine is
    /// about to start it again ([`Self::restart_pending`]). A finishing
    /// output (`Stopping`) is already ending. This says nothing of the
    /// engine: in the last snapshot of one that has stopped, nothing is
    /// live whatever the state reads ([`EngineSnapshot::running`]).
    pub fn live(&self) -> bool {
        matches!(self.state, OutputState::Starting | OutputState::Running) || self.restart_pending()
    }

    /// True while the output is down but not over: the encoder died in
    /// the middle of a show and the engine waits to start it again. The
    /// session is still the operator's, so nothing may treat the output
    /// as idle.
    pub fn restart_pending(&self) -> bool {
        matches!(self.state, OutputState::Failed(_)) && self.restart.is_some()
    }
}

/// Master-clock timing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TimingView {
    /// Processing time per tick.
    pub tick: TickTimer,
    /// Tick interval in milliseconds.
    pub budget_ms: f64,
    /// Ticks that started more than half a period late.
    pub late_ticks: u64,
    /// Ticks skipped after falling far behind.
    pub skipped_ticks: u64,
}

/// Everything the engine publishes once per tick; see the module docs.
#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    /// Ticks run so far.
    pub tick: u64,
    /// Master-clock media time of the tick.
    pub media_time: Duration,
    /// False in the final snapshot published after shutdown, or after the
    /// engine thread died.
    pub running: bool,
    /// Why the engine stopped, when it did not stop on request: the engine
    /// thread panicked (the message says where). Sources were stopped and
    /// the encoder finished on the way out, but nothing is on air, and
    /// nothing will be: the snapshot that carries this is the last, so its
    /// output announces no restart ([`OutputView::restart`] is `None`) and
    /// holds nothing awake.
    pub fatal: Option<String>,
    /// Shots in display order.
    pub shots: Vec<ShotView>,
    /// Subjects of every source.
    pub subjects: Vec<SubjectView>,
    /// Prompt queries.
    pub queries: Vec<QueryView>,
    /// Switcher.
    pub switcher: SwitcherView,
    /// Auto-director.
    pub director: DirectorView,
    /// Sources.
    pub sources: Vec<SourceView>,
    /// Audio inputs, in config order. The runtime fills it in each tick
    /// (the core, which has no audio inputs, leaves it empty).
    pub audio_inputs: Vec<crate::program_audio::AudioInputView>,
    /// Program output.
    pub output: OutputView,
    /// Master-clock timing.
    pub timing: TimingView,
    /// Program picture at monitor size.
    pub program_monitor: Option<VideoFrame>,
    /// Preview picture at monitor size.
    pub preview_monitor: Option<VideoFrame>,
    /// Shots that should have been visible on program but were drawn black.
    pub render_issues: Vec<String>,
    /// Master-clock time of the first of the consecutive program frames,
    /// ending with this tick's, that looked black (nearly every pixel dark,
    /// whatever drew it: no shot, a full dip, a source sending black);
    /// `None` when this tick's frame showed a picture. A start time rather
    /// than a flag, so a reader that samples snapshots (the program-black
    /// alarm, [`crate::alarms`]) sees how long the program has been black
    /// without seeing every tick.
    pub program_black_since: Option<Duration>,
    /// Times the program shot changed.
    pub program_changes: u64,
    /// One detector process serves every source, one pass at a time (the
    /// sidecar), so a source's request can wait behind another source's
    /// pass or a restart of that process.
    pub shared_detector: bool,
    /// The detector's passes also look at magnified tiles of a wide
    /// picture (OWLv2 with `detector.tiles` on, which the Settings switch
    /// "Look closer for small or far-away subjects" turns off), about
    /// three looks instead of one. The detector alarms read it: with it
    /// set, that switch is the first thing they tell the operator to try
    /// against a slow detector ([`crate::alarms`]).
    pub detector_tiles: bool,
    /// The detector sidecar's host, when the detector is one: what it is
    /// doing (with the reason it is down), its process, what its hello
    /// named, and its counters since the engine started, restarts among
    /// them (`stats.restarts()`). The runtime fills it in each tick (the
    /// core leaves it `None`); in the final snapshot the host is stopped
    /// and the counters are final.
    pub sidecar: Option<ac_sidecar::HostStatus>,
}

impl EngineSnapshot {
    /// The shot with `id`.
    pub fn shot(&self, id: &ShotId) -> Option<&ShotView> {
        self.shots.iter().find(|s| &s.id == id)
    }

    /// The source with `id`.
    pub fn source(&self, id: &SourceId) -> Option<&SourceView> {
        self.sources.iter().find(|s| &s.id == id)
    }

    /// Shots framing a subject (not wides).
    pub fn subject_shots(&self) -> impl Iterator<Item = &ShotView> {
        self.shots
            .iter()
            .filter(|s| s.kind == CandidateKind::Subject)
    }
}
