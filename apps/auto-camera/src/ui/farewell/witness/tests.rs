//! What counts as an end that the frames showed: for how long, of which
//! output, what begins the count again, and which time does not count.

use std::path::PathBuf;

use ac_engine::PartEnd;
use ac_engine::snapshot::OutputRestart;
use ac_output::RecordingEnd;

use super::*;
use crate::ui::fixtures::snapshot;

/// How far apart the frames of [`show`] are: a window that is drawn.
const EVERY: Duration = Duration::from_millis(100);

/// The snapshot of a running engine whose output is in `state`.
fn engine(state: OutputState) -> EngineSnapshot {
    let mut snap = snapshot();
    assert!(snap.running, "the fixture's engine runs");
    snap.output.state = state;
    snap
}

/// The one file of a show, ended as `end`.
fn file(end: PartEnd) -> Arc<[RecordingPart]> {
    let part = RecordingPart {
        path: PathBuf::from("/Volumes/Shows/show.mp4"),
        end,
        lost: None,
    };
    [part].into()
}

/// Draws `snap` into `witness` for `time` from `from` on, a frame every
/// [`EVERY`] with the end's words on screen, the first at `from`. Returns
/// the time of the last frame.
fn show(witness: &mut Witness, snap: &EngineSnapshot, from: Instant, time: Duration) -> Instant {
    let mut at = from;
    witness.frame(snap, at, true);
    while at + EVERY <= from + time {
        at += EVERY;
        witness.frame(snap, at, true);
    }
    at
}

/// A witness to which `snap` was shown for `millis`.
fn shown(snap: &EngineSnapshot, millis: u64) -> Witness {
    let mut witness = Witness::default();
    show(
        &mut witness,
        snap,
        Instant::now(),
        Duration::from_millis(millis),
    );
    witness
}

#[test]
fn an_end_is_read_once_the_frames_have_shown_it_long_enough() {
    let ended = engine(OutputState::Finished);
    let out = &ended.output;
    // One frame shows it for no time at all.
    assert!(!shown(&ended, 0).has_read(out));
    assert!(!shown(&ended, 4_900).has_read(out), "just short of it");
    assert!(shown(&ended, 5_000).has_read(out));
    assert!(shown(&ended, 600_000).has_read(out));
}

#[test]
fn nothing_is_read_without_a_frame_or_of_an_output_in_a_session() {
    let ended = engine(OutputState::Finished);
    assert!(!Witness::default().has_read(&ended.output));
    let failed = || OutputState::Failed("ffmpeg was killed or crashed".into());
    let mut waiting = engine(failed());
    waiting.output.restart = Some(OutputRestart {
        attempt: 1,
        error: "ffmpeg was killed or crashed".into(),
        retry_in: Some(Duration::from_secs(1)),
    });
    let in_session = [
        engine(OutputState::Starting),
        engine(OutputState::Running),
        engine(OutputState::Stopping),
        waiting,
    ];
    for snap in &in_session {
        let state = &snap.output.state;
        assert!(!shown(snap, 60_000).has_read(&snap.output), "{state:?}");
    }
    // A session ends what was read before it, also when its end reads as
    // the one before did.
    let secs = Duration::from_secs;
    let mut witness = Witness::default();
    let at = show(&mut witness, &ended, Instant::now(), secs(60));
    assert!(witness.has_read(&ended.output));
    witness.frame(&engine(OutputState::Running), at + EVERY, true);
    assert!(!witness.has_read(&ended.output));
    let at = show(&mut witness, &ended, at + 2 * EVERY, secs(2));
    assert!(
        !witness.has_read(&ended.output),
        "two seconds of the new end"
    );
    show(&mut witness, &ended, at + EVERY, secs(3));
    assert!(witness.has_read(&ended.output));
}

#[test]
fn an_engine_that_has_stopped_shows_an_end_whatever_its_state_reads() {
    // Its last snapshot is in no session: nobody is left to run one.
    let mut dead = engine(OutputState::Running);
    dead.running = false;
    assert!(shown(&dead, 5_000).has_read(&dead.output));
    // An output that never started shows one as well, of which there is
    // nothing to say; that is the farewell's to know.
    let idle = engine(OutputState::Idle);
    assert!(shown(&idle, 5_000).has_read(&idle.output));
}

#[test]
fn an_end_that_reads_differently_begins_the_count_again() {
    let secs = Duration::from_secs;
    // The output failed, and its file's end is still being read.
    let mut checking = engine(OutputState::Failed("ffmpeg was killed or crashed".into()));
    checking.output.recordings = file(PartEnd::Checking);
    let mut witness = Witness::default();
    let at = show(&mut witness, &checking, Instant::now(), secs(10));
    assert!(witness.has_read(&checking.output));
    // The reading comes: a file that is cut short is news.
    let mut cut = checking.clone();
    cut.output.recordings = file(PartEnd::Interrupted(Some(RecordingEnd::Cut)));
    assert!(!witness.has_read(&cut.output), "nothing showed that yet");
    let at = show(&mut witness, &cut, at + EVERY, secs(4));
    assert!(!witness.has_read(&cut.output));
    assert!(!witness.has_read(&checking.output), "no longer what shows");
    let at = show(&mut witness, &cut, at + EVERY, secs(1));
    assert!(witness.has_read(&cut.output));
    // So is a note, and so is another reason.
    let mut noted = cut.clone();
    noted.output.finish_note = Some("The recording is complete.".into());
    let at = show(&mut witness, &noted, at + EVERY, secs(4));
    assert!(!witness.has_read(&noted.output));
    let at = show(&mut witness, &noted, at + EVERY, secs(1));
    assert!(witness.has_read(&noted.output));
    let mut other = noted.clone();
    other.output.state = OutputState::Failed("the disk is full".into());
    assert!(!witness.has_read(&other.output));
    show(&mut witness, &other, at + EVERY, secs(4));
    assert!(!witness.has_read(&other.output));
    assert!(!witness.has_read(&noted.output));
}

#[test]
fn time_in_which_no_frame_was_drawn_does_not_count() {
    let secs = Duration::from_secs;
    let began = Instant::now();
    let on_air = engine(OutputState::Running);
    let ended = engine(OutputState::Finished);
    let out = &ended.output;
    // The window was hidden for ten minutes, in which the output ended.
    // The frame that comes then is the first to show that.
    let mut witness = Witness::default();
    witness.frame(&on_air, began, true);
    witness.frame(&ended, began + secs(600), true);
    assert!(!witness.has_read(out));
    // And a window that draws no frame after it has shown nothing more,
    // however long it is until someone asks.
    assert!(!witness.has_read(out));
    show(&mut witness, &ended, began + secs(601), secs(5));
    assert!(witness.has_read(out));
    // The end was on screen for a second when the operator went to
    // another window for a minute. The frame that the window draws as
    // they come back does not make that a minute of reading.
    let mut witness = Witness::default();
    let at = show(&mut witness, &ended, began, secs(1));
    let back = at + secs(60);
    witness.frame(&ended, back, true);
    assert!(!witness.has_read(out), "shown for a second");
    let at = show(&mut witness, &ended, back, Duration::from_millis(3_900));
    assert!(!witness.has_read(out), "shown for 4.9 s in all");
    witness.frame(&ended, at + EVERY, true);
    assert!(witness.has_read(out), "what was read before still counts");
    // Frames as far apart as a drawn window's can be count, and frames
    // further apart do not, however many there are.
    let mut slow = Witness::default();
    let mut slower = Witness::default();
    for frame in 0..=120 {
        slow.frame(&ended, began + GAP * frame, true);
        slower.frame(
            &ended,
            began + (GAP + Duration::from_millis(1)) * frame,
            true,
        );
    }
    assert!(slow.has_read(out));
    assert!(!slower.has_read(out));
    // A clock that reads earlier than before counts as no time.
    let mut witness = Witness::default();
    for frame in 0..100 {
        witness.frame(&ended, began + secs(100) - EVERY * frame, true);
    }
    assert!(!witness.has_read(out));
}

#[test]
fn frames_that_had_the_words_out_of_sight_have_shown_nothing() {
    let secs = Duration::from_secs;
    let began = Instant::now();
    let ended = engine(OutputState::Failed("the disk is full".into()));
    let out = &ended.output;
    // The Output card was scrolled away, or under a form, for a minute.
    let mut witness = Witness::default();
    let mut at = began;
    for _ in 0..600 {
        witness.frame(&ended, at, false);
        at += EVERY;
    }
    assert!(!witness.has_read(out));
    // Then it is in sight, and read from there on.
    let at = show(&mut witness, &ended, at, Duration::from_millis(4_900));
    assert!(!witness.has_read(out));
    witness.frame(&ended, at + EVERY, false);
    assert!(
        witness.has_read(out),
        "a frame is on screen until the next, whatever that one shows"
    );
    // In sight in every other frame, half the time counts.
    let mut witness = Witness::default();
    for frame in 0..=97 {
        witness.frame(&ended, began + EVERY * frame, frame % 2 == 0);
    }
    assert!(!witness.has_read(out), "4.9 s of ten");
    witness.frame(&ended, began + EVERY * 98, true);
    assert!(!witness.has_read(out), "the frame before was out of sight");
    witness.frame(&ended, began + EVERY * 99, true);
    assert!(witness.has_read(out));
    // An end that changes out of sight begins again all the same.
    let mut other = ended.clone();
    other.output.finish_note = Some("The recording is complete.".into());
    witness.frame(&other, began + EVERY * 100, false);
    assert!(!witness.has_read(&other.output) && !witness.has_read(out));
    show(&mut witness, &other, began + EVERY * 101, secs(4));
    assert!(!witness.has_read(&other.output));
    assert!(secs(4) < READ_AFTER);
}
