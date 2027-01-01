//! The `ignore` list of a source entry: how a studio file writes the areas
//! of a picture to ignore, what is refused and with which words, and that
//! a file without the key reads and writes as it always did.

use super::*;
use ac_core::{AreaError, IgnoredAreas, Rect};

/// [`MINIMAL`] with `ignore = <list>` in its source table.
fn with_ignore(list: &str) -> String {
    let marked = MINIMAL.replace("fps = 30\n", &format!("fps = 30\nignore = {list}\n"));
    assert_ne!(marked, MINIMAL, "the key went in");
    marked
}

/// The problems of [`MINIMAL`] with `ignore = <list>`.
fn problems(list: &str) -> Vec<String> {
    StudioConfig::parse(&with_ignore(list), false)
        .unwrap()
        .problems()
}

#[test]
fn a_source_reads_the_areas_it_ignores() {
    let text = with_ignore(
        "[{ x = 0.0, y = 0.6, w = 1.0, h = 0.4 }, { x = 0.7, y = 0, w = 0.3, h = 0.25 }]",
    );
    let c = StudioConfig::parse(&text, false).unwrap();
    c.validate().unwrap();
    let written = [
        Rect::new(0.0, 0.6, 1.0, 0.4),
        Rect::new(0.7, 0.0, 0.3, 0.25),
    ];
    assert_eq!(c.sources[0].ignore, written, "in the order written");
    let areas = c.sources[0].ignored_areas().unwrap();
    assert_eq!(areas.rects(), &written);
    assert!(areas.ignores(&Rect::new(0.4, 0.7, 0.1, 0.2)));
    assert!(!areas.ignores(&Rect::new(0.4, 0.2, 0.1, 0.3)));
}

#[test]
fn a_file_without_the_key_ignores_nothing_and_writes_none() {
    let c = minimal();
    assert!(c.sources[0].ignore.is_empty());
    assert_eq!(c.sources[0].ignored_areas(), Ok(IgnoredAreas::default()));
    let text = toml::to_string(&c).unwrap();
    assert!(!text.contains("ignore"), "{text}");
    // An empty list is none either, read or written.
    let empty = StudioConfig::parse(&with_ignore("[]"), false).unwrap();
    assert_eq!(empty, c);
    assert!(!toml::to_string(&empty).unwrap().contains("ignore"));
}

#[test]
fn the_areas_survive_being_written_and_read_again() {
    let text = with_ignore(
        "[{ x = 0.125, y = 0.5, w = 0.75, h = 0.5 }, { x = 0.0, y = 0.0, w = 0.25, h = 0.25 }]",
    );
    let c = StudioConfig::parse(&text, false).unwrap();
    let toml = toml::to_string(&c).unwrap();
    assert!(toml.contains("ignore"), "{toml}");
    assert_eq!(StudioConfig::parse(&toml, false).unwrap(), c, "{toml}");
    let json = serde_json::to_string(&c).unwrap();
    assert_eq!(StudioConfig::parse(&json, true).unwrap(), c, "{json}");
    // A source that comes after one with areas keeps its own keys: the
    // list is written inside its source's table and ends with it.
    let mut two = c.clone();
    two.sources.push(SourceEntry {
        id: "side".into(),
        name: Some("Side".into()),
        ignore: Vec::new(),
        input: two.sources[0].input.clone(),
    });
    let toml = toml::to_string(&two).unwrap();
    let back = StudioConfig::parse(&toml, false).unwrap();
    assert_eq!(back, two, "{toml}");
    assert_eq!(back.sources[0].ignore.len(), 2);
    assert!(back.sources[1].ignore.is_empty());
}

#[test]
fn json_writes_the_same_list() {
    let text = r#"{"sources": [{"id": "s", "kind": "synthetic", "width": 64, "height": 36,
        "fps": 30, "ignore": [{"x": 0, "y": 0.5, "w": 1, "h": 0.5}]}]}"#;
    let c = StudioConfig::parse(text, true).unwrap();
    assert_eq!(c.sources[0].ignore, [Rect::new(0.0, 0.5, 1.0, 0.5)]);
    c.validate().unwrap();
}

#[test]
fn a_rectangle_is_its_four_numbers_and_nothing_else() {
    let err = |list: &str| StudioConfig::parse(&with_ignore(list), false).unwrap_err();
    let extra = err(r#"[{ x = 0, y = 0, w = 1, h = 0.4, note = "crowd" }]"#);
    assert!(extra.contains("unknown field `note`"), "{extra}");
    let misspelt = err("[{ x = 0, y = 0, width = 1, h = 0.4 }]");
    assert!(misspelt.contains("unknown field `width`"), "{misspelt}");
    for (key, list) in [
        ("x", "[{ y = 0, w = 1, h = 0.4 }]"),
        ("y", "[{ x = 0, w = 1, h = 0.4 }]"),
        ("w", "[{ x = 0, y = 0, h = 0.4 }]"),
        ("h", "[{ x = 0, y = 0, w = 1 }]"),
    ] {
        let missing = err(list);
        assert!(
            missing.contains(&format!("missing field `{key}`")),
            "{missing}"
        );
    }
    // Not a list, and a number that is none.
    assert!(err(r#""the audience""#).contains("invalid type"));
    assert!(err("{ x = 0, y = 0, w = 1, h = 0.4 }").contains("invalid type"));
    assert!(err(r#"[{ x = "left", y = 0, w = 1, h = 0.4 }]"#).contains("invalid type"));
}

#[test]
fn a_misspelt_key_is_refused_like_any_unknown_key_of_a_source() {
    let text = MINIMAL.replace(
        "fps = 30\n",
        "fps = 30\nignored = [{ x = 0, y = 0, w = 1, h = 0.4 }]\n",
    );
    let err = StudioConfig::parse(&text, false).unwrap_err();
    assert!(err.contains("unknown field `ignored`"), "{err}");
}

#[test]
fn a_list_that_is_no_list_of_areas_is_a_problem_that_names_its_source() {
    assert!(problems("[{ x = 0, y = 0.6, w = 1, h = 0.4 }]").is_empty());
    for (list, why) in [
        (
            "[{ x = 0, y = 0.6, w = 1, h = 0.4 }, { x = 0.2, y = 0.2, w = 0, h = 0.4 }]",
            "area 2 needs a width and a height above 0",
        ),
        (
            "[{ x = 0, y = 0.6, w = 1, h = -0.4 }]",
            "area 1 needs a width and a height above 0",
        ),
        (
            "[{ x = 1.5, y = 0.6, w = 0.2, h = 0.4 }]",
            "area 1 lies outside the picture (0 to 1 on both axes)",
        ),
        (
            "[{ x = 0, y = 0.6, w = nan, h = 0.4 }]",
            "area 1 has a number that is none",
        ),
        (
            "[{ x = 0, y = -inf, w = 1, h = 0.4 }]",
            "area 1 has a number that is none",
        ),
    ] {
        assert_eq!(
            problems(list),
            [format!(r#"source "stage": ignore: {why}"#)],
            "{list}"
        );
    }
    let one = "{ x = 0, y = 0.6, w = 1, h = 0.4 }";
    let nine = format!("[{}]", [one; 9].join(", "));
    assert_eq!(
        problems(&nine),
        [r#"source "stage": ignore: 9 areas, at most 8 allowed"#]
    );
    let eight = format!("[{}]", [one; 8].join(", "));
    assert!(problems(&eight).is_empty(), "eight are allowed");
    // The first problem is what a load reports.
    let c = StudioConfig::parse(&with_ignore(&nine), false).unwrap();
    let ConfigError::Invalid(msg) = c.validate().unwrap_err() else {
        panic!("an invalid config");
    };
    assert_eq!(msg, r#"source "stage": ignore: 9 areas, at most 8 allowed"#);
    assert_eq!(
        c.sources[0].ignored_areas(),
        Err(AreaError::TooMany { given: 9, max: 8 })
    );
}

#[test]
fn each_source_has_its_own_areas_and_its_own_problems() {
    let text = format!(
        "{MINIMAL}ignore = [{{ x = 0, y = 0.6, w = 1, h = 0.4 }}]\n\n[[sources]]\nid = \"side\"\n\
         kind = \"synthetic\"\nwidth = 640\nheight = 360\nfps = 30\n\
         ignore = [{{ x = 0, y = 0, w = 0.5, h = 0 }}]\n\n[[sources]]\nid = \"back\"\n\
         kind = \"synthetic\"\nwidth = 640\nheight = 360\nfps = 30\n"
    );
    let c = StudioConfig::parse(&text, false).unwrap();
    assert_eq!(c.sources[0].ignore, [Rect::new(0.0, 0.6, 1.0, 0.4)]);
    assert!(c.sources[2].ignore.is_empty());
    assert_eq!(
        c.problems(),
        [r#"source "side": ignore: area 1 needs a width and a height above 0"#]
    );
}

#[test]
fn the_line_the_example_studio_comments_out_is_a_list_that_loads() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../config/file-source.example.toml");
    let text = std::fs::read_to_string(path).unwrap();
    let line = "# ignore = [{ x = 0.0, y = 0.8, w = 1.0, h = 0.2 }]\n";
    assert_eq!(
        text.matches(line).count(),
        1,
        "the example names the key once"
    );
    let on = text.replace(line, line.trim_start_matches("# "));
    let c = StudioConfig::parse(&on, false).unwrap();
    assert_eq!(c.sources[0].ignore, [Rect::new(0.0, 0.8, 1.0, 0.2)]);
    assert_eq!(c.problems(), Vec::<String>::new());
    assert_eq!(
        StudioConfig::parse(&text, false).unwrap().sources[0].ignore,
        []
    );
}
