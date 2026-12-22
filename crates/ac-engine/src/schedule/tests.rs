//! Tests of the tick schedule, the phase lock and the timing statistics.

use super::*;

/// Tick period of the tests (25 fps).
const P: Duration = Duration::from_millis(40);

/// `v` milliseconds.
fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// `frame` as the (sequence, PTS) pair of a 25 fps source.
fn f(seq: u64) -> Option<(u64, Duration)> {
    Some((seq, P * u32::try_from(seq).unwrap()))
}

#[test]
fn delay_moves_due_times_but_not_media_time() {
    let mut s = TickSchedule::new(ms(0), P, Duration::from_secs(1));
    assert!(matches!(s.poll(ms(0)), TickDecision::Tick { index: 0, .. }));
    s.delay(ms(20));
    assert_eq!(s.poll(ms(40)), TickDecision::Wait(ms(20)));
    match s.poll(ms(60)) {
        TickDecision::Tick {
            index,
            media_time,
            late,
            ..
        } => assert!(index == 1 && media_time == P && !late && s.due(index) == ms(60)),
        other => panic!("expected a tick, got {other:?}"),
    }
    assert_eq!(
        s.due(0),
        ms(20),
        "the delay moves past ticks' due times too"
    );
}

/// Two half-period delays owe a whole period: the next index is
/// skipped and reported once, the due times stay where the delays put
/// them, and media time is back within a period of the clock.
#[test]
fn delays_that_add_up_to_a_period_are_repaid_with_a_skipped_tick() {
    let mut s = TickSchedule::new(ms(0), P, Duration::from_secs(1));
    assert!(matches!(s.poll(ms(0)), TickDecision::Tick { index: 0, .. }));
    s.delay(ms(20));
    assert_eq!(
        s.poll(ms(60)),
        TickDecision::Tick {
            index: 1,
            media_time: P,
            late: false,
            skipped: 0
        }
    );
    s.delay(ms(20));
    // Tick 1 ran at 60 ms; the delayed next tick is due at 120 ms.
    assert_eq!(s.poll(ms(100)), TickDecision::Wait(ms(20)));
    assert_eq!(
        s.poll(ms(120)),
        TickDecision::Tick {
            index: 3,
            media_time: 3 * P,
            late: false,
            skipped: 1
        }
    );
    // The skip is reported once, and the grid goes on from there.
    assert_eq!(
        s.poll(ms(160)),
        TickDecision::Tick {
            index: 4,
            media_time: 4 * P,
            late: false,
            skipped: 0
        }
    );
}

/// However many shifts a long show makes, the program never trails the
/// clock by a period or more: a 29.97 fps camera's worth of shifts over
/// two hours used to leave it seven seconds behind.
#[test]
fn media_time_stays_within_a_period_of_the_clock_over_many_delays() {
    let mut s = TickSchedule::new(ms(0), P, Duration::from_secs(1));
    let (mut now, mut skips, mut last_media) = (ms(0), 0, Duration::ZERO);
    for tick in 0..=10_000u32 {
        // Every tick is polled at the clock reading it is due at.
        let (media_time, skipped) = loop {
            match s.poll(now) {
                TickDecision::Wait(d) => now += d,
                TickDecision::Tick {
                    media_time,
                    skipped,
                    ..
                } => break (media_time, skipped),
            }
        };
        assert!(now - media_time < P, "{now:?} against {media_time:?}");
        assert!(tick == 0 || media_time > last_media);
        (skips, last_media) = (skips + skipped, media_time);
        if tick % 25 == 24 {
            s.delay(P / 2);
        }
    }
    assert_eq!(skips, 200, "400 half-period delays are 200 periods");
}

/// A stall and a repayment reported by the same tick add up.
#[test]
fn a_repaid_delay_and_a_stall_are_reported_together() {
    let mut s = TickSchedule::new(ms(0), P, 2 * P);
    assert!(matches!(s.poll(ms(0)), TickDecision::Tick { index: 0, .. }));
    s.delay(P);
    // Index 1 was skipped to repay; index 2 is due at 80 ms, and at
    // 280 ms the thread is five periods behind it.
    match s.poll(ms(280)) {
        TickDecision::Tick { index, skipped, .. } => assert_eq!((index, skipped), (7, 6)),
        other => panic!("expected a tick, got {other:?}"),
    }
}

#[test]
fn phase_lock_shifts_half_a_period_on_a_same_rate_skip() {
    let mut lock = PhaseLock::new(P);
    assert_eq!(lock.observe(f(0)), None);
    assert_eq!(lock.observe(f(1)), None);
    assert_eq!(lock.observe(f(1)), None); // a repeat alone is no proof
    assert_eq!(lock.observe(f(3)), Some(ms(20)));
    assert_eq!(lock.shifts(), 1);
}

/// A same-rate source advances during a stall. Both skipped ticks and
/// a catch-up burst must leave future due times on the original grid.
#[test]
fn an_engine_stall_preserves_the_phase_of_later_ticks() {
    let period = Duration::from_nanos(33_333_333);
    let origin = period / 2; // Every tick starts midway between source frames.
    for (max_lag, expected_skips) in [(2 * period, 3), (Duration::from_secs(1), 0)] {
        let mut schedule = TickSchedule::new(origin, period, max_lag);
        let mut phase = PhaseLock::new(period);
        let mut skips = 0;
        for seq in 0..=60 {
            if (1..4).contains(&seq) {
                continue; // Engine asleep; the source keeps publishing.
            }
            let pts = period * seq;
            let now = origin + pts;
            while let TickDecision::Tick { index, skipped, .. } = schedule.poll(now) {
                skips += skipped;
                let late_by = now - schedule.due(index);
                if let Some(by) = phase.observe_tick(Some((u64::from(seq), pts)), skipped, late_by)
                {
                    schedule.delay(by);
                }
            }
        }
        assert_eq!(skips, expected_skips);
        assert_eq!(schedule.due(60), origin + 60 * period);
        assert_eq!(phase.shifts(), 0);
    }
}

/// Work after an on-time poll can delay the actual frame read. The
/// next timely frame seeds a new pair, and a genuine skip still shifts.
#[test]
fn a_late_reference_read_breaks_the_pair_until_two_timely_samples() {
    let mut lock = PhaseLock::new(P);
    assert_eq!(lock.observe_tick(f(0), 0, Duration::ZERO), None);
    assert_eq!(
        lock.observe_tick(f(2), 0, P / 2 + Duration::from_nanos(1)),
        None
    );
    assert_eq!(lock.observe_tick(f(4), 0, Duration::ZERO), None);
    assert_eq!(lock.observe_tick(f(6), 0, P / 2), Some(P / 2));
}

#[test]
fn phase_lock_waits_out_its_cooldown() {
    let mut lock = PhaseLock::new(P);
    lock.observe(f(0));
    assert_eq!(lock.observe(f(2)), Some(ms(20)));
    // 1 s of 40 ms ticks: 25 ticks of cooldown, the shifting tick included.
    let mut seq = 2;
    for _ in 0..24 {
        seq += 2;
        assert_eq!(lock.observe(f(seq)), None);
    }
    assert_eq!(lock.observe(f(seq + 2)), Some(ms(20)));
    assert_eq!(lock.shifts(), 2);
}

#[test]
fn phase_lock_ignores_sources_at_other_rates() {
    // A 50 fps source always advances two frames per 25 Hz tick.
    let mut lock = PhaseLock::new(P);
    for i in 0..10u32 {
        let seq = u64::from(i) * 2;
        assert_eq!(lock.observe(Some((seq, ms(20) * i * 2))), None);
    }
    // A 12.5 fps source never skips; a 30 fps one is outside the
    // tolerance of a 25 Hz tick.
    let mut lock = PhaseLock::new(P);
    lock.observe(Some((0, ms(0))));
    assert_eq!(lock.observe(Some((2, ms(67)))), None);
}

#[test]
fn phase_lock_ignores_missing_frames_restarts_and_loops() {
    let mut lock = PhaseLock::new(P);
    assert_eq!(lock.observe(None), None);
    lock.observe(f(10));
    assert_eq!(lock.observe(None), None);
    assert_eq!(lock.observe(f(12)), None); // returned after a missing reference
    assert_eq!(lock.observe(f(2)), None); // restarted: sequence went back
    assert_eq!(lock.observe(Some((5, ms(0)))), None); // looped: PTS went back
    assert_eq!(lock.shifts(), 0);
}

#[test]
fn on_time_ticks_follow_the_period() {
    let mut s = TickSchedule::new(ms(1000), P, Duration::from_secs(1));
    assert_eq!(s.poll(ms(990)), TickDecision::Wait(ms(10)));
    for i in 0..5u64 {
        let now = ms(1000 + 40 * i);
        match s.poll(now) {
            TickDecision::Tick {
                index,
                media_time,
                late,
                skipped,
            } => {
                assert_eq!(index, i);
                assert_eq!(media_time, ms(40 * i));
                assert_eq!(s.due(index), now, "due on the clock, after the origin");
                assert!(!late && skipped == 0);
            }
            other => panic!("expected a tick, got {other:?}"),
        }
        assert_eq!(s.poll(now), TickDecision::Wait(P));
    }
}

#[test]
fn a_tick_more_than_half_a_period_late_is_flagged() {
    let mut s = TickSchedule::new(Duration::ZERO, P, Duration::from_secs(1));
    assert!(matches!(
        s.poll(ms(25)),
        TickDecision::Tick { late: true, .. }
    ));
    // Catching up: the next tick is already due, and on time relative to
    // its own due time.
    assert!(matches!(
        s.poll(ms(41)),
        TickDecision::Tick {
            index: 1,
            late: false,
            ..
        }
    ));
}

#[test]
fn falling_far_behind_skips_ticks_but_keeps_media_time() {
    let mut s = TickSchedule::new(Duration::ZERO, P, ms(200));
    assert!(matches!(s.poll(Duration::ZERO), TickDecision::Tick { .. }));
    match s.poll(ms(1000)) {
        TickDecision::Tick {
            index,
            media_time,
            skipped,
            ..
        } => {
            assert_eq!(skipped, 24);
            assert_eq!(index, 25);
            assert_eq!(media_time, ms(1000));
            assert_eq!(s.due(index), ms(1000));
        }
        other => panic!("expected a tick, got {other:?}"),
    }
    assert_eq!(s.poll(ms(1000)), TickDecision::Wait(P));
}

#[test]
fn small_lag_is_caught_up_without_skipping() {
    let mut s = TickSchedule::new(Duration::ZERO, P, ms(500));
    let mut ticks = 0;
    while let TickDecision::Tick { skipped, .. } = s.poll(ms(150)) {
        assert_eq!(skipped, 0);
        ticks += 1;
    }
    assert_eq!(ticks, 4); // due at 0, 40, 80 and 120 ms
}

#[test]
fn rate_meter_counts_within_the_window() {
    let mut m = RateMeter::new(Duration::from_secs(1));
    assert_eq!(m.rate(Duration::ZERO), 0.0);
    for i in 0..60 {
        m.record(ms(i * 33));
    }
    let r = m.rate(ms(59 * 33));
    assert!((29.0..=31.0).contains(&r), "{r}");
    assert_eq!(m.rate(ms(10_000)), 0.0);
}

#[test]
fn tick_timer_tracks_last_average_and_max() {
    let mut t = TickTimer::default();
    t.record(ms(10));
    assert_eq!(
        (t.count, t.last_ms, t.avg_ms, t.max_ms),
        (1, 10.0, 10.0, 10.0)
    );
    t.record(ms(40));
    assert_eq!(t.max_ms, 40.0);
    assert!(t.avg_ms > 10.0 && t.avg_ms < 40.0);
    t.record(ms(5));
    assert_eq!(t.last_ms, 5.0);
    assert_eq!(t.max_ms, 40.0);
}
