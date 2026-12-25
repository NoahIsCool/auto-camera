//! The start of a session's audio.
//!
//! A source that is late when the output starts (a file's audio decoder
//! still starting on a loaded machine, a stall) delivers, with its backlog,
//! the audio it owed from before the session's first frame. The pacer
//! inserted no silence for that audio, so repaying the silence owed leaves
//! it in the program, and the limit on bursts only holds it to the lead
//! limit: the program's sound then plays about 100 ms late for the rest of
//! the show (seen end to end as sound a steady 93 to 133 ms after its
//! picture). The first block pushed is the one that is wrong, so lip sync
//! is measured by the clock here ([`Sim::late_ms`]), in a simulation whose
//! source has run for a while before the output starts.

use super::*;

/// Ticks the source has run before the output starts: 400 ms, well beyond
/// the lead limit.
const BEFORE: u64 = 12;

/// A simulation whose source has run for [`BEFORE`] ticks when the output
/// starts. Its audio from that time the engine `took` (and dropped, as it
/// does between sessions), or the source still holds it.
fn after_the_source(took: bool) -> Sim {
    let mut sim = Sim::new();
    sim.before = BEFORE;
    if took {
        sim.produced = due(BEFORE).as_millis() as u64 / 10;
        sim.delivered = sim.produced;
    }
    sim
}

#[test]
fn a_late_starts_backlog_is_cut_back_to_the_session() {
    // The source's audio comes 2 to 45 ticks after the output started (so
    // with no silence in place of it, or up to 1.4 s of it), at once or at
    // 60 blocks a tick, and holds the 400 ms from before the session.
    for held in [2u64, 3, 30, 45] {
        for limit in [None, Some(60), Some(20)] {
            let mut sim = after_the_source(false);
            for t in 1..ticks(8.0) {
                sim.tick(BEFORE + t, t <= held, limit);
            }
            let s = sim.pacer.stats();
            let what = format!("held {held} ticks, {limit:?}: {s:?}");
            // In sync by the clock, to the block the source is filling.
            let late = sim.late_ms();
            assert!((0.0..=10.0).contains(&late), "{what}: {late:.1} ms late");
            assert!((-10..=0).contains(&s.lead_ms), "{what}");
            // Cut: the silence's worth, and what came before the session.
            let before = (s.dropped as f64 - s.silence as f64) / 48.0;
            assert!((390.0..=400.0).contains(&before), "{what}: {before:.1} ms");
        }
    }
}

#[test]
fn a_backlog_that_comes_slowly_after_silence_is_cut_as_it_comes() {
    // The source was late for so long that silence stands in for its
    // audio, and then catches up at only 4 to 8 blocks a tick (a tick is
    // 3.3 blocks): a few ms over the target on most ticks, which looks
    // like audio on time. The cuts that repay the silence say that a
    // backlog is arriving, so the start stays open after the debt is
    // paid, and the 400 ms from before the session are cut as they pass
    // the tolerance.
    for held in [30u64, 45] {
        for limit in [4, 5, 6, 8] {
            let mut sim = after_the_source(false);
            for t in 1..ticks(60.0) {
                sim.tick(BEFORE + t, t <= held, Some(limit));
            }
            let s = sim.pacer.stats();
            let what = format!("held {held} ticks, {limit} blocks a tick: {s:?}");
            // Within the tolerance of its place at the end.
            let late = sim.late_ms();
            assert!((0.0..=20.0).contains(&late), "{what}: {late:.1} ms late");
            let before = (s.dropped as f64 - s.silence as f64) / 48.0;
            assert!((380.0..=400.0).contains(&before), "{what}: {before:.1} ms");
        }
    }
}

#[test]
fn a_start_on_a_late_tick_cuts_none_of_the_audio_the_engine_took_late() {
    // The source is on time, and the engine took its audio up to the
    // output's start. The session's first tick takes its audio late (the
    // encoder was being started) and finds that much more than its share:
    // none of it is older than the session.
    for late_ms in [0u64, 120, 400, 900] {
        let mut sim = after_the_source(true);
        let mut clock = due(BEFORE + 1) + Duration::from_millis(late_ms);
        for t in 1..ticks(5.0) {
            clock = clock.max(due(BEFORE + t));
            sim.run(BEFORE + t, clock, false, None);
        }
        let s = sim.pacer.stats();
        assert_eq!((s.silence, s.dropped), (0, 0), "{late_ms} ms: {s:?}");
        let late = sim.late_ms();
        assert!(late.abs() < 1e-9, "{late_ms} ms: {late} ms late, {s:?}");
    }
}

#[test]
fn a_first_tick_within_the_tolerance_is_left_and_starts_the_session() {
    // Jitter puts the first tick's audio 20 ms beyond the target: nothing
    // is cut, and a lead after it is the session's own.
    let mut p = pacer();
    p.plan(1, vec![block(1600 + 960, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (0, 20));
    p.plan(2, vec![block(1600 + 2400, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (0, 70));
}

#[test]
fn the_start_is_over_a_window_after_the_last_of_its_backlog() {
    let plain = |p: &mut AudioPacer, ticks: std::ops::RangeInclusive<u64>| {
        for tick in ticks {
            p.plan(tick, vec![block(1600, RATE, 2)], ON_TIME);
        }
    };
    // Three ticks of nothing, then a backlog with half a second from
    // before the session: cut, to the frame, down to the target.
    let mut p = pacer();
    p.plan(4, vec![block(6400 + 24_000, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (24_000, 0));
    // Half a second later 50 ms more of it comes: cut too.
    plain(&mut p, 5..=19);
    p.plan(20, vec![block(1600 + 2400, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (26_400, 0));
    // And a second after that, to the tick: the window lasts until the
    // target has passed its end.
    plain(&mut p, 21..=49);
    p.plan(50, vec![block(1600 + 2400, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (28_800, 0));
    // A tick more than a second after the latest cut the session's audio
    // has started: the same 50 ms is a lead of its own (the limit's to
    // bound), and stays.
    plain(&mut p, 51..=80);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (28_800, 0));
    p.plan(81, vec![block(1600 + 2400, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (28_800, 50));
    assert_eq!(p.stats().silence, 0);
}

#[test]
fn what_the_start_cuts_is_gone_for_good() {
    // 30 ms from before the session come with the first tick's share and
    // are cut. They are not kept as credit, the way the blocks dropped at
    // the lead limit are: no silence stands in for them, on that tick or
    // on the ticks after, all of which have room for it.
    let mut p = pacer();
    p.plan(1, vec![block(1600 + 1440, RATE, 2)], ON_TIME);
    let s = p.stats();
    assert_eq!((s.silence, s.dropped, s.lead_ms), (0, 1440, 0));
    for tick in 2..=40 {
        p.plan(tick, vec![block(1600, RATE, 2)], ON_TIME);
    }
    let s = p.stats();
    assert_eq!((s.silence, s.dropped, s.lead_ms), (0, 1440, 0));
}

/// A simulation whose source has run for [`BEFORE`] ticks when the output
/// starts, the engine having taken its audio `late_ms` after the last of
/// those ticks was due. The pacer is `told` so, or not.
fn after_a_late_tick(late_ms: u64, told: bool) -> Sim {
    let mut sim = after_the_source(true);
    sim.produced = (due(BEFORE).as_millis() as u64 + late_ms) / 10;
    sim.delivered = sim.produced;
    if told {
        let late = Duration::from_millis(late_ms);
        sim.pacer.starts_short_by(late);
    }
    sim
}

#[test]
fn a_start_after_a_tick_that_took_its_audio_late_is_not_early() {
    // The tick before the output started ran late and took the source's
    // audio `late_ms` after it was due, so the session's first audio is
    // that much short of its share. Nothing says so later: unless the
    // pacer is told, the sound plays that much early for the whole show.
    for late_ms in [0u64, 10, 20, 30, 40, 70, 90] {
        let late = |told: bool| {
            let mut sim = after_a_late_tick(late_ms, told);
            for t in 1..ticks(5.0) {
                sim.tick(BEFORE + t, false, None);
            }
            let s = sim.pacer.stats();
            assert_eq!(s.dropped, 0, "taken {late_ms} ms late: {s:?}");
            (sim.late_ms(), s.silence)
        };
        let early = -(late_ms as f64);
        let (untold, silence) = late(false);
        assert!((untold - early).abs() < 1e-9, "{late_ms}: {untold}");
        assert_eq!(silence, 0, "{late_ms}: within the slack no gap is filled");
        // Told, the pacer leaves up to the tolerance alone and begins
        // the session with silence for more: in step to the sample.
        let (told, silence) = late(true);
        let (wanted, filled) = if late_ms > 20 {
            (0.0, late_ms * 48)
        } else {
            (early, 0)
        };
        assert!((told - wanted).abs() < 1e-9, "{late_ms}: {told}");
        assert_eq!(silence, filled, "{late_ms}");
    }
}

#[test]
fn a_late_tick_and_a_late_source_at_the_start_are_each_made_up_for() {
    // The tick before the output took its audio 60 ms late, the source
    // then holds its audio for `held` ticks, and the session's first tick
    // itself takes its audio `first_ms` late. Each has its own cure: the
    // silence the session begins with stays, the silence put in for the
    // source's stall is cut from its backlog, and the engine's lateness
    // is no audio's.
    for held in [0u64, 2, 6, 30] {
        for first_ms in [0u64, 50] {
            let mut sim = after_a_late_tick(60, true);
            let mut clock = due(BEFORE + 1) + Duration::from_millis(first_ms);
            for t in 1..ticks(6.0) {
                clock = clock.max(due(BEFORE + t));
                sim.run(BEFORE + t, clock, t <= held, None);
            }
            let s = sim.pacer.stats();
            let what = format!("held {held} ticks, first tick {first_ms} ms late: {s:?}");
            let late = sim.late_ms();
            assert!(late.abs() < 1e-9, "{what}: {late} ms late");
            assert_eq!(s.silence - s.dropped, 60 * 48, "{what}");
        }
    }
}

#[test]
fn a_session_told_it_starts_short_cuts_no_more_than_came() {
    // Told that it starts 70 ms short, the session begins with that much
    // silence, which is more than the first two ticks' share. A full share
    // on each of them is more than a source can have made (the tick
    // before took its audio 70 ms after it was due, and these are due 33
    // and 67 ms after that one): all of it is beyond what is on time, and
    // what is cut is all of it, not the larger amount the silence puts
    // the session ahead by.
    let mut p = pacer();
    p.starts_short_by(Duration::from_millis(70));
    let out = p.plan(1, vec![block(1600, RATE, 2)], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Silence(3360)]), "{out:?}");
    let s = p.stats();
    assert_eq!((s.pushed, s.dropped, s.lead_ms), (0, 1600, 36));
    let out = p.plan(2, vec![block(1600, RATE, 2)], ON_TIME);
    assert!(out.is_empty(), "{out:?}");
    // The third tick's share ends 3 ms beyond the target, which is within
    // the tolerance: the session's audio goes on from there.
    let out = p.plan(3, vec![block(1600, RATE, 2)], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Block(_)]), "{out:?}");
    let s = p.stats();
    assert_eq!(
        (s.silence, s.pushed, s.dropped, s.lead_ms),
        (3360, 1600, 3200, 3)
    );
}

#[test]
fn only_the_word_before_a_session_begins_counts_and_the_latest_of_it() {
    let ms = Duration::from_millis;
    // Within the tolerance the session begins as it is.
    let mut p = pacer();
    p.starts_short_by(ms(20));
    let out = p.plan(1, vec![block(1600, RATE, 2)], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Block(_)]), "{out:?}");
    // The latest word counts: 70 ms, then 30 ms.
    let mut p = pacer();
    p.starts_short_by(ms(70));
    p.starts_short_by(ms(30));
    let out = p.plan(1, vec![block(160, RATE, 2)], ON_TIME);
    assert!(
        matches!(out[..], [PacedAudio::Silence(1440), PacedAudio::Block(_)]),
        "the silence goes first: {out:?}"
    );
    // It is pushed once, also when the first tick has no audio, and a
    // word after the session has begun changes nothing.
    let mut p = pacer();
    p.starts_short_by(ms(30));
    let out = p.plan(1, vec![], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Silence(1440)]), "{out:?}");
    p.starts_short_by(ms(90));
    let out = p.plan(2, vec![block(1760, RATE, 2)], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Block(_)]), "{out:?}");
    assert_eq!((p.stats().silence, p.stats().lead_ms), (1440, 0));
    // It is no debt: audio a little beyond the target a moment later is
    // not cut for it.
    p.plan(3, vec![block(1600 + 1200, RATE, 2)], ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (0, 25));
}
