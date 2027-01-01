//! The `framing` table: every key a positive number, but for the pace a
//! camera may carry, where zero is a setting (a camera that carries
//! nothing), and for what a camera may pick up, where zero is no cap.

use super::*;

/// [`MINIMAL`] with a `framing` table holding `line`, as read (not yet
/// checked).
fn framed(line: &str) -> Result<StudioConfig, String> {
    StudioConfig::parse(&format!("{MINIMAL}\n[framing]\n{line}\n"), false)
}

#[test]
fn a_config_that_says_nothing_has_a_camera_that_follows() {
    let c = minimal();
    assert_eq!(c.framing.max_follow_speed, 1.0);
    assert_eq!(c.framing, FramerConfig::default());
    // So has one whose framing table sets something else: a show file
    // written before cameras could follow.
    let older = framed("pan_half_life = 0.6").unwrap();
    older.validate().unwrap();
    assert_eq!(older.framing.pan_half_life, 0.6);
    assert_eq!(older.framing.max_follow_speed, 1.0);
}

#[test]
fn the_pace_a_camera_carries_is_set_in_the_framing_table() {
    // Any pace is taken, also one that is never carried: a step faster
    // than two crop widths a second is a leap of the box to the framer,
    // so nothing over 2 makes a camera faster.
    for (line, speed) in [
        ("max_follow_speed = 0.6", 0.6),
        ("max_follow_speed = 3", 3.0),
        ("max_follow_speed = 0", 0.0),
        ("max_follow_speed = 0.0", 0.0),
    ] {
        let c = framed(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        c.validate().unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(c.framing.max_follow_speed, speed, "{line}");
        // Nothing else in the table moved.
        let rest = FramerConfig {
            max_follow_speed: FramerConfig::default().max_follow_speed,
            ..c.framing
        };
        assert_eq!(rest, FramerConfig::default(), "{line}");
    }
}

#[test]
fn the_type_read_whole_without_the_key_follows_too() {
    // A show file's table is laid over the defaults, key by key. Whoever
    // reads the type itself from a record that has every key but this one
    // (written before cameras could follow) gets the same camera.
    // The same for the caps on what a camera picks up, which came later
    // still.
    let mut whole = serde_json::to_value(FramerConfig::default()).unwrap();
    let keys = whole.as_object_mut().unwrap();
    assert!(keys.remove("max_follow_speed").is_some());
    assert_eq!(keys.len(), 10);
    let read: FramerConfig = serde_json::from_value(whole.clone()).unwrap();
    assert_eq!(read, FramerConfig::default());
    assert_eq!(read.max_follow_speed, 1.0);
    let keys = whole.as_object_mut().unwrap();
    assert!(keys.remove("max_pan_accel").is_some());
    assert!(keys.remove("max_zoom_accel").is_some());
    assert_eq!(keys.len(), 8);
    let read: FramerConfig = serde_json::from_value(whole).unwrap();
    assert_eq!(read, FramerConfig::default());
    assert_eq!((read.max_pan_accel, read.max_zoom_accel), (2.5, 0.8));
}

#[test]
fn what_a_camera_may_pick_up_is_set_in_the_framing_table() {
    // A config that says nothing has cameras that start evenly, and so
    // has a show file from before there was a cap.
    let c = minimal();
    assert_eq!(
        (c.framing.max_pan_accel, c.framing.max_zoom_accel),
        (2.5, 0.8)
    );
    let older = framed("max_follow_speed = 0.6").unwrap();
    older.validate().unwrap();
    assert_eq!(
        (older.framing.max_pan_accel, older.framing.max_zoom_accel),
        (2.5, 0.8)
    );
    // Any cap is taken, and zero, which is none: the camera as it was.
    for (line, pan, zoom) in [
        ("max_pan_accel = 2", 2.0, 0.8),
        ("max_pan_accel = 1.25", 1.25, 0.8),
        ("max_pan_accel = 0.4", 0.4, 0.8),
        ("max_pan_accel = 0", 0.0, 0.8),
        ("max_zoom_accel = 0.25", 2.5, 0.25),
        ("max_zoom_accel = 0.0", 2.5, 0.0),
        ("max_pan_accel = 0\nmax_zoom_accel = 0", 0.0, 0.0),
    ] {
        let c = framed(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        c.validate().unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(
            (c.framing.max_pan_accel, c.framing.max_zoom_accel),
            (pan, zoom),
            "{line}"
        );
        // Nothing else in the table moved.
        let rest = FramerConfig {
            max_pan_accel: 2.5,
            max_zoom_accel: 0.8,
            ..c.framing
        };
        assert_eq!(rest, FramerConfig::default(), "{line}");
    }
}

#[test]
fn a_cap_under_zero_or_not_a_number_is_refused_by_name() {
    /// A way to set one framing key.
    type Set = fn(&mut FramerConfig, f64);
    let keys: [(&str, Set); 2] = [
        ("max_pan_accel", |f, v| f.max_pan_accel = v),
        ("max_zoom_accel", |f, v| f.max_zoom_accel = v),
    ];
    for (key, set) in keys {
        // From a file.
        for value in ["-0.1", "-1"] {
            let line = format!("{key} = {value}");
            let c = framed(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
            let msg = refused_for(&c, key);
            assert!(msg.contains("zero or a positive number"), "{line}: {msg}");
        }
        // A file cannot hold a number that is none, nor a word for one:
        // either is refused when read, by the key's name.
        for value in ["nan", "inf", "-inf", "+inf"] {
            let line = format!("{key} = {value}");
            let msg = framed(&line).expect_err(&line);
            let told = format!("`{key}` is given a number that is none");
            assert!(msg.contains(&told), "{line}: {msg}");
            assert!(msg.contains("[framing]"), "{line}: {msg}");
        }
        for (value, kind) in [("\"gently\"", "string \"gently\""), ("true", "boolean")] {
            let line = format!("{key} = {value}");
            let msg = framed(&line).expect_err(&line);
            assert!(
                msg.contains(&format!("`{key}`: invalid type")),
                "{line}: {msg}"
            );
            assert!(msg.contains(kind) && msg.contains("f64"), "{line}: {msg}");
        }
        // A config put together in the program can, and is refused: zero
        // is the one way to say that there is no cap.
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e-9] {
            let mut c = minimal();
            set(&mut c.framing, value);
            let msg = refused_for(&c, key);
            assert!(msg.contains("zero or a positive number"), "{value}: {msg}");
        }
        let mut c = minimal();
        set(&mut c.framing, f64::MIN_POSITIVE);
        c.validate().unwrap();
    }
    // A misspelt key is no setting, and is named.
    let msg = framed("max_pan_acel = 1.0").unwrap_err();
    assert!(msg.contains("unknown field `max_pan_acel`"), "{msg}");
    // Of two values of the wrong kind the first is the one named; a
    // value of the right kind beside one of the wrong kind is not; and a
    // whole number is a number.
    let msg = framed("max_zoom_accel = \"b\"\nmax_pan_accel = \"a\"").unwrap_err();
    assert!(msg.contains("`max_pan_accel`: invalid type"), "{msg}");
    let msg = framed("max_pan_accel = 1.0\nmax_zoom_accel = \"b\"").unwrap_err();
    assert!(msg.contains("`max_zoom_accel`: invalid type"), "{msg}");
    assert!(!msg.contains("`max_pan_accel`"), "{msg}");
    framed("max_pan_accel = 3").unwrap().validate().unwrap();
}

/// Asserts that `c` is refused for its framing key `key`, and returns the
/// message.
fn refused_for(c: &StudioConfig, key: &str) -> String {
    match c.validate() {
        Err(ConfigError::Invalid(msg)) => {
            assert!(msg.contains(&format!("framing.{key}")), "{msg}");
            msg
        }
        other => panic!("{key}: expected invalid, got {other:?}"),
    }
}

#[test]
fn a_pace_under_zero_or_not_a_number_is_refused_by_name() {
    // From a file.
    for line in ["max_follow_speed = -0.1", "max_follow_speed = -1"] {
        let c = framed(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        let msg = refused_for(&c, "max_follow_speed");
        assert!(msg.contains("zero or a positive number"), "{line}: {msg}");
    }
    // A file cannot hold a number that is none (it is refused when read,
    // like a word for the number and a misspelt key), but a config put
    // together in the program can.
    for line in [
        "max_follow_speed = nan",
        "max_follow_speed = inf",
        "max_follow_speed = -inf",
        "max_follow_speed = \"fast\"",
        "max_folow_speed = 1.0",
    ] {
        assert!(framed(line).is_err(), "{line}");
    }
    for speed in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1e-9] {
        let mut c = minimal();
        c.framing.max_follow_speed = speed;
        let msg = refused_for(&c, "max_follow_speed");
        assert!(msg.contains("zero or a positive number"), "{speed}: {msg}");
    }
    // The smallest pace there is, is one.
    let mut c = minimal();
    c.framing.max_follow_speed = f64::MIN_POSITIVE;
    c.validate().unwrap();
}

#[test]
fn zero_is_refused_for_every_other_framing_key() {
    /// A way to set one framing key.
    type Set = fn(&mut FramerConfig, f64);
    let keys: [(&str, Set); 8] = [
        ("pan_half_life", |f, v| f.pan_half_life = v),
        ("zoom_half_life", |f, v| f.zoom_half_life = v),
        ("max_pan_speed", |f, v| f.max_pan_speed = v),
        ("max_zoom_speed", |f, v| f.max_zoom_speed = v),
        ("dead_zone_x", |f, v| f.dead_zone_x = v),
        ("dead_zone_y", |f, v| f.dead_zone_y = v),
        ("dead_zone_zoom", |f, v| f.dead_zone_zoom = v),
        ("head_half_life", |f, v| f.head_half_life = v),
    ];
    for (key, set) in keys {
        for value in ["0", "0.0", "-0.5"] {
            let line = format!("{key} = {value}");
            let c = framed(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
            let msg = refused_for(&c, key);
            assert!(msg.contains("a positive number"), "{line}: {msg}");
        }
        for value in [0.0, -0.5, f64::NAN, f64::INFINITY] {
            let mut c = minimal();
            set(&mut c.framing, value);
            refused_for(&c, key);
        }
    }
}
