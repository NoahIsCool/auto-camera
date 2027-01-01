//! Sources other than the phase reference, shown through their presentation
//! buffers (`ac_engine::presentation`), in the running engine on a sped-up
//! clock: the core is fed exactly the frames the buffer presents, the
//! buffer is filled between ticks too, a stalled source is shown stale in
//! the snapshot, and the snapshot carries what the runtime reports.
//!
//! These runs are paced in real time (sped up, but for the one that says
//! why it is not), so they check the wiring and what the base engine could
//! not do; the exact cadence (one repeat per 1,001 ticks, no double skips)
//! is checked on simulated clocks next to the buffer.

mod common;

use std::cell::RefCell;
use std::time::Duration;

use ac_core::{ShotId, SourceId};
use ac_engine::presentation::PresentationStats;
use ac_engine::{
    DetectorSettings, EngineCommand, EngineCore, EngineSnapshot, OutputView, SourceEntry,
    SourceView, StudioConfig, TimingView,
};
use ac_media::{SourceInfo, SourceState};
use ac_proc::Guarded;
use ac_sources::SourceConfig;

use common::{WAIT, have, start, start_real_time, studio, temp_path};

/// The shot with `id`.
fn shot(id: &str) -> ShotId {
    ShotId(id.into())
}

/// `config` with a second source `id` reading `input`.
fn with_source(mut config: StudioConfig, id: &str, input: SourceConfig) -> StudioConfig {
    config.sources.push(SourceEntry {
        ignore: Vec::new(),
        id: id.into(),
        name: None,
        input,
    });
    config
}

/// The presentation counts of the source at `i`, which must have a buffer.
fn counts(snap: &EngineSnapshot, i: usize) -> PresentationStats {
    snap.sources[i]
        .presentation
        .expect("a source other than the phase reference has a buffer")
}

/// Checks that the phase reference (the first source, without an audio
/// source) is read as it is and that the core was fed exactly the frames
/// `view`'s buffer presented.
fn assert_fed_from_the_buffer(snap: &EngineSnapshot, view: &SourceView) {
    assert_eq!(snap.sources[0].presentation, None, "the phase reference");
    let p = view.presentation.expect("a buffer");
    assert_eq!(view.frames, p.new, "{view:?}");
    assert!(p.locks >= 1, "{p:?}");
}

#[test]
fn a_second_source_is_presented_tracked_and_put_on_air() {
    let mut config = studio(1);
    let second = config.sources[0].clone();
    config.sources.push(SourceEntry {
        id: "side".into(),
        ..second
    });
    let engine = start(config);
    let h = engine.handle();
    h.wait_until(WAIT, |s| {
        s.sources[1].frames > 60 && s.shot(&shot("side/1/medium")).is_some_and(|v| v.available)
    })
    .expect("the second source runs and its subject is framed");
    h.send(EngineCommand::SetPreview {
        shot: shot("side/1/medium"),
    })
    .unwrap();
    h.send(EngineCommand::Cut {
        preview: Some(shot("side/1/medium")),
    })
    .unwrap();
    let snap = h
        .wait_until(WAIT, |s| s.switcher.program == Some(shot("side/1/medium")))
        .expect("on air");
    let (stage, side) = (&snap.sources[0], &snap.sources[1]);
    assert!(side.available && side.vision.frames > 0, "{side:?}");
    assert_fed_from_the_buffer(&snap, side);
    // The buffer shows the source a frame or two late but keeps up with
    // it. Both sources run at one rate, so a machine that keeps time shows
    // the engine as many frames of the second as of the reference, a
    // start's worth aside. One whose sleeps end late hands the engine each
    // source's frames in bursts, of which a mailbox keeps the last
    // (`missed` counts the others), and each source's bursts are its own:
    // with every sleep up to 50 ms late (`scripts/coarse_timer.py`) the
    // reference was shown 59 to 73 times while the second source was
    // shown 62 to 64 times. So the margin grows by one for every frame the
    // reference's mailbox lost: none to two on a quiet machine, and some
    // 300 of 360 on that one, where the counts say nothing.
    assert!(
        side.frames + 10 + stage.missed >= stage.frames,
        "{stage:?} {side:?}"
    );
    assert!(snap.render_issues.is_empty(), "{:?}", snap.render_issues);
    let report = engine.shutdown().unwrap();
    assert!(!report.final_snapshot.running);
}

/// A source at twice the program's rate is shown every other frame. The
/// frames in between are passed over by the buffer only because the engine
/// collects frames between ticks; collected at the ticks alone, they would
/// be lost in the mailbox before the buffer saw them, and none skipped.
///
/// In real time and at a third of a show's rates (20 frames a second into
/// a program of 10), where this file's other runs are sped up. The engine
/// collects a frame between two ticks only on a machine that ends a sleep
/// within the time between two frames of the source: 17 ms for a 60 fps
/// source in a show, 4 ms for one on the sped-up clock, 50 ms here. As
/// first written (60 into 30, sped up) this test failed on GitHub's macOS
/// runners, whose sleeps end late: 5 frames were passed over for 150
/// shown, as 1 to 3 are here when every sleep ends up to 17 ms late
/// (`scripts/coarse_timer.py`). As it is now, 48 to 50 are passed over
/// for 50 with sleeps up to 25 ms late and 30 to 37 with 50 ms, and none
/// by an engine made to collect at the ticks alone.
#[test]
fn a_faster_source_is_decimated_from_frames_collected_between_ticks() {
    let mut config = with_source(
        studio(1),
        "fast",
        SourceConfig::Synthetic {
            width: 320,
            height: 180,
            fps: 20.0,
            subjects: 1,
        },
    );
    config.output.fps = 10;
    config.detector = DetectorSettings::None;
    let engine = start_real_time(config);
    let h = engine.handle();
    let snap = h
        .wait_until(WAIT, |s| {
            s.sources[1].presentation.is_some_and(|p| p.new >= 50)
        })
        .expect("the fast source is presented");
    let fast = &snap.sources[1];
    assert_fed_from_the_buffer(&snap, fast);
    let p = counts(&snap, 1);
    // About one frame passed over per frame presented; a quarter leaves
    // room for frames lost to a busy machine.
    assert!(p.skipped * 4 >= p.new, "{p:?}");
    assert!(fast.missed >= p.new / 4, "{fast:?}");
    assert!(!p.stale && p.stale_ticks == 0, "{p:?}");
    engine.shutdown().unwrap();
}

/// A file played to its end stands in for a stalled input: no new frame
/// arrives. About a second after its last frame the snapshot shows it
/// stale, and its last frame is not presented again for as long as that
/// lasts, while the core keeps the source unavailable.
#[test]
fn a_source_whose_frames_stop_is_shown_stale_and_not_repeated() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipping: ffmpeg/ffprobe not found");
        return;
    }
    let path = temp_path("stops.mkv");
    let made = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
        .args([
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x120:rate=30:duration=2",
        ])
        .args(["-c:v", "mpeg4", "-q:v", "4"])
        .arg(&path)
        .finish()
        .unwrap();
    assert!(made.success(), "ffmpeg could not make a clip");
    let mut config = with_source(
        studio(1),
        "clip",
        SourceConfig::File {
            path: path.clone(),
            loop_playback: false,
            max_width: None,
            audio: false,
            start_s: None,
            duration_s: None,
        },
    );
    // The synthetic detector needs every source synthetic.
    config.detector = DetectorSettings::None;
    let engine = start(config);
    let h = engine.handle();
    // A few of the clip's 60 frames, not a good part of them: sped up it
    // lasts half a second, of which a machine whose sleeps end 17 ms late
    // shows 26 to 31 frames and one with 34 ms 15 to 20.
    let playing = h
        .wait_until(WAIT, |s| {
            s.sources[1].presentation.is_some_and(|p| p.new >= 5)
        })
        .unwrap_or_else(|| panic!("the clip does not play: {:?}", h.snapshot().sources[1]));
    // Every look at the engine from here to the stall: how many of the
    // clip's frames had been shown, and how many ticks the engine had
    // skipped.
    let look = |s: &EngineSnapshot| {
        let shown = s.sources[1].presentation?.new;
        Some((shown, s.timing.skipped_ticks))
    };
    let looks = RefCell::new(Vec::from_iter(look(&playing)));
    let stalled = h
        .wait_until(WAIT, |s| {
            looks.borrow_mut().extend(look(s));
            s.sources[1].presentation.is_some_and(|p| p.stale)
        })
        .expect("the clip goes stale once its frames stop");
    let looks = looks.into_inner();
    let clip = &stalled.sources[1];
    assert_fed_from_the_buffer(&stalled, clip);
    assert!(!clip.available, "{clip:?}");
    // The buffer's second counts from the arrival of the newest frame,
    // the core's age from the tick that showed it: the next tick or the
    // one after, unless the engine fell a second behind in between and
    // skipped ahead, which shows a frame from before the skip only after
    // it. (Beside sixteen busy loops on four cores it does: on this clock
    // a second lasts a quarter of one.) So the ticks that the engine
    // skipped while the clip's last frame waited to be shown count toward
    // the age, a period each and whatever they were skipped for: those
    // between the last look that found the frame not shown and the first
    // that found it shown. On a machine that keeps time there are none.
    // (With no look from before the frame, every tick skipped up to it
    // counts.)
    let (last_frame, _) = *looks.last().expect("the look that found it stale");
    let skipped_at = |look: Option<&(u64, u64)>| look.map_or(0, |(_, skipped)| *skipped);
    let without = skipped_at(looks.iter().rev().find(|(shown, _)| *shown < last_frame));
    let with = skipped_at(looks.iter().find(|(shown, _)| *shown == last_frame));
    let period = Duration::from_secs_f64(stalled.timing.budget_ms / 1000.0);
    let skipped = period * u32::try_from(with - without).expect("a few ticks");
    assert!(
        clip.frame_age
            .is_some_and(|age| age + skipped >= Duration::from_millis(900)),
        "stale only after about a second, of which {skipped:?} were skipped before the last \
         frame was shown: {clip:?}"
    );
    let before = counts(&stalled, 1);
    assert!(before.stale_ticks >= 1, "{before:?}");
    // A second's worth of ticks later: however many of them the engine
    // skipped meanwhile, every one that it ran was a stale one.
    let later = h
        .wait_until(WAIT, |s| s.tick >= stalled.tick + 30)
        .expect("the engine runs on");
    let after = counts(&later, 1);
    assert!(after.stale, "still stale: {after:?}");
    assert_eq!(
        (after.new, after.repeats),
        (before.new, before.repeats),
        "nothing presented while stale"
    );
    assert_eq!(
        after.stale_ticks - before.stale_ticks,
        later.tick - stalled.tick,
        "every tick since was a stale one: {after:?}"
    );
    assert_eq!(later.sources[1].frames, clip.frames);
    assert_eq!(later.sources[1].state, SourceState::Stopped);
    assert!(later.sources[0].available, "the stage runs on");
    engine.shutdown().unwrap();
    let _ = std::fs::remove_file(&path);
}

/// The core carries what the runtime reports of its buffers into the
/// snapshot, by source, and shows nothing for a source without a report.
#[test]
fn the_snapshot_shows_the_reported_presentation_counts() {
    let config = with_source(
        studio(1),
        "side",
        SourceConfig::Synthetic {
            width: 320,
            height: 180,
            fps: 30.0,
            subjects: 1,
        },
    );
    let info = |id: &str| SourceInfo {
        id: SourceId(id.into()),
        width: 320,
        height: 180,
        fps: 30.0,
        audio: None,
    };
    let mut core = EngineCore::new(&config, vec![info("stage"), info("side")], &[false, false])
        .expect("a core");
    let snapshot =
        |core: &EngineCore| core.snapshot(OutputView::default(), TimingView::default(), true);
    assert!(
        snapshot(&core)
            .sources
            .iter()
            .all(|s| s.presentation.is_none())
    );
    let reported = PresentationStats {
        new: 3,
        repeats: 1,
        skipped: 2,
        stale_ticks: 4,
        stale: true,
        locks: 1,
    };
    // An entry past the last source is ignored.
    core.note_presentation([None, Some(reported), Some(reported)]);
    let snap = snapshot(&core);
    assert_eq!(snap.sources[0].presentation, None);
    assert_eq!(snap.sources[1].presentation, Some(reported));
    // A source past the last entry keeps its report.
    core.note_presentation([None]);
    assert_eq!(snapshot(&core).sources[1].presentation, Some(reported));
}
