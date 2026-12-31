//! The engine thread: the master-clock loop around the
//! [`EngineCore`](crate::EngineCore).
//!
//! [`Runtime::run`] is the whole life of the thread. It polls the
//! [`TickSchedule`] and sleeps until the next tick is due, at most
//! [`WAIT_SLICE`] at a time. A tick applies the pending commands, feeds the
//! core the newest frame of every source and the discovery results that
//! arrived, hands the core's requests to the workers, pushes the program
//! frame and audio to the output (with how far behind its due time the
//! tick took the audio, which the output's pacer allows for; see
//! [`crate::audio`]), sends the tick's trace record (when the engine
//! traces; [`crate::trace`]) and the passes it applied (when it logs
//! detections; [`crate::detection_log`]) and publishes a snapshot. The
//! frame the tick read from the phase reference (the video source whose
//! audio is program audio, else the first source) goes to the
//! [`PhaseLock`], which delays the schedule when ticks collide with that
//! source's frames (see [`crate::schedule`]).
//!
//! Only the phase reference is fed its newest frame as it is, though: every
//! other source's newest frame is offered to its
//! [`PresentationBuffer`](crate::presentation::PresentationBuffer) whenever
//! the thread wakes, between ticks too, and the core is fed the frame that
//! buffer presents for the clock reading at which the tick was due
//! ([`TickSchedule::due`], read before the phase lock can move the
//! schedule), with the buffers' counts for the snapshot (see
//! [`crate::presentation`]).
//!
//! Commands are applied in order at tick start, and only on this thread:
//! `StartOutput`, `StopOutput` and `MuteProgram` go to the
//! [`OutputController`](crate::output::OutputController) and every other
//! command but `Shutdown` to the core, so no other thread touches either.
//! `Shutdown`, or every sender gone, ends the loop, and
//! [`Runtime::shutdown`] then stops the parts in the order the
//! [runtime docs](super) give. A thread that panics instead publishes its
//! last snapshot through [`publish_fatal`], called from the spawn closure
//! in [`Engine::start_with`](super::Engine::start_with).
//!
//! That last snapshot is read for as long as the window stays open, and
//! nothing will ever act on it: the thread is gone, and with it the output
//! controller. So it must describe an engine that has stopped and promise
//! nothing. It is the newest snapshot with `running` false and the reason,
//! the output no longer live, no restart of the output announced, no
//! recording file still said to be written or checked and the machine no
//! longer held awake; what else it carries (shots, sources, statistics)
//! is the last tick's record, as in the final snapshot of an engine that
//! was shut down.

use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use super::{EngineReport, Runtime};
use crate::command::{CommandReply, EngineCommand};
use crate::core::SourceFeed;
use crate::discovery::{DiscoveryResult, DiscoveryWorker};
use crate::mailbox::Latest;
use crate::output::parts::abandoned;
use crate::presentation::stats_by_source;
use crate::schedule::{PhaseLock, TickDecision, TickSchedule};
use crate::snapshot::{EngineSnapshot, KeepAwakeState, OutputState, TimingView};

/// Longest single wait of the engine thread between ticks.
const WAIT_SLICE: Duration = Duration::from_millis(10);

/// The text of a panic payload.
pub(super) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

/// Publishes the last snapshot of an engine thread that panicked: the newest
/// one, marked stopped, with the reason, and with nothing in it that the
/// dead engine would still have to do (see the module docs):
///
/// * an output that was live is `Failed`, since the encoder ended with the
///   thread;
/// * no restart is announced ([`OutputView::restart`](crate::OutputView)
///   is cleared), because nobody is left to start the output again: an
///   output that waited for its restart stays `Failed` with the reason it
///   stopped, for good;
/// * the machine is not held awake ([`KeepAwakeState::Idle`]): the output
///   controller released its hold when it was dropped, and a hold that was
///   lost will not be taken again;
/// * no file of the recording reads as being written or checked: what the
///   controller learned of them as it was dropped went with it, so each
///   stops where the output stopped and could not be checked
///   ([`abandoned`]). The log gets its line for each from this snapshot.
pub(super) fn publish_fatal(snapshots: &Latest<Arc<EngineSnapshot>>, message: &str) {
    let Some(last) = snapshots.get() else {
        return;
    };
    let mut snap = (*last).clone();
    snap.running = false;
    snap.fatal = Some(format!("the engine thread panicked: {message}"));
    if matches!(
        snap.output.state,
        OutputState::Starting | OutputState::Running | OutputState::Stopping
    ) {
        snap.output.state = OutputState::Failed("the engine stopped".into());
    }
    snap.output.restart = None;
    snap.output.keep_awake = KeepAwakeState::Idle;
    snap.output.recordings = abandoned(&snap.output.recordings);
    snapshots.publish(Arc::new(snap));
}

impl Runtime {
    /// The engine thread's main loop.
    pub(super) fn run(mut self) -> EngineReport {
        let mut schedule = TickSchedule::new(self.clock.now(), self.period, self.max_lag);
        let mut phase = PhaseLock::new(self.period);
        loop {
            let (index, media_time, late, skipped) = match schedule.poll(self.clock.now()) {
                TickDecision::Wait(d) => {
                    self.collect_frames();
                    self.clock.sleep(d.min(WAIT_SLICE));
                    continue;
                }
                TickDecision::Tick {
                    index,
                    media_time,
                    late,
                    skipped,
                    ..
                } => (index, media_time, late, skipped),
            };
            // Before the phase lock can delay the schedule below.
            let due = schedule.due(index);
            let started = Instant::now();
            if self.apply_commands() {
                break;
            }
            if let Some(by) = self.tick(media_time, due, skipped, &mut phase) {
                schedule.delay(by);
            }
            self.timer.record(started.elapsed());
            self.late += u64::from(late);
            self.skipped += skipped;
            self.send_trace(late, skipped);
            self.publish(true);
        }
        self.shutdown()
    }

    /// Applies pending commands; true when the engine must stop.
    fn apply_commands(&mut self) -> bool {
        loop {
            let envelope = match self.commands.try_recv() {
                Ok(e) => e,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => return true,
            };
            let stop = envelope.command == EngineCommand::Shutdown;
            let result = match &envelope.command {
                EngineCommand::Shutdown => Ok(CommandReply::Done),
                EngineCommand::StartOutput {
                    rtmp_url,
                    record_path,
                } => {
                    let audio = self.audio.format(&self.sources);
                    self.output
                        .start(rtmp_url.clone(), record_path.clone(), audio)
                }
                EngineCommand::StopOutput => self.output.stop(),
                EngineCommand::MuteProgram { muted } => {
                    self.output.set_muted(*muted);
                    Ok(CommandReply::Done)
                }
                other => self.core.apply(other),
            };
            if let Some(reply) = envelope.reply {
                let _ = reply.send(result);
            }
            if stop {
                return true;
            }
        }
    }

    /// Offers every source's newest frame to its presentation buffer, if
    /// it has one, stamped with the clock reading now.
    fn collect_frames(&mut self) {
        let now = self.clock.now();
        for (s, buffer) in self.sources.iter().zip(&mut self.presenters) {
            if let Some(buffer) = buffer
                && let Some(frame) = s.latest()
            {
                buffer.offer(frame, now);
            }
        }
    }

    /// One tick, due at clock reading `due`: feed the core, dispatch
    /// discovery, push the program (owing the encoder a repeat for each of
    /// the `skipped` ticks before, and telling the pacer how far behind
    /// `due` the audio was taken). Returns the schedule delay requested
    /// by the phase lock for this tick's reference frame, if any.
    fn tick(
        &mut self,
        media_time: Duration,
        due: Duration,
        skipped: u64,
        phase: &mut PhaseLock,
    ) -> Option<Duration> {
        self.output.poll();
        self.collect_frames();
        let results: Vec<DiscoveryResult> = self.results.try_iter().collect();
        let reference = self.audio.phase_reference();
        let mut shift = None;
        let feeds: Vec<SourceFeed> = self
            .sources
            .iter()
            .zip(&mut self.workers)
            .zip(&mut self.presenters)
            .enumerate()
            .map(|(i, ((s, w), p))| {
                let state = s.state();
                let frame = match p {
                    Some(buffer) => buffer.present(due).into_frame(),
                    None => s.latest(),
                };
                if i == reference {
                    // Commands and source reads can stall after an on-time poll.
                    // Timestamp this read before collecting the remaining feeds.
                    let late_by = self.clock.now().saturating_sub(due);
                    shift = phase.observe_tick(
                        frame.as_ref().map(|f| (f.seq, f.pts)),
                        skipped,
                        late_by,
                    );
                }
                SourceFeed {
                    state,
                    frame,
                    detector_loading: w.as_mut().is_some_and(DiscoveryWorker::is_loading),
                    error: s.error(),
                    // Describes this frame's connection or a newer one.
                    info: Some(s.current_info()),
                }
            })
            .collect();
        self.core
            .note_presentation(stats_by_source(&self.presenters));
        let out = self.core.tick(media_time, &feeds, results);
        for (i, request) in out.requests {
            if let Some(Some(worker)) = self.workers.get(i) {
                worker.submit(request);
            }
        }
        for pass in out.applied {
            self.detections.send(pass);
        }
        // Read just before the audio is taken: a source on time has
        // delivered that much more than the tick's share (see
        // `crate::audio`).
        let behind = self.clock.now().saturating_sub(due);
        let program_audio = self.audio.take(&self.sources);
        self.output
            .push(&out.program, program_audio, behind, skipped);
        shift
    }

    /// Sends the trace record of the tick just run, with the clock's word
    /// on it: it started `late`, after `skipped` skipped ticks.
    fn send_trace(&mut self, late: bool, skipped: u64) {
        if !self.trace.is_on() {
            return;
        }
        let mut record = self.core.trace_record();
        record.late = late;
        record.skipped = skipped;
        self.trace.send(record);
    }

    /// Publishes the current snapshot and returns it.
    fn publish(&self, running: bool) -> Arc<EngineSnapshot> {
        let timing = TimingView {
            tick: self.timer,
            budget_ms: self.period.as_secs_f64() * 1e3,
            late_ticks: self.late,
            skipped_ticks: self.skipped,
        };
        let mut snapshot = self.core.snapshot(self.output.view(), timing, running);
        snapshot.sidecar = self.sidecar.as_ref().map(|s| s.status());
        snapshot.audio_inputs = self.audio.views(snapshot.output.audio_format);
        let snapshot = Arc::new(snapshot);
        self.snapshots.publish(snapshot.clone());
        snapshot
    }

    /// Stops the output, the sidecar, the workers and the sources, in that
    /// order, and publishes the final snapshot.
    ///
    /// How the output ended is published as soon as it has, in a
    /// snapshot that still says `running`: whoever gives this thread up
    /// while a later step hangs has it there, and so has the log.
    ///
    /// The output goes first, because its stop is the one whose time
    /// nothing else may take: finishing the encoder is what makes the
    /// recording a file that plays, it can take up to
    /// [`SHUTDOWN_LIMIT`](crate::output::SHUTDOWN_LIMIT), and whoever
    /// stops the engine waits for this thread for
    /// [`SHUTDOWN_TIMEOUT`](super::SHUTDOWN_TIMEOUT) only. Every stop after
    /// it can take seconds when its part hangs (each worker stuck in a
    /// detector pass is waited for on its own, one after the other), so
    /// any of them ahead of the output could use up the recording's time.
    ///
    /// The sidecar goes before the workers: stopping its service
    /// interrupts a pass or a load in progress, so the workers can be
    /// joined at once instead of after a request deadline. The stopped
    /// service is kept, so the final snapshot carries its final status.
    fn shutdown(mut self) -> EngineReport {
        // Before anything that can hang: the recording is finished, and
        // every reader is told how.
        let mut joined = self.output.shutdown();
        self.publish(true);
        if let Some(service) = &mut self.sidecar {
            // Ends the process (stdin closed, 2 s grace, kill, reap) and
            // joins the service thread.
            service.stop();
            joined += 1;
        }
        for w in self.workers.iter_mut().flatten() {
            joined += usize::from(w.stop());
        }
        for s in &mut self.sources {
            s.stop();
        }
        self.audio.stop();
        EngineReport {
            ticks: self.core.ticks(),
            threads_joined: joined,
            final_snapshot: self.publish(false),
        }
    }
}

#[cfg(test)]
mod tests;
