//! Confidences beside a record: the table, the line written with them and
//! the text read back.

use ac_core::{QueryId, Rect, TrackState};

use super::*;
use crate::trace::tests::record;
use crate::trace::{SourceTrace, parse_trace};

/// The source of [`record`]'s subjects.
fn cam() -> SourceId {
    SourceId("cam".into())
}

/// [`record`]'s tick.
const TICK: u64 = 7;

#[test]
fn a_table_keeps_one_confidence_per_tick_source_and_subject() {
    let mut table = Confidences::new();
    assert!(table.is_empty());
    assert_eq!(table.of(TICK, &cam(), SubjectId(1)), None);
    table.set(TICK, &cam(), SubjectId(1), 0.25);
    table.set(TICK, &cam(), SubjectId(4), 0.75);
    table.set(TICK + 1, &cam(), SubjectId(1), 1.0);
    table.set(TICK, &SourceId("side".into()), SubjectId(1), 0.5);
    assert!(!table.is_empty());
    assert_eq!(table.of(TICK, &cam(), SubjectId(1)), Some(0.25));
    assert_eq!(table.of(TICK, &cam(), SubjectId(4)), Some(0.75));
    assert_eq!(table.of(TICK + 1, &cam(), SubjectId(1)), Some(1.0));
    assert_eq!(
        table.of(TICK, &SourceId("side".into()), SubjectId(1)),
        Some(0.5)
    );
    // Another tick, source or subject has none.
    assert_eq!(table.of(TICK + 2, &cam(), SubjectId(1)), None);
    assert_eq!(table.of(TICK + 1, &cam(), SubjectId(4)), None);
    assert_eq!(
        table.of(TICK, &SourceId("wings".into()), SubjectId(1)),
        None
    );
    // Set again, it is replaced, not kept twice.
    table.set(TICK, &cam(), SubjectId(1), 0.5);
    assert_eq!(table.of(TICK, &cam(), SubjectId(1)), Some(0.5));
    let mut same = Confidences::new();
    same.set(TICK, &cam(), SubjectId(1), 0.5);
    same.set(TICK, &cam(), SubjectId(4), 0.75);
    same.set(TICK + 1, &cam(), SubjectId(1), 1.0);
    same.set(TICK, &SourceId("side".into()), SubjectId(1), 0.5);
    assert_eq!(table, same);
}

#[test]
fn a_confidence_that_is_no_number_is_not_kept() {
    let mut table = Confidences::new();
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        table.set(TICK, &cam(), SubjectId(1), bad);
        assert!(table.is_empty(), "{bad}");
    }
    // It takes away the one the subject had, and no other.
    table.set(TICK, &cam(), SubjectId(1), 0.5);
    table.set(TICK, &cam(), SubjectId(4), 0.75);
    table.set(TICK, &cam(), SubjectId(1), f32::NAN);
    assert_eq!(table.of(TICK, &cam(), SubjectId(1)), None);
    assert_eq!(table.of(TICK, &cam(), SubjectId(4)), Some(0.75));
    table.set(TICK, &cam(), SubjectId(4), f32::NAN);
    assert!(table.is_empty());
    // Numbers out of the range a tracker reports are still numbers.
    table.set(TICK, &cam(), SubjectId(1), -0.5);
    table.set(TICK, &cam(), SubjectId(4), 7.0);
    assert_eq!(table.of(TICK, &cam(), SubjectId(1)), Some(-0.5));
    assert_eq!(table.of(TICK, &cam(), SubjectId(4)), Some(7.0));
}

#[test]
fn without_confidences_the_line_is_the_records_own() {
    // The record with every kind of value, so that every field of every
    // part is compared: the two writers must not drift apart.
    let r = record();
    assert_eq!(r.to_json_line_with(&Confidences::new()), r.to_json_line());
    // Confidences of other ticks, sources and subjects change nothing.
    let mut others = Confidences::new();
    others.set(TICK + 1, &cam(), SubjectId(1), 0.5);
    others.set(TICK, &SourceId("wings".into()), SubjectId(1), 0.5);
    others.set(TICK, &cam(), SubjectId(9), 0.5);
    assert_eq!(r.to_json_line_with(&others), r.to_json_line());
    // Nor does a record with nothing in it.
    let empty = TraceRecord {
        sources: Vec::new(),
        shots: Vec::new(),
        ..record()
    };
    assert_eq!(empty.to_json_line_with(&others), empty.to_json_line());
    // Nor one from before decisions and qualities were recorded.
    let mut old = record();
    old.director = None;
    for shot in &mut old.shots {
        shot.quality = None;
    }
    assert_eq!(old.to_json_line_with(&others), old.to_json_line());
    assert!(!old.to_json_line_with(&others).contains("director"));
}

#[test]
fn a_confidence_is_written_at_the_end_of_its_subjects_entry() {
    let r = record();
    let mut table = Confidences::new();
    table.set(TICK, &cam(), SubjectId(1), 0.37);
    let line = r.to_json_line_with(&table);
    assert!(line.ends_with('\n') && line.matches('\n').count() == 1);
    assert_eq!(line.matches("\"confidence\"").count(), 1, "{line}");
    assert!(
        line.contains("\"state\":\"tracking\",\"confidence\":0.37}"),
        "{line}"
    );
    // Taken out again, the line is the record's own, byte for byte.
    assert_eq!(line.replace(",\"confidence\":0.37", ""), r.to_json_line());
    // The record reads back as before: its reader does not know the field.
    assert_eq!(TraceRecord::from_json_line(&line), Ok(r.clone()));
    assert_eq!(parse_trace(&line), Ok(vec![r.clone()]));
    // Both subjects, and the same number under two sources.
    let side = SourceId("side".into());
    let mut both = r.clone();
    both.sources[1] = SourceTrace {
        id: side.clone(),
        frame: None,
        subjects: vec![SubjectTrace {
            id: SubjectId(1),
            query: QueryId("person".into()),
            bbox: Rect::new(0.5, 0.5, 0.1, 0.1),
            state: TrackState::Tracking,
        }],
    };
    table.set(TICK, &cam(), SubjectId(4), 1.0);
    table.set(TICK, &side, SubjectId(1), 0.0);
    let line = both.to_json_line_with(&table);
    assert_eq!(line.matches("\"confidence\"").count(), 3, "{line}");
    assert!(line.contains("\"state\":\"lost\",\"confidence\":1.0}"));
    assert!(line.contains("\"state\":\"tracking\",\"confidence\":0.0}]"));
}

#[test]
fn confidences_read_back_and_write_the_same_line_again() {
    let (r, mut next) = (record(), record());
    next.tick = TICK + 1;
    let mut table = Confidences::new();
    // Values with no short binary form, the ends of the range, and the
    // smallest and largest numbers there are.
    table.set(TICK, &cam(), SubjectId(1), 0.1);
    table.set(TICK, &cam(), SubjectId(4), 1.0 / 3.0);
    table.set(TICK + 1, &cam(), SubjectId(1), f32::MIN_POSITIVE);
    table.set(TICK + 1, &cam(), SubjectId(4), f32::MAX);
    let text = r.to_json_line_with(&table) + &next.to_json_line_with(&table);
    let read = parse_confidences(&text).expect("the confidences read");
    assert_eq!(read, table);
    let again = r.to_json_line_with(&read) + &next.to_json_line_with(&read);
    assert_eq!(again, text, "byte for byte");
    // The final newline may be missing.
    assert_eq!(parse_confidences(text.trim_end()), Ok(table));
}

#[test]
fn a_trace_without_confidences_has_none() {
    let text = record().to_json_line();
    assert_eq!(parse_confidences(&text), Ok(Confidences::new()));
    assert_eq!(parse_confidences(""), Ok(Confidences::new()));
    // A confidence written as null is none.
    let null = text.replace(
        "\"state\":\"tracking\"}",
        "\"state\":\"tracking\",\"confidence\":null}",
    );
    assert_ne!(null, text);
    assert_eq!(parse_confidences(&null), Ok(Confidences::new()));
    // The documented example of the trace module carries none either.
    let example = concat!(
        r#"{"version":1,"tick":42,"pts_ns":1366666653,"late":false,"skipped":0,"#,
        r#""sources":[{"id":"stage","frame":{"seq":41,"pts_ns":1366666666},"#,
        r#""subjects":[{"id":1,"query":"person","bbox":{"x":0.2,"y":0.3,"w":0.1,"h":0.4},"state":"tracking"}]}],"#,
        r#""shots":[],"switcher":{"program":null,"preview":null,"transition":null}}"#,
    );
    assert_eq!(parse_confidences(example), Ok(Confidences::new()));
}

#[test]
fn the_documented_entry_reads() {
    let line = concat!(
        r#"{"version":1,"tick":42,"pts_ns":1366666653,"late":false,"skipped":0,"#,
        r#""sources":[{"id":"stage","frame":{"seq":41,"pts_ns":1366666666},"#,
        r#""subjects":[{"id":1,"query":"person","bbox":{"x":0.2,"y":0.3,"w":0.1,"h":0.4},"state":"tracking","confidence":0.37}]}],"#,
        r#""shots":[],"switcher":{"program":null,"preview":null,"transition":null}}"#,
    );
    let read = parse_confidences(line).expect("the line reads");
    let stage = SourceId("stage".into());
    assert_eq!(read.of(42, &stage, SubjectId(1)), Some(0.37));
    let record = TraceRecord::from_json_line(line).expect("the record reads");
    assert_eq!(record.to_json_line_with(&read), format!("{line}\n"));
}

#[test]
fn lines_that_cannot_be_read_are_refused_by_their_number() {
    let good = record().to_json_line();
    // A confidence that is no number.
    for bad in ["\"high\"", "true", "[0.5]", "{}"] {
        let line = good.replace(
            "\"state\":\"tracking\"}",
            &format!("\"state\":\"tracking\",\"confidence\":{bad}}}"),
        );
        assert_ne!(line, good);
        let err = parse_confidences(&format!("{good}{line}")).unwrap_err();
        assert_eq!(err.line, Some(2), "{bad}");
        assert!(err.to_string().starts_with("trace line 2: "), "{err}");
    }
    // Lines that are no records at all.
    for bad in ["{", "[]", "null", "{\"version\":1}", "not json"] {
        let err = parse_confidences(&format!("{good}{good}{bad}\n")).unwrap_err();
        assert_eq!(err.line, Some(3), "{bad}");
    }
    // A blank line in the middle is no record, as for the records.
    let blank = format!("{good}\n{good}");
    assert_eq!(parse_confidences(&blank).unwrap_err().line, Some(2));
    assert_eq!(parse_trace(&blank).unwrap_err().line, Some(2));
    // A number too large for its type is refused as well, not read as
    // infinity.
    for huge in ["1e39", "-1e39", "1e400"] {
        let line = good.replace(
            "\"state\":\"tracking\"}",
            &format!("\"state\":\"tracking\",\"confidence\":{huge}}}"),
        );
        assert_ne!(line, good);
        assert_eq!(
            parse_confidences(&line).unwrap_err().line,
            Some(1),
            "{huge}"
        );
    }
}

#[test]
fn of_a_subject_listed_twice_the_first_entry_is_read() {
    let entry = |x: &str, confidence: Option<&str>| {
        let confidence = confidence.map_or(String::new(), |c| format!(",\"confidence\":{c}"));
        format!(
            "{{\"id\":1,\"query\":\"person\",\"bbox\":{{\"x\":{x},\"y\":0.3,\"w\":0.1,\"h\":0.4}},\
             \"state\":\"tracking\"{confidence}}}"
        )
    };
    let line = |first: Option<&str>, second: Option<&str>| {
        format!(
            "{{\"version\":1,\"tick\":3,\"pts_ns\":0,\"late\":false,\"skipped\":0,\
             \"sources\":[{{\"id\":\"cam\",\"frame\":null,\"subjects\":[{},{}]}}],\
             \"shots\":[],\"switcher\":{{\"program\":null,\"preview\":null,\"transition\":null}}}}",
            entry("0.2", first),
            entry("0.7", second)
        )
    };
    let of = |text: &str| {
        assert!(TraceRecord::from_json_line(text).is_ok(), "a record");
        let read = parse_confidences(text).expect("the line reads");
        read.of(3, &cam(), SubjectId(1))
    };
    // The scorer takes the first entry's box, so its confidence is the
    // subject's,
    assert_eq!(of(&line(Some("0.25"), Some("0.75"))), Some(0.25));
    // and so is its lack of one: the second entry's is not put on the
    // first one's box.
    assert_eq!(of(&line(None, Some("0.75"))), None);
    assert_eq!(of(&line(Some("0.25"), None)), Some(0.25));
    // Each record is read for itself: what one line listed twice does
    // not hide the subject's entry of the next.
    let both = line(Some("0.25"), Some("0.75"));
    let next = both
        .replace("\"tick\":3", "\"tick\":4")
        .replace("0.25", "0.5");
    let read = parse_confidences(&format!("{both}\n{next}")).expect("two lines read");
    assert_eq!(read.of(3, &cam(), SubjectId(1)), Some(0.25));
    assert_eq!(read.of(4, &cam(), SubjectId(1)), Some(0.5));
}
