//! Stable subject identities for one video source.
//!
//! Vision works on two time scales. A slow open-vocabulary detector (0.5–2
//! Hz) says *what* is in the picture: boxes for each text prompt. A fast
//! per-frame tracker (15 Hz to video rate) says *where* each known subject is
//! now. Neither gives identity on its own: the detector has no memory and the
//! tracker drifts. The [`SubjectStore`] fuses the two into stable subjects
//! that shots can be built on:
//!
//! * detections are associated to subjects with optimal (Hungarian)
//!   assignment against the boxes the subjects had on the detector's
//!   frame, which the store remembers, and re-anchor them;
//! * a subject lost while its entity walked on is found again by the next
//!   detection within a walk of where it was last seen, instead of that
//!   detection becoming a new subject;
//! * track observations move subjects between detections but never create
//!   or revive one;
//! * prompts that find the same entity become aliases of one subject, and
//!   an alias makes shots only once two looks have found the subject
//!   under it, and then until 120 running have found it without
//!   ([`shot_queries`]);
//! * admission is fair across prompts and bounded by a configured number
//!   of slots (at most [`HARD_CAP`]); subjects the operator hid hold none,
//!   and are bounded separately;
//! * a subject that is there keeps its slot: a lost one for the few
//!   seconds it is expected back, a tracking one against anything the
//!   detector has found only once, against anything of another prompt
//!   that most of its latest looks did not find, against one poor look
//!   of its own, and against whatever turns up where the store has
//!   twice given up a subject that the detector found only now and then,
//!   until five looks running have found it;
//! * operator intent wins: pinned and on-air (protected) subjects never
//!   expire and are never evicted or displaced; a hidden subject is never
//!   evicted or displaced either, and leaves only once it has stayed lost
//!   for the retirement time or when more are hidden than the store keeps;
//!   a reacquire keeps the subject's id.
//!
//! The store is pure and deterministic. Time is the source's media clock
//! (`Duration` PTS) passed into every call, every change is returned as a
//! [`StoreEvent`], and replaying the same calls yields the same events. It
//! owns all identity state for its source; the engine drives it from one
//! task and publishes snapshots of [`SubjectStore::records`].
//!
//! The engine's contract:
//!
//! 1. Feed each detector batch with [`SubjectStore::ingest_detections`] and
//!    each tracker step with [`SubjectStore::ingest_tracks`], using the PTS of
//!    the frame they were computed on. PTS must not go backwards across a
//!    source restart; start a new store instead. After a batch, hand the
//!    same pass's detections and its faint boxes, if its detector gives
//!    any, to [`SubjectStore::ingest_glimpses`].
//! 2. Call [`SubjectStore::tick`] once per frame.
//! 3. Act on tracker events: start or restart a tracker on
//!    [`StoreEvent::NeedsTrackerStart`] and drop the previous tracker's
//!    pending observations; stop it on [`StoreEvent::NeedsTrackerStop`].
//!    Report a start that failed with [`SubjectStore::tracker_failed`], so
//!    the next matching detection retries it.
//! 4. Push the switcher's program and preview subjects with
//!    [`SubjectStore::set_protected`] whenever they change.
//! 5. Stop sending detections for a query before calling
//!    [`SubjectStore::remove_query`].

mod assignment;
pub mod associate;
pub mod config;
pub mod event;
pub mod observation;
pub mod record;
pub mod scores;
pub mod shot_queries;
pub mod store;
mod trail;

pub use config::{HARD_CAP, StoreConfig};
pub use event::{RetireReason, StoreError, StoreEvent};
pub use observation::{Detection, TrackObservation};
pub use record::SubjectRecord;
pub use scores::OwnScores;
pub use store::SubjectStore;

#[cfg(test)]
mod testkit;
