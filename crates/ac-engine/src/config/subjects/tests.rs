//! Tests for the `[subjects]` table and the window it gives a subject
//! without a tracker.

use super::*;

/// Whole seconds.
fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

#[test]
fn the_defaults_are_the_stores() {
    let d = StoreConfig::default();
    let c = SubjectSettings::default().to_store_config().unwrap();
    assert_eq!(c, d);
    assert_eq!(c.validate(), Ok(()));
}

#[test]
fn the_untracked_window_never_undercuts_lost_after() {
    let d = StoreConfig::default();
    assert!(d.lost_after < d.lost_after_untracked);
    // Raised past the store's untracked default, `lost_after_s` alone would
    // make an invalid store config.
    let settings = SubjectSettings {
        lost_after_s: 5.0,
        ..SubjectSettings::default()
    };
    let c = settings.to_store_config().unwrap();
    assert_eq!((c.lost_after, c.lost_after_untracked), (secs(5), secs(5)));
    assert_eq!(c.validate(), Ok(()));
    // Below it, the default stands.
    let settings = SubjectSettings {
        lost_after_s: 0.5,
        ..SubjectSettings::default()
    };
    let c = settings.to_store_config().unwrap();
    assert_eq!(c.lost_after_untracked, d.lost_after_untracked);
}

#[test]
fn durations_out_of_range_are_refused() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 86_401.0] {
        let lost = SubjectSettings {
            lost_after_s: bad,
            ..SubjectSettings::default()
        };
        assert!(lost.to_store_config().is_err(), "lost_after_s {bad}");
        let retire = SubjectSettings {
            retire_after_s: bad,
            ..SubjectSettings::default()
        };
        assert!(retire.to_store_config().is_err(), "retire_after_s {bad}");
    }
}

#[test]
fn reidentification_has_a_key_and_zero_turns_it_off() {
    let d = SubjectSettings::default();
    assert_eq!(d.reidentify_s, 4.0);
    assert_eq!(d.to_store_config().unwrap().reidentify_within, secs(4));
    let off = SubjectSettings {
        reidentify_s: 0.0,
        ..d
    };
    let c = off.to_store_config().unwrap();
    assert_eq!(c.reidentify_within, Duration::ZERO);
    assert_eq!(c.validate(), Ok(()));
    let short = SubjectSettings {
        reidentify_s: 1.5,
        ..d
    };
    assert_eq!(
        short.to_store_config().unwrap().reidentify_within,
        Duration::from_millis(1500)
    );
    for bad in [-0.1, f64::NAN, f64::INFINITY, 86_401.0] {
        let settings = SubjectSettings {
            reidentify_s: bad,
            ..d
        };
        let err = settings.to_store_config().unwrap_err().to_string();
        assert!(err.contains("subjects.reidentify_s"), "{bad}: {err}");
    }
    // The key parses from a studio file, and a typo next to it does not.
    let parsed: SubjectSettings = toml::from_str("reidentify_s = 0").unwrap();
    assert_eq!(parsed, off);
    assert!(toml::from_str::<SubjectSettings>("reidentify = 0").is_err());
}

#[test]
fn the_detection_gap_is_the_wait_for_the_next_request_plus_its_age() {
    // The defaults: asked every second, results up to two seconds old.
    assert_eq!(detection_gap(1.0, 2.0), Some(secs(4)));
    // A detector asked every four seconds.
    assert_eq!(detection_gap(4.0, 2.0), Some(secs(6)));
    // A slow one whose results may be five seconds old: the next request
    // waits for the last result, not for the interval.
    assert_eq!(detection_gap(1.0, 5.0), Some(secs(10)));
    assert_eq!(detection_gap(0.5, 0.25), Some(Duration::from_millis(750)));
}

#[test]
fn numbers_that_make_no_duration_give_no_gap() {
    // A rate of zero is an infinite interval.
    assert_eq!(detection_gap(f64::INFINITY, 2.0), None);
    assert_eq!(detection_gap(1.0, f64::NAN), None);
    assert_eq!(detection_gap(1.0, f64::INFINITY), None);
    assert_eq!(detection_gap(-1.0, -2.0), None);
    assert_eq!(detection_gap(1e300, 1.0), None);
    // An unusable interval alone leaves the result age to decide.
    assert_eq!(detection_gap(f64::NAN, 2.0), Some(secs(4)));
    assert_eq!(detection_gap(-1.0, 2.0), Some(secs(4)));
}

#[test]
fn the_window_is_the_largest_of_its_floors() {
    let base = secs(3);
    let d = DiscoverySettings::default();
    // Defaults: undetected 3 s, gap 4 s.
    assert_eq!(untracked_window(base, &d), secs(4));
    assert_eq!(
        untracked_window(secs(9), &d),
        secs(9),
        "the base is a floor"
    );
    let patient = DiscoverySettings {
        max_undetected_s: 30.0,
        ..d
    };
    assert_eq!(untracked_window(base, &patient), secs(30));
    let quick = DiscoverySettings {
        rate_hz: 5.0,
        max_result_age_s: 0.5,
        max_undetected_s: 1.0,
        ..d
    };
    assert_eq!(untracked_window(base, &quick), base);
    // Values that make no duration raise nothing.
    let broken = DiscoverySettings {
        rate_hz: 0.0,
        max_result_age_s: f64::NAN,
        max_undetected_s: -3.0,
        ..d
    };
    assert_eq!(untracked_window(base, &broken), base);
}
