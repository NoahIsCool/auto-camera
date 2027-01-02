//! Tests of the `ignore` key as the window writes it: which lines change,
//! which stay, and that the engine reads back what was written.

use ac_engine::StudioConfig;

use super::*;

/// A studio with two cameras, comments to keep and a list on the second.
const STUDIO: &str = r#"# My church.
schema = 1

# The stage camera.
[[sources]]
id = "stage"
name = "Stage"
kind = "capture"
unique_id = "0xAA"
height = 1080
fps = 30
width = 1920 # tuned

[[sources]]
id = "side"
kind = "capture"
unique_id = "0xBB"
width = 1280
height = 720
fps = 30
# The screen on the left.
ignore = [{ x = 0.0, y = 0.1, w = 0.25, h = 0.3 }] # measured in May

# Keep this query.
[[queries]]
name = "Speaker"
prompt = "a person"

[detector]
kind = "none"
"#;

/// The areas of one source, as [`areas_text`] takes them.
fn of(id: &str, rects: &[Rect]) -> (SourceId, Vec<Rect>) {
    (SourceId(id.into()), rects.to_vec())
}

/// The areas the source `id` of the studio `text` ignores, as the engine
/// reads the file.
fn read(text: &str, id: &str) -> Vec<Rect> {
    let config = StudioConfig::parse(text, false).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let source = config.sources.iter().find(|s| s.id == id);
    source
        .unwrap_or_else(|| panic!("no {id}\n{text}"))
        .ignore
        .clone()
}

/// The lines only `before` has and the lines only `after` has, in order.
fn diff(before: &str, after: &str) -> (Vec<String>, Vec<String>) {
    let only = |a: &str, b: &str| -> Vec<String> {
        let mut rest: Vec<&str> = b.lines().collect();
        let mut out = Vec::new();
        for line in a.lines() {
            match rest.iter().position(|l| *l == line) {
                Some(at) => {
                    rest.remove(at);
                }
                None => out.push(line.to_owned()),
            }
        }
        out
    };
    (only(before, after), only(after, before))
}

#[test]
fn one_area_is_one_new_line_in_its_source_s_table() {
    let area = Rect::new(0.0, 0.8, 1.0, 0.2);
    let text = areas_text(STUDIO, &[of("stage", &[area])]).unwrap();
    let (gone, new) = diff(STUDIO, &text);
    assert_eq!(gone, Vec::<String>::new(), "{text}");
    assert_eq!(new, ["ignore = [{ x = 0.0, y = 0.8, w = 1.0, h = 0.2 }]"]);
    // In the table of the source that was named: after its last key and
    // before the next table.
    let at = text.find("ignore = [{ x = 0.0, y = 0.8").unwrap();
    assert!(text.find("width = 1920 # tuned").unwrap() < at, "{text}");
    assert!(at < text.find("id = \"side\"").unwrap(), "{text}");
    assert_eq!(read(&text, "stage"), [area]);
    // The other source keeps its list, with its comments.
    assert_eq!(read(&text, "side"), [Rect::new(0.0, 0.1, 0.25, 0.3)]);
}

#[test]
fn several_areas_get_a_line_each_and_read_back_as_given() {
    let areas = [
        Rect::new(0.0, 0.8, 1.0, 0.2),
        Rect::new(0.625, 0.05, 0.3, 0.3),
        Rect::new(0.123, 0.456, 0.001, 0.789),
    ];
    let text = areas_text(STUDIO, &[of("stage", &areas)]).unwrap();
    let (gone, new) = diff(STUDIO, &text);
    assert_eq!(gone, Vec::<String>::new(), "{text}");
    assert_eq!(
        new,
        [
            "ignore = [",
            "  { x = 0.0, y = 0.8, w = 1.0, h = 0.2 },",
            "  { x = 0.625, y = 0.05, w = 0.3, h = 0.3 },",
            "  { x = 0.123, y = 0.456, w = 0.001, h = 0.789 },",
            "]",
        ]
    );
    assert_eq!(read(&text, "stage"), areas);
    // Written again it is the same text, and two lists go in one call.
    let again = areas_text(&text, &[of("stage", &areas)]).unwrap();
    assert_eq!(again, text);
    let both = areas_text(STUDIO, &[of("stage", &areas[..2]), of("side", &areas[2..])]).unwrap();
    assert_eq!(read(&both, "stage"), areas[..2]);
    assert_eq!(read(&both, "side"), areas[2..]);
}

#[test]
fn a_changed_list_is_rewritten_in_place_under_its_comment() {
    let area = Rect::new(0.5, 0.5, 0.25, 0.25);
    let text = areas_text(STUDIO, &[of("side", &[area])]).unwrap();
    let (gone, new) = diff(STUDIO, &text);
    assert_eq!(
        gone,
        ["ignore = [{ x = 0.0, y = 0.1, w = 0.25, h = 0.3 }] # measured in May"]
    );
    // The comment after the old list stays with the key.
    assert_eq!(
        new,
        ["ignore = [{ x = 0.5, y = 0.5, w = 0.25, h = 0.25 }] # measured in May"]
    );
    assert!(
        text.contains("# The screen on the left.\nignore = [{ x = 0.5"),
        "{text}"
    );
    assert_eq!(read(&text, "side"), [area]);
    assert_eq!(read(&text, "stage"), []);
}

#[test]
fn an_emptied_list_takes_its_key_away_unless_comments_stand_above_it() {
    // A key as the window writes it has nothing above it: emptied, the
    // file reads as it did before the key was written.
    let floor = Rect::new(0.0, 0.8, 1.0, 0.2);
    let marked = areas_text(STUDIO, &[of("stage", &[floor])]).unwrap();
    assert_ne!(marked, STUDIO);
    assert_eq!(areas_text(&marked, &[of("stage", &[])]).unwrap(), STUDIO);
    let two = areas_text(STUDIO, &[of("stage", &[floor, floor])]).unwrap();
    assert_eq!(areas_text(&two, &[of("stage", &[])]).unwrap(), STUDIO);
    // A key under comment lines keeps its place, with an empty list:
    // in the document those lines are the key's and would go with it.
    let text = areas_text(STUDIO, &[of("side", &[])]).unwrap();
    let (gone, new) = diff(STUDIO, &text);
    assert_eq!(
        gone,
        ["ignore = [{ x = 0.0, y = 0.1, w = 0.25, h = 0.3 }] # measured in May"]
    );
    assert_eq!(new, ["ignore = [] # measured in May"], "{text}");
    assert!(
        text.contains("# The screen on the left.\nignore = []"),
        "{text}"
    );
    assert_eq!(read(&text, "side"), []);
    // Emptied again, nothing is written; marked again, the list stands
    // under the same comment.
    assert_eq!(areas_text(&text, &[of("side", &[])]).unwrap(), text);
    let again = areas_text(&text, &[of("side", &[floor])]).unwrap();
    assert!(
        again.contains("# The screen on the left.\nignore = [{ x = 0.0, y = 0.8"),
        "{again}"
    );
    assert_eq!(read(&again, "side"), [floor]);
    // As in the example file: settings commented out above the key,
    // which have nothing to do with areas, are not lost with it.
    let example = "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n\
                   # Start at half a minute:\n# start_s = 30.0\n\n\
                   # Leave out parts of the picture.\n\
                   ignore = [{ x = 0.0, y = 0.8, w = 1.0, h = 0.2 }]\n";
    assert_eq!(read(example, "a"), [floor]);
    let emptied = areas_text(example, &[of("a", &[])]).unwrap();
    let list = "ignore = [{ x = 0.0, y = 0.8, w = 1.0, h = 0.2 }]";
    assert_eq!(emptied, example.replace(list, "ignore = []"));
    assert_eq!(read(&emptied, "a"), []);
    // A source that ignores nothing is not written to at all.
    assert_eq!(areas_text(STUDIO, &[of("stage", &[])]).unwrap(), STUDIO);
    assert_eq!(areas_text(STUDIO, &[]).unwrap(), STUDIO);
}

#[test]
fn a_list_that_did_not_change_leaves_the_text_byte_for_byte() {
    let kept = [Rect::new(0.0, 0.1, 0.25, 0.3)];
    assert_eq!(areas_text(STUDIO, &[of("side", &kept)]).unwrap(), STUDIO);
    // However the file spells it: other spacing, whole numbers, a line
    // each, a comment inside, tables of its own.
    let spellings = [
        "ignore = [{x=0,y=0.5,w=1,h=0.5}]",
        "ignore = [\n  { h = 0.5, w = 1.0, x = 0.0, y = 0.5 }, # the audience\n]",
    ];
    let wanted = [Rect::new(0.0, 0.5, 1.0, 0.5)];
    for spelling in spellings {
        let text =
            format!("[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n{spelling}\n");
        assert_eq!(read(&text, "a"), wanted, "{text}");
        assert_eq!(areas_text(&text, &[of("a", &wanted)]).unwrap(), text);
    }
    let tables = "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n\n[[sources.ignore]]\nx = 0.0\ny = 0.5\n\
                  w = 1.0\nh = 0.5\n";
    assert_eq!(read(tables, "a"), wanted);
    assert_eq!(areas_text(tables, &[of("a", &wanted)]).unwrap(), tables);
    // Another list replaces those tables with the key, written as the
    // window writes a new key, and the file reads as the new list.
    let other = [Rect::new(0.5, 0.0, 0.5, 1.0)];
    let text = areas_text(tables, &[of("a", &other)]).unwrap();
    assert!(!text.contains("[[sources.ignore]]"), "{text}");
    assert!(
        text.contains("\nignore = [{ x = 0.5, y = 0.0, w = 0.5, h = 1.0 }]\n"),
        "{text}"
    );
    assert_eq!(read(&text, "a"), other);
    // An emptied one takes the tables away, and what stood above them.
    let noted = tables.replace("[[sources.ignore]]", "# The audience.\n[[sources.ignore]]");
    assert_eq!(read(&noted, "a"), wanted);
    let text = areas_text(&noted, &[of("a", &[])]).unwrap();
    assert!(!text.contains("ignore"), "{text}");
    assert_eq!(read(&text, "a"), []);
    assert!(text.starts_with("[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n"));
}

#[test]
fn a_file_with_windows_line_ends_reads_the_same_after_a_change() {
    // What prints the document ends its lines the Unix way: the first
    // change from the window turns the file's line ends, and nothing
    // else about it.
    let windows = STUDIO.replace('\n', "\r\n");
    let area = Rect::new(0.5, 0.5, 0.25, 0.25);
    let text = areas_text(&windows, &[of("stage", &[area])]).unwrap();
    assert!(!text.contains('\r'), "{text:?}");
    assert_eq!(text, areas_text(STUDIO, &[of("stage", &[area])]).unwrap());
    assert_eq!(read(&text, "stage"), [area]);
    // A file that is not changed keeps them.
    assert_eq!(areas_text(&windows, &[]).unwrap(), windows);
    let kept = [Rect::new(0.0, 0.1, 0.25, 0.3)];
    assert_eq!(areas_text(&windows, &[of("side", &kept)]).unwrap(), windows);
}

#[test]
fn a_list_that_cannot_be_read_is_replaced() {
    // An entry with a key too many, and a key that is no list: the engine
    // would refuse both, and the window's list takes their place.
    let wanted = [Rect::new(0.0, 0.5, 1.0, 0.5)];
    for spelling in [
        "ignore = [{ x = 0.0, y = 0.5, w = 1.0, h = 0.5, note = \"audience\" }]",
        "ignore = [{ x = 0.0, y = 0.5, w = 1.0 }]",
        "ignore = [{ x = \"0\", y = 0.5, w = 1.0, h = 0.5 }]",
        "ignore = [[0.0, 0.5, 1.0, 0.5]]",
        "ignore = \"the audience\"",
    ] {
        let text =
            format!("[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n{spelling}\n");
        let out = areas_text(&text, &[of("a", &wanted)]).unwrap();
        assert_eq!(read(&out, "a"), wanted, "{out}");
        assert_eq!(
            out,
            "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\nignore = [{ x = 0.0, y = 0.5, \
             w = 1.0, h = 0.5 }]\n"
        );
    }
}

#[test]
fn sources_written_on_one_line_keep_their_line() {
    let text = "sources = [{ id = \"a\", kind = \"file\", path = \"a.mp4\" }, { id = \"b\", kind = \
                \"file\", path = \"b.mp4\" }]\n";
    let areas = [Rect::new(0.0, 0.0, 0.5, 0.5), Rect::new(0.5, 0.5, 0.5, 0.5)];
    let out = areas_text(text, &[of("b", &areas)]).unwrap();
    assert_eq!(out.lines().count(), 1, "{out}");
    assert_eq!(read(&out, "b"), areas);
    assert_eq!(read(&out, "a"), []);
    let cleared = areas_text(&out, &[of("b", &[])]).unwrap();
    assert_eq!(read(&cleared, "b"), []);
    assert_eq!(cleared.lines().count(), 1, "{cleared}");
}

#[test]
fn a_source_the_file_does_not_have_changes_nothing() {
    let area = [Rect::new(0.0, 0.8, 1.0, 0.2)];
    assert_eq!(
        areas_text(STUDIO, &[of("balcony", &area)]),
        Err("the studio file has no source \"balcony\"".into())
    );
    // Not even for the source named before it.
    assert_eq!(
        areas_text(STUDIO, &[of("stage", &area), of("balcony", &area)]),
        Err("the studio file has no source \"balcony\"".into())
    );
    for text in [
        "schema = 1\n",
        "sources = 3\n",
        "[sources]\nid = \"stage\"\n",
    ] {
        assert_eq!(
            areas_text(text, &[of("stage", &area)]),
            Err("the studio file has no source \"stage\"".into()),
            "{text}"
        );
    }
    // An id is matched whole and as written.
    assert!(areas_text(STUDIO, &[of("Stage", &area)]).is_err());
    assert!(areas_text(STUDIO, &[of("stag", &area)]).is_err());
}

#[test]
fn text_that_is_no_toml_is_refused_without_quoting_it() {
    let text = "[[sources]]\nid = \"a\"\n[output]\nrtmp_url = rtmp://host/live/secret-key\n";
    let error = areas_text(text, &[of("a", &[])]).unwrap_err();
    assert!(
        error.starts_with("the studio file is not valid TOML (line 4: "),
        "{error}"
    );
    assert!(!error.contains("secret-key"), "{error}");
}
