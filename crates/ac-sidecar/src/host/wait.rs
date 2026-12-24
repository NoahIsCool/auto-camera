//! The host's waits: for a hello, for the answer to a request, and for
//! events that arrived while no one waited.
//!
//! # Theory
//!
//! The pipe threads report on one bounded channel ([`Event`]s), and only
//! the host's owner reads it, inside these waits. Every wait has a
//! deadline (the startup deadline for a hello, the request's own for an
//! answer) and ends at once when the host is stopped. An event that has
//! no place in the current wait ends the process ([`SamHost::unexpected`]):
//! the stream can no longer be trusted. A reply that does not match the
//! request waited for is counted as stale and the wait goes on.
//!
//! The two deadlines end differently. A hello that does not come ends the
//! process: nothing can be asked of a model that never loaded. An answer
//! that does not come by its request's deadline fails that request only
//! and leaves the request *overdue* (the parent module's "A slow pass"):
//! the process may be slow, not stuck, and a restart costs far more than
//! a late answer. The late answer is taken in by [`SamHost::drain_idle`]
//! when the next request arrives; no wait is in progress meanwhile, as no
//! request is sent while one is overdue.
//!
//! # Invariants
//!
//! * A wait returns a result only for the request it waits for.
//! * Every path that ends a process goes through `SamHost::lost`,
//!   `SamHost::fail` or `SamHost::timed_out`, which reap it.
//! * The overdue request is cleared only by the answer that carries its
//!   id, or with the process.

use std::time::{Duration, Instant};

use super::{DetectReply, EXITING_GRACE, HOST_LINE, HostError, Overdue, SamHost, awaited};
use crate::child::{Event, Process};
use crate::protocol::{Detect, ErrorReply, Hello, Message};

/// The time a sidecar reports in milliseconds, as a duration (the longest
/// one for a value that is not a time).
fn reported(latency_ms: f64) -> Duration {
    Duration::try_from_secs_f64(latency_ms / 1000.0).unwrap_or(Duration::MAX)
}

/// The outcome of one wait.
enum Wait {
    /// An event arrived.
    Event(Event),
    /// The deadline passed.
    Timeout,
    /// The host was stopped.
    Stopped,
}

impl SamHost {
    /// Waits for the answer to `detect`, sent at `sent`, until `timeout`
    /// after that. When none came, the request fails and stays overdue
    /// with the process still working on it; a process that has then had
    /// [`HostConfig::hang_timeout`](super::HostConfig::hang_timeout) is
    /// ended instead (see the module docs).
    pub(super) fn await_result(
        &mut self,
        detect: &Detect,
        sent: Instant,
        timeout: Duration,
    ) -> Result<DetectReply, HostError> {
        let deadline = sent + timeout;
        let mut written = false;
        loop {
            let event = match self.next(deadline) {
                Wait::Event(event) => event,
                Wait::Stopped => return Err(HostError::Stopped),
                Wait::Timeout => {
                    self.stats.timeouts += 1;
                    let waited = sent.elapsed();
                    self.last_round_trip = Some(waited);
                    if waited >= self.config.hang_timeout {
                        return Err(self.timed_out(awaited(written), timeout));
                    }
                    self.overdue = Some(Overdue {
                        id: detect.id,
                        sent,
                        written,
                    });
                    let note = format!(
                        "request {} got no answer within {timeout:?}; the sidecar keeps working \
                         on it",
                        detect.id
                    );
                    tracing::warn!(pid = self.pid(), "sidecar slow: {note}");
                    self.logs.push(format!("{HOST_LINE} slow: {note}"));
                    return Err(HostError::Timeout {
                        what: awaited(written).into(),
                        after: timeout,
                    });
                }
            };
            match event {
                Event::Written(id) => written |= id == detect.id,
                Event::Message(Message::Result(r)) => {
                    let answers = r.id == detect.id
                        && r.source == detect.source
                        && r.seq == detect.seq
                        && r.pts_ns == detect.pts_ns;
                    if !answers {
                        self.stats.stale += 1;
                        continue;
                    }
                    let n = detect.phrases.len();
                    if let Some(bad) = r.detections.iter().find(|f| f.phrase as usize >= n) {
                        self.stats.protocol_errors += 1;
                        let reason = format!(
                            "protocol error: a detection names phrase {} of a request with {n}",
                            bad.phrase
                        );
                        return Err(self.lost(&reason, Duration::ZERO));
                    }
                    let detections = r
                        .detections
                        .into_iter()
                        .filter(|f| f.score >= detect.phrases[f.phrase as usize].threshold)
                        .collect();
                    let latency = reported(r.latency_ms);
                    let round_trip = sent.elapsed();
                    self.healthy();
                    self.stats.results += 1;
                    self.last_latency = Some(latency);
                    self.last_round_trip = Some(round_trip);
                    return Ok(DetectReply {
                        detections,
                        latency,
                        round_trip,
                        input_side: self.hello.as_ref().map(|h| h.input_side),
                    });
                }
                Event::Message(Message::Error(ErrorReply {
                    id: Some(id),
                    message,
                })) => {
                    if id == detect.id {
                        self.healthy();
                        self.stats.rejected += 1;
                        self.last_round_trip = Some(sent.elapsed());
                        return Err(HostError::Rejected(message));
                    }
                    self.stats.stale += 1;
                }
                event => return Err(self.unexpected(event, "during a request")),
            }
        }
    }

    /// Waits for the running process's hello, until its startup deadline.
    pub(super) fn await_hello(&mut self) -> Result<Hello, HostError> {
        let deadline = self.started + self.config.startup_timeout;
        loop {
            let event = match self.next(deadline) {
                Wait::Event(event) => event,
                Wait::Stopped => return Err(HostError::Stopped),
                Wait::Timeout => {
                    self.stats.timeouts += 1;
                    return Err(self.timed_out("the sidecar's hello", self.config.startup_timeout));
                }
            };
            match event {
                Event::Message(Message::Hello(hello)) => {
                    self.note_hello(&hello);
                    self.hello = Some(hello.clone());
                    return Ok(hello);
                }
                Event::Written(_) => {}
                event => return Err(self.unexpected(event, "before hello")),
            }
        }
    }

    /// Handles events that arrived while no one waited: accepts the hello
    /// of a process started with [`SamHost::start`], counts late replies
    /// as stale (the overdue request's frees the process for the next
    /// request), and notices a process that died meanwhile, returning the
    /// error for it.
    pub(super) fn drain_idle(&mut self) -> Result<(), HostError> {
        while let Some(event) = self.process.as_ref().and_then(Process::try_event) {
            match event {
                Event::Message(Message::Hello(hello)) if self.hello.is_none() => {
                    self.note_hello(&hello);
                    self.hello = Some(hello);
                }
                Event::Message(Message::Result(r)) => {
                    self.stats.stale += 1;
                    self.late_answer(r.id, Some(reported(r.latency_ms)));
                }
                Event::Message(Message::Error(ErrorReply { id: Some(id), .. })) => {
                    self.stats.stale += 1;
                    self.late_answer(id, None);
                }
                Event::Written(id) => {
                    if let Some(overdue) = self.overdue.as_mut().filter(|o| o.id == id) {
                        overdue.written = true;
                    }
                }
                Event::Interrupt => {}
                event => {
                    let when = if self.hello.is_none() {
                        "before hello"
                    } else {
                        "while idle"
                    };
                    return Err(self.unexpected(event, when));
                }
            }
        }
        Ok(())
    }

    /// Takes in a reply to request `id` that came while no one waited,
    /// with the pass time it reports (a result's). The overdue request's
    /// answer shows a process that works, only slowly: it frees the
    /// process for the next request and counts as healthy. Any other
    /// reply changes nothing.
    fn late_answer(&mut self, id: u64, latency: Option<Duration>) {
        let Some(overdue) = self.overdue.filter(|o| o.id == id) else {
            return;
        };
        self.overdue = None;
        self.stats.late += 1;
        self.healthy();
        if let Some(latency) = latency {
            self.last_latency = Some(latency);
        }
        // The answer was only noticed now: it came at some time before.
        let note = format!(
            "request {id} was answered late, within {:.1} s",
            overdue.sent.elapsed().as_secs_f64()
        );
        tracing::info!(pid = self.pid(), "sidecar {note}");
        self.logs.push(format!("{HOST_LINE} late: {note}"));
    }

    /// Ends the process for an event that has no place `when`, and returns
    /// the error for it.
    pub(super) fn unexpected(&mut self, event: Event, when: &str) -> HostError {
        match event {
            Event::Message(Message::Error(ErrorReply { id: None, message })) => {
                self.lost(&format!("the sidecar failed: {message}"), EXITING_GRACE)
            }
            Event::Message(message) => {
                self.stats.protocol_errors += 1;
                let reason = format!("protocol error: unexpected {} {when}", message.kind());
                self.lost(&reason, Duration::ZERO)
            }
            Event::Closed => self.lost(&format!("the sidecar exited {when}"), EXITING_GRACE),
            Event::Broken(e) => {
                self.stats.protocol_errors += 1;
                self.lost(&format!("protocol error {when}: {e}"), Duration::ZERO)
            }
            Event::WriteFailed(e) => {
                self.lost(&format!("cannot write to the sidecar: {e}"), EXITING_GRACE)
            }
            // Every wait handles these itself; they never end a process.
            Event::Written(_) | Event::Interrupt => HostError::Stopped,
        }
    }

    /// The next event of the running process, until `until`.
    fn next(&self, until: Instant) -> Wait {
        if self.wake.is_set() {
            return Wait::Stopped;
        }
        let Some(process) = &self.process else {
            return Wait::Event(Event::Closed);
        };
        let event = process.next_event(until);
        if self.wake.is_set() {
            return Wait::Stopped;
        }
        match event {
            Some(Event::Interrupt) => Wait::Stopped,
            Some(event) => Wait::Event(event),
            None => Wait::Timeout,
        }
    }
}
