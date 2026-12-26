//! The edges of the rules about silence owed and credit.
//!
//! The simulations in the parent module show that a stall and its backlog
//! leave the program in sync. They pass as well when one of the lines these
//! rules draw is moved by a frame or a tick, or when a rule acts in a state
//! the simulated sources never reach. Each case here stands on such a
//! line: where the silence for a silent source goes in, how much late
//! audio counts as a debt's backlog, for how long a debt and a credit are
//! kept, and what ends a cut that is under way.
//!
//! Every case begins with a pacer whose audio has started ([`started`],
//! or the same first tick for a pacer with other limits), so that nothing
//! here is the start of a session ([`super::start`]). At 48 kHz and 30 fps
//! a tick's share is 1600 sample frames, the slack and the lead limit are
//! 4800, half of either 2400, the tolerance 960, and the window 48 000,
//! which is 30 ticks.

use super::*;

/// One block of `frames` sample frames in the tests' format.
fn audio(frames: usize) -> Vec<AudioBlock> {
    vec![block(frames, RATE, 2)]
}

/// A [`started`] pacer that filled a second of nothing with silence at
/// tick 31 and has had a fresh tick of audio since, on the target: it owes
/// 48 000 frames of silence that no backlog will repay, until the target
/// passes that of tick 61.
fn owing_a_second() -> AudioPacer {
    let mut p = started();
    let out = p.plan(31, vec![], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Silence(48_000)]), "{out:?}");
    p.plan(32, audio(1600), ON_TIME);
    assert_eq!(p.stats().lead_ms, 0);
    p
}

/// A [`started`] pacer that dropped a block of 1600 frames at the lead
/// limit at tick 2: five ticks of audio at once, of which four fit. The
/// frames dropped are its credit, kept until the target passes that of
/// tick 32, and its lead is at the limit.
fn with_credit() -> AudioPacer {
    let mut p = started();
    p.plan(2, (0..5).map(|_| block(1600, RATE, 2)).collect(), ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (1600, 100));
    p
}

#[test]
fn a_source_that_stays_silent_is_filled_only_as_it_passes_the_slack() {
    // Nothing after the first tick. The pacer is 1600 frames short at tick
    // 2 and exactly the slack short at tick 4, which is tolerated; at tick
    // 5 it is more than the slack short and silence fills it to the
    // target. The source stays silent: the next silence goes in when the
    // pacer is again more than the slack short, at ticks 9 and 13, and
    // not on the ticks between, where it is within the slack.
    let mut p = started();
    for tick in 2..=13u64 {
        let out = p.plan(tick, vec![], ON_TIME);
        if tick % 4 == 1 {
            assert!(
                matches!(out[..], [PacedAudio::Silence(6400)]),
                "tick {tick}: {out:?}"
            );
            assert_eq!(p.stats().lead_ms, 0, "tick {tick}");
        } else {
            assert!(out.is_empty(), "tick {tick}: {out:?}");
        }
    }
    assert_eq!(p.stats().silence, 3 * 6400);
    // The first audio after the silence is another matter: it is aligned
    // to the target whatever it is short by, here 600 frames.
    let out = p.plan(14, audio(1000), ON_TIME);
    assert!(
        matches!(out[..], [PacedAudio::Silence(600), PacedAudio::Block(_)]),
        "{out:?}"
    );
    assert_eq!(p.stats().lead_ms, 0);
}

#[test]
fn a_new_gap_ends_the_rest_of_a_cut_that_was_under_way() {
    // Four ticks of nothing: 6400 frames of silence at tick 5. At tick 6
    // come 6000 frames, 4400 beyond the target: they cover the debt to
    // within half the slack, so they are its backlog, all of them are cut,
    // and the 400 frames still owed are to be cut from the audio to come.
    let mut p = started();
    p.plan(5, vec![], ON_TIME);
    assert!(p.plan(6, audio(6000), ON_TIME).is_empty());
    assert_eq!((p.stats().silence, p.stats().dropped), (6400, 6000));
    // None comes: the source has stopped again, and at tick 9 the pacer
    // is more than the slack short once more.
    assert!(p.plan(7, vec![], ON_TIME).is_empty());
    assert!(p.plan(8, vec![], ON_TIME).is_empty());
    let out = p.plan(9, vec![], ON_TIME);
    assert!(matches!(out[..], [PacedAudio::Silence(6400)]), "{out:?}");
    // The stream broke there. What comes after it is not the rest of that
    // backlog: a fresh tick of audio on the target is left whole.
    let out = p.plan(10, audio(1600), ON_TIME);
    let [PacedAudio::Block(fresh)] = out.as_slice() else {
        panic!("one block, got {out:?}");
    };
    assert_eq!(fresh.frames(), 1600);
    let s = p.stats();
    assert_eq!(
        (s.silence, s.dropped, s.lead_ms),
        (12_800, 6000, 0),
        "{s:?}"
    );
}

#[test]
fn a_lead_of_exactly_the_tolerance_is_left_while_silence_is_owed() {
    // With a second of silence owed, a tick's audio 960 frames beyond the
    // target is jitter and is left; 961 frames beyond it is late audio,
    // and is cut down to the target.
    let mut p = owing_a_second();
    p.plan(33, audio(1600 + 960), ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (0, 20));
    let mut p = owing_a_second();
    p.plan(33, audio(1600 + 961), ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (961, 0));
}

#[test]
fn late_audio_is_the_debts_backlog_up_to_half_the_slack_short_of_it() {
    // 6400 frames of silence at tick 5, then at tick 6 a block of late
    // audio, of which a tick's share (1600) is that tick's own, and at
    // tick 7 a tick of audio on time. What was cut by then, and where the
    // lead is:
    let after = |late: usize| {
        let mut p = started();
        p.plan(5, vec![], ON_TIME);
        p.plan(6, audio(late), ON_TIME);
        p.plan(7, audio(1600), ON_TIME);
        let s = p.stats();
        assert_eq!(s.silence, 6400, "{late}: {s:?}");
        (s.dropped, s.lead_ms)
    };
    // 5600 frames are 4000 beyond the target, exactly half the slack short
    // of the debt: its backlog. All of it is cut, and the 800 frames
    // still owed are cut from the next tick's audio: the silence is
    // repaid to the frame. The pacer is then 2400 frames under the
    // target, which is what the source has yet to deliver: it has sent
    // 7200 frames for the 6400 of the gap and the two ticks since.
    assert_eq!(after(5600), (6400, -50));
    // One frame less is no longer the debt's backlog: it is cut down to
    // the target, 3999 frames, and the rest stays owed.
    assert_eq!(after(5599), (3999, 0));
    // So is audio short of the debt by the whole slack.
    assert_eq!(after(3200), (1600, 0));
}

#[test]
fn a_debt_counts_for_the_whole_window_and_is_forgiven_on_the_tick_after() {
    // The silence went in at tick 31 and nothing was cut since, so the
    // debt is kept until the target has passed that of tick 61. A tick's
    // audio 1500 frames beyond the target is cut down to it at tick 61,
    // the last tick of the window, and left at tick 62: the lead is then
    // the source's own, 31 ms.
    for (tick, cut, lead_ms) in [(61u64, 1500u64, 0i64), (62, 0, 31)] {
        let mut p = owing_a_second();
        for t in 33..tick {
            p.plan(t, audio(1600), ON_TIME);
        }
        p.plan(tick, audio(1600 + 1500), ON_TIME);
        let s = p.stats();
        assert_eq!((s.dropped, s.lead_ms), (cut, lead_ms), "tick {tick}: {s:?}");
    }
}

#[test]
fn a_debt_forgiven_with_part_of_its_cut_to_come_cuts_no_more() {
    // With the engine's slack of a tenth of a second this state does not
    // come about: a source that sends nothing is filled with silence long
    // before the window ends, and that gap ends the cut that was under way
    // (above). A slack longer than the window lets the window end first,
    // so the case is made with one of three seconds.
    //
    // 91 ticks of nothing: 145 600 frames of silence at tick 92. At tick
    // 93 come 100 000 frames, within half the slack of the debt: its
    // backlog, all cut, with 45 600 frames still to be cut from the audio
    // to come, until the target has passed that of tick 123.
    for (tick, dropped) in [(123u64, 101_600u64), (124, 100_000)] {
        let slack = Duration::from_secs(3);
        let mut p = AudioPacer::new(RATE, 2, FPS, slack, Duration::from_millis(100));
        p.plan(1, audio(1600), ON_TIME);
        let out = p.plan(92, vec![], ON_TIME);
        assert!(matches!(out[..], [PacedAudio::Silence(145_600)]), "{out:?}");
        assert!(p.plan(93, audio(100_000), ON_TIME).is_empty());
        assert_eq!(p.stats().dropped, 100_000);
        // Nothing comes for a second (and no silence goes in: the pacer
        // is within its slack). A tick of audio at tick 123, the last of
        // the window, is still that backlog's and is cut whole; at tick
        // 124 the debt is forgiven, the cut with it, and the audio is
        // left.
        let out = p.plan(tick, audio(1600), ON_TIME);
        let s = p.stats();
        assert_eq!(s.dropped, dropped, "tick {tick}: {s:?}");
        assert_eq!(out.len(), usize::from(tick == 124), "tick {tick}: {out:?}");
        assert_eq!(s.silence, 145_600, "tick {tick}: {s:?}");
    }
}

#[test]
fn credit_is_given_back_where_it_fits_half_the_limit_to_the_frame() {
    // After two ticks of nothing the lead, which was at the limit, is
    // zero at tick 5 before that tick's audio. Audio of 800 frames then
    // leaves room for the 1600 frames of credit, to the frame: with them
    // the lead is 2400, half the limit, and they go in as silence ahead
    // of the block. One frame more of audio and they do not fit on that
    // tick.
    for (frames, given) in [(800usize, 1600u64), (801, 0)] {
        let mut p = with_credit();
        assert!(p.plan(3, vec![], ON_TIME).is_empty());
        assert!(p.plan(4, vec![], ON_TIME).is_empty());
        let out = p.plan(5, audio(frames), ON_TIME);
        assert_eq!(p.stats().silence, given, "{frames}: {out:?}");
        match given {
            0 => assert!(matches!(out[..], [PacedAudio::Block(_)]), "{out:?}"),
            _ => assert!(
                matches!(out[..], [PacedAudio::Silence(1600), PacedAudio::Block(_)]),
                "{out:?}"
            ),
        }
        assert_eq!(p.stats().lead_ms, if given > 0 { 50 } else { 16 });
    }
}

#[test]
fn credit_is_kept_for_the_whole_window_and_forgotten_on_the_tick_after() {
    // The block was dropped at tick 2, so its credit is kept until the
    // target has passed that of tick 32. The source holds the lead at the
    // limit, sends nothing for two ticks, which brings the lead to zero,
    // and then 800 frames, which leave room for the credit. At tick 32,
    // the last of the window, it is given back; at tick 33 it is
    // forgotten.
    for (silent_from, given) in [(30u64, 1600u64), (31, 0)] {
        let mut p = with_credit();
        for tick in 3..silent_from {
            p.plan(tick, audio(1600), ON_TIME);
            assert_eq!(p.stats().lead_ms, 100, "tick {tick}");
        }
        assert!(p.plan(silent_from, vec![], ON_TIME).is_empty());
        assert!(p.plan(silent_from + 1, vec![], ON_TIME).is_empty());
        p.plan(silent_from + 2, audio(800), ON_TIME);
        let s = p.stats();
        assert_eq!(
            (s.silence, s.dropped),
            (given, 1600),
            "silent from tick {silent_from}: {s:?}"
        );
    }
}

#[test]
fn credit_is_not_given_back_while_silence_is_owed() {
    // With the engine's lead limit, five times the tolerance, this state
    // does not come about: while silence is owed, a lead beyond the
    // tolerance is late audio and is cut before the limit is looked at,
    // so no block is dropped at the limit, and no credit made, while
    // silence is still owed. A limit under the tolerance lets a lead
    // between the two through to it, so the case is made with one of
    // 10 ms: 480 frames, its half 240.
    let limit = Duration::from_millis(10);
    let mut p = AudioPacer::new(RATE, 2, FPS, Duration::from_millis(100), limit);
    p.plan(1, audio(1600), ON_TIME);
    // A second of silence owed, and a fresh source on the target.
    p.plan(31, vec![], ON_TIME);
    p.plan(32, audio(1600), ON_TIME);
    assert_eq!((p.stats().silence, p.stats().lead_ms), (48_000, 0));
    // 800 frames beyond the target at tick 33: within the tolerance, so
    // not cut as late, and over the limit, so the first block is dropped
    // whole and is credit, kept until the target has passed that of tick
    // 63.
    let blocks = vec![block(800, RATE, 2), block(1600, RATE, 2)];
    p.plan(33, blocks, ON_TIME);
    assert_eq!((p.stats().dropped, p.stats().lead_ms), (800, 0));
    // From tick 34 the source is 600 frames short of the target: the 800
    // frames of credit would fit, 200 beyond the target. But silence is
    // owed until tick 61, and they stay out.
    p.plan(34, audio(1000), ON_TIME);
    for tick in 35..=61 {
        p.plan(tick, audio(1600), ON_TIME);
        assert_eq!(p.stats().silence, 48_000, "tick {tick}");
    }
    // At tick 62 the debt is forgiven, and the credit goes in.
    let out = p.plan(62, audio(1600), ON_TIME);
    assert!(
        matches!(out[..], [PacedAudio::Silence(800), PacedAudio::Block(_)]),
        "{out:?}"
    );
    let s = p.stats();
    assert_eq!((s.silence, s.dropped), (48_800, 800), "{s:?}");
}
