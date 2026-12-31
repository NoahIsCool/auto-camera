//! The program output session, driven from the engine thread.
//!
//! [`OutputController`] owns at most one [`ProgramEncoder`]. Pushing frames
//! and audio never blocks (the encoder queues are bounded and drop), but
//! starting an encoder (it probes `ffmpeg -encoders`) and finishing one (it
//! waits for ffmpeg to flush, up to a timeout) can take seconds, which would
//! stall the master clock. Both therefore run on short-lived helper threads
//! that hand the result back over a channel; [`OutputController::poll`]
//! collects it on the next tick. The state machine is:
//!
//! ```text
//! Idle/Finished/Failed --start--> Starting --ok--> Running --stop--> Stopping --> Finished
//!                                    |  \--error--> Failed     \--ffmpeg died--> Failed
//!                                    \--stop--> Stopping --> Finished (once the start reports)
//!
//! Failed, after running a while or in a recovery --wait--> Starting (a restart; see `restart`)
//!                                                 \--stop--> Finished
//! ```
//!
//! `Stopping --> Finished` is the usual end of a stop. What the finish
//! reports decides it (`ending`), and above all how the recording ended,
//! which the encoder reads from the file: a session whose recording lost
//! its end or cannot be read is `Failed` although ffmpeg exited well, and
//! one whose ffmpeg exited badly or had to be killed is `Finished` all
//! the same when its recording is whole, with a note for the operator
//! ([`OutputView::finish_note`](crate::snapshot::OutputView::finish_note)).
//!
//! The operator's Stop wins over whatever is under way. A session they
//! stop while it starts, by their own Start or by a restart, is `Stopping`
//! until its start reports and `Finished` then, whatever the start came
//! to: an encoder that is up is finished at once, and a start that failed
//! has failed nobody, since they had ended the session already. It is not
//! `Failed`, raises no alarm and is never started again.
//!
//! An encoder that stops by itself in the middle of a show is started
//! again, with a backoff, for as long as the operator wants the output
//! (`restart`): the session is `Failed` while the restart waits, and the
//! view carries the attempt and the reason beside it
//! ([`OutputView::restart`](crate::snapshot::OutputView::restart)). A
//! dead ffmpeg is acted on once its log has been read to its end, so
//! that the reason shown is what it wrote as it ended (`ended`).
//!
//! The show's recording is then in a file that stops short, and after a
//! restart in several. The controller keeps the list of the show's
//! recording files with how each ended ([`parts`]), from the operator's
//! Start until their next one, and the view carries it
//! ([`OutputView::recordings`](crate::snapshot::OutputView::recordings)).
//!
//! [`OutputController::shutdown`] has a running encoder finished and waits
//! for every helper thread, so no ffmpeg process or thread outlives the
//! engine; only a helper that is stuck beyond the shutdown's limit
//! ([`SHUTDOWN_LIMIT`]) is left behind, so that quitting cannot hang
//! (`finish`). The engine shuts the output down before every other part,
//! so that this time is the recording's whatever else hangs
//! ([`crate::runtime`]).
//!
//! Each start opens a new *session*, numbered, and every helper result
//! carries the number of the session it belongs to. A result for an older
//! session (the finish of an ffmpeg that died, arriving after the operator
//! already started again) only updates the "last session" statistics and
//! closes that session's file in the list of the show's recordings, if
//! the show is still the same; it never changes the state of the current
//! session, so a stale `Finished` cannot make a starting or running
//! session look finished.
//!
//! The encoder gets exactly one frame per master-clock tick. Ticks the
//! engine skipped after falling far behind are owed to it as repeated
//! frames ([`ProgramEncoder::repeat_frames`]) and counted in the frame
//! count, so the encoded timeline stays on the master clock. Program audio,
//! when configured, is paced against that frame count by an [`AudioPacer`].
//!
//! A recording path is taken as the operator wrote it: a leading `~` is
//! the home folder ([`paths`]), expanded when the start is accepted. A
//! recording never overwrites a file and an existing one never stops a
//! start: the encoder takes the next free name beside it (`show-2.mp4`;
//! see [`ac_output::record_path`]) and makes the folder if it is missing,
//! on the helper thread, so the engine thread never asks the file system.
//! The view names the path asked for (expanded) while the session starts
//! and the file really recorded to from then on.
//!
//! A session that records and streams can lose its recording and go on:
//! ffmpeg gives the file up when a write fails (the disk is full, the drive
//! is gone) and keeps streaming. The poll reads that from the encoder and
//! keeps the reason for the view
//! ([`OutputView::recording_failed`](crate::snapshot::OutputView::recording_failed)),
//! from which the alarms tell the operator.
//!
//! While a session is live (from its start until it is finished or failed)
//! the controller also holds the machine awake (macOS `caffeinate`), when
//! the engine asked it to ([`OutputController::with_keep_awake`]); the hold
//! is released after the encoder has finished, a hold that is lost on the
//! way is taken again, and none of it ever affects the output.
//!
//! The controller's methods are split by their part in a session: the state
//! machine above (start, stop, poll) here, starting a stopped encoder
//! again in `restart`, noticing that it stopped and saying why in
//! `ended`, pushing the program and reading the view in `tick`,
//! finishing encoders (in the background, at shutdown and on drop) in
//! `finish`, reading how a stopped session ended in `ending`, and the
//! keep-awake hold in `awake`.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use ac_output::{
    AudioFormat, AwakeMode, Caffeinate, EncoderStats, OutputError, ProgramEncoder, RecordingEnd,
};

use crate::audio::AudioPacer;
use crate::command::{CommandError, CommandReply};
use crate::config::OutputSettings;
use crate::snapshot::OutputState;

mod awake;
pub mod delay;
mod ended;
mod ending;
mod finish;
pub mod mute;
pub mod parts;
pub mod paths;
pub mod restart;
pub mod sound;
mod tick;

use awake::SessionAwake;
use delay::{Offset, PictureDelay};
use ending::Ending;
pub use finish::SHUTDOWN_LIMIT;
use parts::{EndedBy, Parts};
use restart::{Recovery, Wanted};
use sound::SoundPath;

/// Audio may lag video by this much before silence is inserted.
pub(crate) const AUDIO_SLACK: Duration = Duration::from_millis(100);
/// Audio may lead video by this much before the oldest blocks are dropped.
pub(crate) const AUDIO_MAX_LEAD: Duration = Duration::from_millis(100);

/// A result handed back by a helper thread.
enum Event {
    /// `ProgramEncoder::start` returned.
    Started {
        /// The session it was started for.
        session: u64,
        /// The start result.
        result: Result<ProgramEncoder, OutputError>,
        /// Why a restart left the recording out and only streams
        /// ([`restart::start_again`]); `None` for a start as asked.
        recording_lost: Option<String>,
    },
    /// `ProgramEncoder::finish` returned; an earlier failure of the session
    /// is kept.
    Finished {
        /// The session it belonged to.
        session: u64,
        /// The finish result.
        result: Result<EncoderStats, OutputError>,
        /// Stats read just before finishing (boxed: the enum stays small).
        before: Box<EncoderStats>,
    },
}

/// The program output session; see the module docs.
pub struct OutputController {
    /// Encoder and default destinations.
    settings: OutputSettings,
    /// The home folder a leading `~` in a recording path stands for
    /// ([`paths`]); `None` when it is not known.
    home: Option<PathBuf>,
    /// Lifecycle of the current session.
    state: OutputState,
    /// Number of the current session (0 before the first start).
    session: u64,
    /// The running encoder.
    encoder: Option<ProgramEncoder>,
    /// Program audio pacing for the running session.
    pacer: Option<AudioPacer>,
    /// How far behind its due time the latest tick took its audio: what a
    /// session that begins on the next tick starts short by
    /// ([`AudioPacer::starts_short_by`]).
    taken_late: Duration,
    /// The session's sound offset where it holds the pictures back
    /// ([`delay`]), from the encoder's start.
    picture: PictureDelay,
    /// What the planned sound goes through on its way to the encoder
    /// ([`sound`]): the operator's mute, which outlasts sessions, and the
    /// session's sound offset where it holds the sound back.
    sound: SoundPath,
    /// The format of the session's program audio, if it has any.
    audio: Option<AudioFormat>,
    /// Program loudness and peaks of the session, fed what the encoder
    /// is given: the paced sound as the mute and the sound offset leave it
    /// (kept after the session ends, so its readings stay final).
    meter: Option<ac_audio::LoudnessMeter>,
    /// Frames handed to the encoder this session.
    frames_pushed: u64,
    /// Destinations of the current session.
    rtmp_url: Option<String>,
    /// Recording path of the current session.
    record_path: Option<PathBuf>,
    /// Why the session's recording stopped while it streams on: ffmpeg
    /// gave it up ([`ProgramEncoder::recording_failure`]), or a restart
    /// could not make it again. Kept until the next start.
    recording_failed: Option<String>,
    /// What the operator is told with a session that finished (`ending`):
    /// its ffmpeg exited badly or had to be killed over a whole recording,
    /// or its recording had stopped before. Kept until the next start.
    finish_note: Option<String>,
    /// The files the show's recording is in, and how each ended
    /// ([`parts`]). Kept until the operator's next Start.
    parts: Parts,
    /// Stats of the newest finished (or failed) session.
    last_stats: Option<EncoderStats>,
    /// Stop as soon as the starting encoder is up.
    stop_after_start: bool,
    /// The operator's Stop came while the session was starting. They
    /// ended it, so a start that then fails is not the session's failure:
    /// the session is `Finished` (see [`OutputController::stop`]).
    start_cancelled: bool,
    /// Engine ticks so far: one per poll, plus those the engine skipped.
    /// The clock of the restart waits (see `restart`).
    ticks: u64,
    /// The tick at which the current encoder was up.
    running_since: u64,
    /// Polls that have found the running encoder's ffmpeg dead while
    /// its last words were waited for (`ended`).
    dead_polls: u64,
    /// What the operator asked for, from their Start until their Stop.
    wanted: Option<Wanted>,
    /// The restarts under way since the output last ran well.
    recovery: Option<Recovery>,
    /// Helper results.
    events: Receiver<Event>,
    /// Sender cloned into helpers.
    sender: Sender<Event>,
    /// Helper threads to join.
    helpers: Vec<JoinHandle<()>>,
    /// The keep-awake hold of the live session.
    awake: SessionAwake,
}

impl std::fmt::Debug for OutputController {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputController")
            .field("state", &self.state)
            .field("frames_pushed", &self.frames_pushed)
            .finish_non_exhaustive()
    }
}

impl OutputController {
    /// An idle controller that leaves keeping the machine awake to its
    /// caller (see [`OutputController::with_keep_awake`]). A leading `~`
    /// in a recording path is the home folder of this process's
    /// environment (see [`OutputController::with_home`]).
    pub fn new(settings: OutputSettings) -> Self {
        let (sender, events) = channel();
        let awake = SessionAwake::new(Caffeinate::Off, AwakeMode::System, settings.fps);
        Self {
            settings,
            home: paths::home_from_env(),
            state: OutputState::Idle,
            session: 0,
            encoder: None,
            pacer: None,
            taken_late: Duration::ZERO,
            picture: PictureDelay::new(0),
            sound: SoundPath::default(),
            audio: None,
            meter: None,
            frames_pushed: 0,
            rtmp_url: None,
            record_path: None,
            recording_failed: None,
            finish_note: None,
            parts: Parts::default(),
            last_stats: None,
            stop_after_start: false,
            start_cancelled: false,
            ticks: 0,
            running_since: 0,
            dead_polls: 0,
            wanted: None,
            recovery: None,
            events,
            sender,
            helpers: Vec::new(),
            awake,
        }
    }

    /// The same controller with `home` as the folder a leading `~` in a
    /// recording path stands for, instead of the environment's (`None`:
    /// no home folder is known, and such a path is refused).
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// The lifecycle state.
    pub fn state(&self) -> &OutputState {
        &self.state
    }

    /// Mutes or unmutes the program's sound ([`sound`]). While an encoder
    /// takes sound a mute is heard at once, behind a short fade, whatever
    /// the sound offset holds back; otherwise it is reached at once, so an
    /// output that is started muted is silent from its first sample.
    pub fn set_muted(&mut self, muted: bool) {
        let flowing = self.encoder.is_some() && self.pacer.is_some();
        self.sound.set_muted(muted, flowing);
    }

    /// Starts a session to the given destinations (defaulting to the
    /// config's), with program audio in `audio` format if any.
    pub fn start(
        &mut self,
        rtmp_url: Option<String>,
        record_path: Option<PathBuf>,
        audio: Option<AudioFormat>,
    ) -> Result<CommandReply, CommandError> {
        match self.state {
            OutputState::Starting => return Err(CommandError::OutputBusy("starting")),
            OutputState::Running => return Err(CommandError::OutputBusy("running")),
            OutputState::Stopping => return Err(CommandError::OutputBusy("stopping")),
            _ => {}
        }
        let rtmp_url = rtmp_url
            .or_else(|| self.settings.rtmp_url.clone())
            .filter(|u| !u.trim().is_empty());
        let record_path = record_path
            .or_else(|| self.settings.record_path.clone())
            .filter(|p| !p.as_os_str().is_empty());
        if rtmp_url.is_none() && record_path.is_none() {
            return Err(CommandError::Output(
                "no destination: give an RTMP URL or a recording path".into(),
            ));
        }
        let record_path = record_path
            .map(|p| paths::expand_home(&p, self.home.as_deref()))
            .transpose()
            .map_err(CommandError::Output)?;
        let wanted = Wanted {
            rtmp_url,
            record_path,
            audio,
        };
        self.config_for(&wanted)
            .validate()
            .map_err(|e| CommandError::Output(e.to_string()))?;
        self.launch(&wanted, false).map_err(CommandError::Output)?;
        // The operator's Start begins a show, and its list of files.
        self.parts.clear();
        // A restart that waited is replaced by this start.
        self.wanted = Some(wanted);
        self.recovery = None;
        self.awake.hold(self.ticks);
        Ok(CommandReply::OutputStarting)
    }

    /// The encoder's configuration for `wanted`.
    fn config_for(&self, wanted: &Wanted) -> ac_output::OutputConfig {
        self.settings.to_output_config(
            wanted.rtmp_url.clone(),
            wanted.record_path.clone(),
            wanted.audio,
        )
    }

    /// What the sound offset (`output.audio_delay_ms`) holds back in a
    /// session with program audio in `audio` format: nothing in a session
    /// without sound, which has nothing to be out of step with.
    fn offset_for(&self, audio: Option<AudioFormat>) -> Offset {
        audio.map_or_else(Offset::default, |a| {
            Offset::of(
                self.settings.audio_delay_ms,
                self.settings.fps,
                a.sample_rate,
            )
        })
    }

    /// Opens a new session for `wanted` and starts its encoder on a helper
    /// thread: the operator's own start, or (`again`) a restart, which
    /// keeps the program meter and may go on without a recording that can
    /// no longer be made ([`restart::start_again`]). Fails, changing
    /// nothing, when the helper thread cannot be spawned.
    fn launch(&mut self, wanted: &Wanted, again: bool) -> Result<(), String> {
        let config = self.config_for(wanted);
        let tx = self.sender.clone();
        let session = self.session + 1;
        let helper = std::thread::Builder::new()
            .name("ac-output-start".into())
            .spawn(move || {
                let (result, recording_lost) = if again {
                    restart::start_again(config)
                } else {
                    (ProgramEncoder::start(config), None)
                };
                let _ = tx.send(Event::Started {
                    session,
                    result,
                    recording_lost,
                });
            })
            .map_err(|e| e.to_string())?;
        self.helpers.push(helper);
        self.session = session;
        self.state = OutputState::Starting;
        self.audio = wanted.audio;
        self.pacer = wanted.audio.map(|a| {
            AudioPacer::new(
                a.sample_rate,
                a.channels,
                self.settings.fps,
                AUDIO_SLACK,
                AUDIO_MAX_LEAD,
            )
        });
        // Every encoder counts from zero, so every one gets the lead-in,
        // and starts as muted as it was asked to be, with no fade.
        let offset = self.offset_for(wanted.audio);
        self.picture = PictureDelay::new(offset.frames);
        self.sound
            .start(offset.samples, wanted.audio.map(|a| a.sample_rate));
        if !again {
            // The format passed `validate` (8 to 192 kHz, 1 to 8
            // channels), which is within what the meter takes.
            self.meter = wanted
                .audio
                .and_then(|a| ac_audio::LoudnessMeter::new(a.sample_rate, a.channels).ok());
        }
        self.rtmp_url = wanted.rtmp_url.clone();
        self.record_path = wanted.record_path.clone();
        self.recording_failed = None;
        self.finish_note = None;
        self.frames_pushed = 0;
        self.stop_after_start = false;
        self.start_cancelled = false;
        self.dead_polls = 0;
        Ok(())
    }

    /// The operator's Stop: ends the session, whatever is under way, and
    /// nothing is started again after it. A running encoder is finished.
    /// A session that is still starting (their own start or a restart)
    /// ends when its start reports: an encoder that came up is finished
    /// at once, and a start that failed is not a failure any more, so
    /// the session is `Finished` either way. A restart that waits is
    /// cancelled, and the output is `Finished` at once.
    pub fn stop(&mut self) -> Result<CommandReply, CommandError> {
        match self.state {
            OutputState::Running => {
                self.state = OutputState::Stopping;
                self.finish_in_background();
            }
            OutputState::Starting => {
                self.stop_after_start = true;
                self.start_cancelled = true;
                self.state = OutputState::Stopping;
            }
            OutputState::Stopping => return Err(CommandError::OutputBusy("stopping")),
            OutputState::Failed(_) if self.restart_waits() => {
                self.state = OutputState::Finished;
            }
            _ => return Err(CommandError::OutputIdle),
        }
        self.cancel_restart();
        Ok(CommandReply::OutputStopping)
    }

    /// Once per engine tick: collects helper results, notices a dead
    /// ffmpeg, launches a restart that is due and looks after the
    /// keep-awake hold (released once the session is over).
    pub fn poll(&mut self) {
        self.ticks += 1;
        self.take_events();
        if let Some(enc) = &self.encoder
            && self.recording_failed.is_none()
        {
            self.recording_failed = enc.recording_failure();
        }
        self.watch_encoder();
        self.poll_restart();
        self.helpers.retain(|h| !h.is_finished());
        self.awake.check(self.live(), self.ticks);
    }

    /// Applies the results the helpers have sent so far: an encoder that
    /// started (or why it did not), and the end of one that was finished.
    fn take_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Started {
                    session, result, ..
                } if session != self.session => {
                    // Cannot happen (a start is refused until the previous
                    // one resolved), but an encoder nobody owns is never
                    // adopted: dropping it kills and reaps its ffmpeg.
                    drop(result);
                }
                Event::Started {
                    result: Ok(encoder),
                    recording_lost,
                    ..
                } => {
                    // The file really recorded to: the name asked for, or
                    // a numbered sibling when that one existed.
                    self.record_path = encoder.config().record_path.clone();
                    if let Some(path) = &self.record_path {
                        self.parts.begin(self.session, path);
                    }
                    self.recording_failed = recording_lost;
                    self.encoder = Some(encoder);
                    // The next audio pushed is the session's first, and
                    // the tick before took its own this late.
                    if let Some(pacer) = &mut self.pacer {
                        pacer.starts_short_by(self.taken_late);
                    }
                    self.running_since = self.ticks;
                    if self.stop_after_start {
                        self.state = OutputState::Stopping;
                        self.finish_in_background();
                    } else {
                        self.state = OutputState::Running;
                    }
                }
                // The operator stopped the session while it was starting:
                // there is no encoder to finish, and a start nobody wants
                // any more has failed nobody. Their Stop stands.
                Event::Started { result: Err(_), .. } if self.start_cancelled => {
                    self.state = OutputState::Finished;
                }
                Event::Started { result: Err(e), .. } => self.session_failed(&e.to_string()),
                Event::Finished {
                    session,
                    result,
                    before,
                } => {
                    let url = self.rtmp_url.as_deref();
                    let told = self.recording_failed.as_deref();
                    let (stats, ending) = ending::ending(result, *before, url, told);
                    // Only a session that is stopping waits for its
                    // finish: one that failed keeps its reason, and one
                    // the operator ended while its restart waited stays
                    // finished.
                    let stopping = session == self.session && self.state == OutputState::Stopping;
                    let by = if stopping {
                        EndedBy::Stop
                    } else {
                        EndedBy::Itself
                    };
                    self.parts.close(session, stats.recording_end.clone(), by);
                    if stopping {
                        self.stopped(&stats, ending);
                    }
                    self.last_stats = Some(stats);
                }
            }
        }
    }
}

impl OutputController {
    /// Ends the session that was stopping, as its finish came out
    /// (`ending`); `stats` are the finish's own. A recording ffmpeg gave
    /// up as it finished is kept for the view like one lost earlier.
    fn stopped(&mut self, stats: &EncoderStats, ending: Ending) {
        if self.recording_failed.is_none()
            && let Some(RecordingEnd::GivenUp(why)) = &stats.recording_end
        {
            self.recording_failed = Some(why.clone());
        }
        match ending {
            Ending::Clean => self.state = OutputState::Finished,
            Ending::Noted(note) => {
                self.finish_note = Some(note);
                self.state = OutputState::Finished;
            }
            Ending::Failed(why) => self.state = OutputState::Failed(why),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
