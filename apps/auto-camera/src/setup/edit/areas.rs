//! The areas a source ignores as the studio file spells them: the `ignore`
//! key of that source's table.
//!
//! # Theory
//!
//! The operator marks the areas in the window, on the source's picture
//! (the form of `ui/areas.rs`), and the engine takes them at once by
//! command.
//! They are the camera's, so what makes them last is the source's own
//! table in the studio file (`docs/configuration.md`, "Areas to ignore"):
//! [`areas_text`] writes the list there and nothing else.
//!
//! A list is written on one line while it is one rectangle, and with a
//! line for each from two on. A list that did not change is not written,
//! whichever way the file spells it (on one line, over several, as
//! `[[sources.ignore]]` tables, with whole numbers), so marking the areas
//! of one camera leaves the other cameras' lists and their comments alone.
//! A changed list is rewritten whole: comments inside the old list go
//! with it, the comment above the key stays. An emptied list removes the
//! key, so a file whose source ignores nothing reads as it did before the
//! window wrote the key. Not so where comment lines stand above the key:
//! in the document they are the key's and would go with it, and an
//! operator who wrote the key by hand may have more above it than a word
//! about areas (the example file has other settings commented out
//! there). Such a key stays, with an empty list, which reads as none.
//!
//! A list spelled as `[[sources.ignore]]` tables is replaced by the
//! one key when it changes, and what was written above those tables goes
//! with them: they are no more.
//!
//! The document is parsed and printed by `toml_edit`, which ends every
//! line of a file it prints with a line feed: a file with Windows line
//! ends has Unix ones after its first change from the window, here as
//! for Sources and Settings.
//!
//! # Invariants
//!
//! * Pure: text in, text out.
//! * Only the `ignore` keys of the sources named change, and only where
//!   the list differs from what the file gives: writing back what the
//!   file gives returns the text byte for byte.
//! * No comment line outside a list that changed is lost, but those
//!   above `[[sources.ignore]]` tables that are replaced.
//! * A source the file does not have is an error, and then nothing is
//!   changed for any source.
//! * The numbers are written as they were given, so the file reads back
//!   as exactly the rectangles the engine was sent.

use ac_core::{Rect, SourceId};
use toml_edit::{Array, DocumentMut, InlineTable, Item, TableLike, Value};

use super::{parse, set_value};

/// The key of a source's table that lists its areas.
const KEY: &str = "ignore";

/// The studio `base` with the areas of each source named in `areas`
/// replaced by its rectangles (see the module docs). The error says why
/// the text cannot be edited.
pub fn areas_text(base: &str, areas: &[(SourceId, Vec<Rect>)]) -> Result<String, String> {
    let mut doc = parse(base)?;
    let mut changed = false;
    for (id, rects) in areas {
        let (table, inline) = source_mut(&mut doc, &id.0)
            .ok_or_else(|| format!("the studio file has no source {:?}", id.0))?;
        if current(table).as_deref() == Some(rects.as_slice()) {
            continue;
        }
        changed = true;
        let spelled_as_value = matches!(table.get(KEY), Some(Item::Value(_)));
        if !spelled_as_value {
            // Tables of its own: the one key takes their place, written
            // as a new key is.
            table.remove(KEY);
        }
        if rects.is_empty() && !(spelled_as_value && commented(table)) {
            table.remove(KEY);
        } else {
            // A table written on one line cannot hold a line break.
            let lines = rects.len() > 1 && !inline;
            set_value(table, KEY, Item::Value(Value::Array(list(rects, lines))));
        }
    }
    Ok(if changed {
        doc.to_string()
    } else {
        base.to_owned()
    })
}

/// Whether comment lines stand above the key in `table`: in the document
/// they belong to the key and would be removed with it.
fn commented(table: &dyn TableLike) -> bool {
    table
        .key(KEY)
        .and_then(|key| key.leaf_decor().prefix())
        .and_then(|above| above.as_str())
        .is_some_and(|above| above.contains('#'))
}

/// The table of the source `id` in `doc`, and whether it is written on
/// one line (`sources = [{ ... }]`).
fn source_mut<'a>(doc: &'a mut DocumentMut, id: &str) -> Option<(&'a mut dyn TableLike, bool)> {
    let named = |table: &dyn TableLike| table.get("id").and_then(Item::as_str) == Some(id);
    match doc.get_mut("sources")? {
        Item::ArrayOfTables(tables) => tables
            .iter_mut()
            .find(|table| named(*table))
            .map(|table| (table as &mut dyn TableLike, false)),
        Item::Value(Value::Array(array)) => array
            .iter_mut()
            .filter_map(Value::as_inline_table_mut)
            .find(|table| named(*table))
            .map(|table| (table as &mut dyn TableLike, true)),
        _ => None,
    }
}

/// The areas `table`, a source's, gives now: none without the key, and
/// `None` for a list this module cannot read (which is then rewritten).
fn current(table: &dyn TableLike) -> Option<Vec<Rect>> {
    match table.get(KEY) {
        None => Some(Vec::new()),
        Some(Item::Value(Value::Array(array))) => array
            .iter()
            .map(|entry| rect(entry.as_inline_table()?))
            .collect(),
        Some(Item::ArrayOfTables(tables)) => tables.iter().map(|entry| rect(entry)).collect(),
        Some(_) => None,
    }
}

/// The rectangle `entry` spells: its four numbers and nothing else.
fn rect(entry: &dyn TableLike) -> Option<Rect> {
    let number = |key| match entry.get(key)? {
        Item::Value(Value::Float(f)) => Some(*f.value()),
        Item::Value(Value::Integer(i)) => Some(*i.value() as f64),
        _ => None,
    };
    (entry.len() == 4).then_some(())?;
    Some(Rect::new(
        number("x")?,
        number("y")?,
        number("w")?,
        number("h")?,
    ))
}

/// `rects` as the value of the key: on one line, or with a line for each
/// when `lines`.
fn list(rects: &[Rect], lines: bool) -> Array {
    let mut array = Array::new();
    for r in rects {
        let mut entry = InlineTable::new();
        for (key, number) in [("x", r.x), ("y", r.y), ("w", r.w), ("h", r.h)] {
            entry.insert(key, Value::from(number));
        }
        let mut entry = Value::InlineTable(entry);
        if lines {
            entry.decor_mut().set_prefix("\n  ");
            array.push_formatted(entry);
        } else {
            array.push(entry);
        }
    }
    if lines {
        array.set_trailing("\n");
        array.set_trailing_comma(true);
    }
    array
}

#[cfg(test)]
mod tests;
