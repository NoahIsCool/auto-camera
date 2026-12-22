//! Tests of the engine watchdog: when a snapshot that stays the same is a
//! stall, and when it is not. Time is given, so nothing waits.

use super::*;

/// A reading `ms` milliseconds after `start`.
fn at(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

#[test]
fn an_engine_that_keeps_ticking_is_never_stalled() {
    let start = Instant::now();
    let mut dog = Watchdog::default();
    // A frame every 33 ms, a new tick each: for a minute.
    for frame in 0..1800 {
        assert_eq!(dog.observe(frame, true, at(start, frame * 33)), None);
        assert!(!dog.stalled());
    }
    // Frames far apart (a hidden window) with ticks in between are no
    // stall either: the wait counts from the frame that saw the tick.
    assert_eq!(dog.observe(5000, true, at(start, 600_000)), None);
    assert_eq!(dog.observe(5001, true, at(start, 1_200_000)), None);
    assert!(!dog.stalled());
}

#[test]
fn the_same_snapshot_for_over_two_seconds_is_a_stall_said_once() {
    let start = Instant::now();
    let mut dog = Watchdog::default();
    assert_eq!(dog.observe(7, true, start), None);
    // Up to the limit it is only a late tick.
    assert_eq!(dog.observe(7, true, at(start, 1000)), None);
    assert_eq!(dog.observe(7, true, at(start, 2000)), None);
    assert!(!dog.stalled());
    // Past it, the engine does not respond: said on that frame only, and
    // true for as long as nothing new comes.
    assert_eq!(dog.observe(7, true, at(start, 2001)), Some(Change::Stalled));
    assert!(dog.stalled());
    for ms in [2034, 5000, 3_600_000] {
        assert_eq!(dog.observe(7, true, at(start, ms)), None);
        assert!(dog.stalled());
    }
}

#[test]
fn a_new_snapshot_ends_the_stall_and_says_how_long_it_was() {
    let start = Instant::now();
    let mut dog = Watchdog::default();
    dog.observe(7, true, start);
    assert_eq!(dog.observe(7, true, at(start, 3000)), Some(Change::Stalled));
    let resumed = dog.observe(8, true, at(start, 4500));
    assert_eq!(resumed, Some(Change::Resumed(Duration::from_millis(4500))));
    assert!(!dog.stalled());
    // The wait starts again from the new snapshot.
    assert_eq!(dog.observe(8, true, at(start, 6400)), None);
    assert_eq!(dog.observe(8, true, at(start, 6501)), Some(Change::Stalled));
    // A tick number that went back (another engine's) is news as well.
    assert!(matches!(
        dog.observe(1, true, at(start, 7000)),
        Some(Change::Resumed(_))
    ));
}

#[test]
fn an_engine_that_has_stopped_is_not_stalled() {
    let start = Instant::now();
    let mut dog = Watchdog::default();
    // Its last snapshot stays the newest for good, and says so itself.
    assert_eq!(dog.observe(9, false, start), None);
    assert_eq!(dog.observe(9, false, at(start, 60_000)), None);
    assert!(!dog.stalled());
    // An engine that stalled and then died is stopped, not stalled, and
    // nothing says it came back.
    dog.observe(3, true, at(start, 60_000));
    assert_eq!(
        dog.observe(3, true, at(start, 63_000)),
        Some(Change::Stalled)
    );
    assert_eq!(dog.observe(3, false, at(start, 64_000)), None);
    assert!(!dog.stalled());
}

#[test]
fn a_clock_reading_from_before_is_no_stall_and_no_panic() {
    let start = Instant::now();
    let mut dog = Watchdog::default();
    dog.observe(4, true, at(start, 5000));
    // A reading older than the one the tick was first seen at counts as
    // no time passed.
    assert_eq!(dog.observe(4, true, start), None);
    assert!(!dog.stalled());
}

#[test]
fn each_change_reads_as_a_line_for_the_log() {
    let stalled = Change::Stalled.note();
    assert!(stalled.contains("stopped responding"), "{stalled}");
    assert!(stalled.contains("2 s"), "{stalled}");
    let resumed = Change::Resumed(Duration::from_millis(4500)).note();
    assert!(resumed.contains("responding again"), "{resumed}");
    assert!(resumed.contains("4.5 s"), "{resumed}");
}

#[test]
fn the_banner_says_what_to_do_in_the_operators_words() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .build_ui(|ui| {
            banner(ui);
            egui::CentralPanel::default().show(ui, |ui| ui.label("the console"));
        });
    h.run_steps(2);
    h.get_by_label(STALLED);
    // Above what is drawn after it.
    let banner = h.get_by_label(STALLED).rect();
    let console = h.get_by_label("the console").rect();
    assert!(banner.bottom() <= console.top(), "{banner:?} {console:?}");
    assert_eq!(
        STALLED,
        "The engine has stopped responding. Nothing new is going out. Quit and start again."
    );
}
