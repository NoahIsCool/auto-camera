//! Tests for OWLv2's `tiles` key as part of a studio: what it takes, what a
//! file without it means, the error for anything else, and that it is
//! written back as it was read.

use ac_vision::owl::tiles::Tiling;

use super::*;

/// [`MINIMAL`] with an OWL detector section holding `keys`.
fn owl(keys: &str) -> Result<StudioConfig, String> {
    let table = "[detector]\nkind = \"owl\"\nmodel = \"m.onnx\"\ntokenizer = \"t.json\"";
    StudioConfig::parse(&format!("{MINIMAL}\n{table}\n{keys}\n"), false)
}

/// The `tiles` setting of the OWL detector of `c`.
fn tiles(c: &StudioConfig) -> Option<Tiling> {
    match &c.detector {
        DetectorSettings::Owl { tiles, .. } => *tiles,
        other => panic!("not OWL: {other:?}"),
    }
}

#[test]
fn tiles_are_auto_or_off_and_unset_in_a_file_without_the_key() {
    // A studio file written before the key existed sets nothing, which the
    // detector takes as its default: auto.
    let unset = owl("").unwrap();
    assert_eq!(tiles(&unset), None);
    assert_eq!(Tiling::default(), Tiling::Auto);
    let auto = owl("tiles = \"auto\"").unwrap();
    assert_eq!(tiles(&auto), Some(Tiling::Auto));
    let off = owl("tiles = \"off\"").unwrap();
    assert_eq!(tiles(&off), Some(Tiling::Off));
    // The key changes nothing else of the detector, and all three are
    // valid.
    for c in [&unset, &auto, &off] {
        assert!(c.detector.problems().is_empty(), "{:?}", c.detector);
        assert_eq!(c.detector.score_floor(), unset.detector.score_floor());
    }
    // It reads the same beside the other keys, wherever it stands.
    let full = owl("tiles = \"off\"\ninput_size = 1008\nuse_coreml = false").unwrap();
    assert_eq!(tiles(&full), Some(Tiling::Off));
    assert!(matches!(
        full.detector,
        DetectorSettings::Owl {
            input_size: Some(1008),
            use_coreml: Some(false),
            ..
        }
    ));
}

#[test]
fn only_owl_with_its_tiles_not_turned_off_looks_at_tiles() {
    // A file without the key reads as auto, so its passes look at tiles.
    assert!(owl("").unwrap().detector.looks_at_tiles());
    assert!(owl("tiles = \"auto\"").unwrap().detector.looks_at_tiles());
    assert!(!owl("tiles = \"off\"").unwrap().detector.looks_at_tiles());
    // The other kinds have no tiles to look at.
    let sidecar = DetectorSettings::Sidecar(crate::config::SidecarSettings::new(["sam"]));
    for other in [
        DetectorSettings::None,
        DetectorSettings::Synthetic { score: 0.9 },
        sidecar,
    ] {
        assert!(!other.looks_at_tiles(), "{other:?}");
    }
}

#[test]
fn any_other_value_is_an_error_naming_the_key() {
    let bad = [
        ("tiles = \"on\"", "not \"on\""),
        ("tiles = \"Auto\"", "not \"Auto\""),
        ("tiles = \"\"", "not \"\""),
        ("tiles = \"2x1\"", "not \"2x1\""),
        ("tiles = true", "not true"),
        ("tiles = false", "not false"),
        ("tiles = 2", "not 2"),
        ("tiles = [\"auto\"]", "not [\"auto\"]"),
    ];
    for (keys, found) in bad {
        let err = owl(keys).unwrap_err();
        assert!(
            err.contains("detector.tiles must be \"auto\" or \"off\"") && err.contains(found),
            "{keys}: {err}"
        );
    }
    // A misspelt key is a typo like any other.
    let err = owl("tile = \"off\"").unwrap_err();
    assert!(err.contains("unknown field `tile`"), "{err}");
    assert!(err.contains("`tiles`"), "the error lists the key: {err}");
}

#[test]
fn only_owl_has_tiles() {
    let with_tiles = |kind: &str| {
        let text = format!("{MINIMAL}\n[detector]\n{kind}\ntiles = \"off\"\n");
        StudioConfig::parse(&text, false)
    };
    for kind in [
        "kind = \"synthetic\"",
        "kind = \"sidecar\"\ncommand = [\"sam\"]",
    ] {
        let err = with_tiles(kind).unwrap_err();
        assert!(err.contains("unknown field `tiles`"), "{kind}: {err}");
    }
    // No detector reads no key at all, this one included.
    let none = with_tiles("kind = \"none\"").unwrap();
    assert_eq!(none.detector, DetectorSettings::None);
}

#[test]
fn tiles_read_from_json_too() {
    let json = |tiles: &str| {
        let text = format!(
            r#"{{"sources": [{{"id": "a", "kind": "synthetic", "width": 64, "height": 36, "fps": 25}}],
                "detector": {{"kind": "owl", "model": "m.onnx", "tokenizer": "t.json"{tiles}}}}}"#
        );
        StudioConfig::parse(&text, true)
    };
    assert_eq!(tiles(&json("").unwrap()), None);
    assert_eq!(tiles(&json(r#", "tiles": null"#).unwrap()), None);
    assert_eq!(
        tiles(&json(r#", "tiles": "auto""#).unwrap()),
        Some(Tiling::Auto)
    );
    assert_eq!(
        tiles(&json(r#", "tiles": "off""#).unwrap()),
        Some(Tiling::Off)
    );
    let err = json(r#", "tiles": "sometimes""#).unwrap_err();
    assert!(
        err.contains("detector.tiles must be \"auto\" or \"off\", not \"sometimes\""),
        "{err}"
    );
    let err = json(r#", "tiles": {"mode": "off"}"#).unwrap_err();
    assert!(err.contains("detector.tiles must be"), "{err}");
}

#[test]
fn tiles_round_trip_through_toml_and_json() {
    for keys in ["", "tiles = \"auto\"", "tiles = \"off\""] {
        let c = owl(keys).unwrap();
        let text = toml::to_string(&c).unwrap();
        // Written as it was read: a key that was not set is not written.
        assert_eq!(
            text.contains("tiles"),
            !keys.is_empty(),
            "{keys:?} wrote {text}"
        );
        if !keys.is_empty() {
            assert!(text.contains(keys), "{keys:?} wrote {text}");
        }
        assert_eq!(StudioConfig::parse(&text, false).unwrap(), c, "{keys:?}");
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(StudioConfig::parse(&json, true).unwrap(), c, "{keys:?}");
    }
}
