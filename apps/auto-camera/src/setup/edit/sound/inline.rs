//! An `audio_inputs = [ { .. }, { .. } ]` list edited where it stands: one
//! inline table added at its end, taken out or rewritten, and every other
//! character of the list kept.
//!
//! # Theory
//!
//! `toml_edit` keeps such a list as an array of values. Each value carries
//! the text before it (its prefix) and after it (its suffix), and the array
//! carries the text between a comma after the last value and the closing
//! bracket (its trailing text). Comments live in those three places, and
//! not where a reader would look for them:
//!
//! ```toml
//! audio_inputs = [
//!   # The desk.
//!   { id = "board", kind = "device", uid = "A" }, # never retype
//!   { id = "spare", kind = "file", path = "b.wav" }, # unused
//! ]
//! ```
//!
//! `# The desk.` is in the prefix of the first entry, which is the entry
//! it is about. `# never retype` is about the first entry too, but it comes
//! after that entry's comma, so it opens the prefix of the *second* entry;
//! `# unused` is the array's trailing text. Without a comma after the last
//! entry, the text up to the bracket is that entry's suffix instead. The
//! library's own `push` and `remove` move values and leave this text where
//! it was, which would hand an end-of-line comment to the wrong entry, put
//! a new entry on the line of the last one and the closing bracket on the
//! line of whichever entry is left.
//!
//! So the text after an entry is split at the end of its line
//! ([`line_end`]): what is before the line break is that entry's
//! end-of-line comment, and stays with it; what follows belongs to whatever
//! comes next. A new entry is put on a line of its own when the last one
//! has one, with the same indent. An entry that goes takes the comment
//! above it and the one at the end of its line with it, and nothing else.
//! Adding an entry and removing it again gives back the same text.
//!
//! An inline table has the same shape one level down: the text between its
//! last value and its closing brace is that value's suffix. [`rewrite`]
//! keeps it in front of the brace when keys are added after that value or
//! the value itself goes.
//!
//! # Invariants
//!
//! * Every entry but the one added, removed or rewritten keeps its own
//!   text, and no comment is dropped except those of a removed entry.
//! * The result is valid TOML whatever layout the list had: a line that
//!   ends in a comment is never joined with what follows it.
//! * A list emptied of its last entry prints as `[]`, plus any comment that
//!   was about the list itself.

use toml_edit::{Array, InlineTable, TableLike, Value};

/// Splits `text`, the text after an entry (or after its comma), at the end
/// of that entry's line: the end-of-line comment, then the rest from the
/// line break on. Text without a line break holds no comment (a comment
/// runs to the end of its line), so it is all spacing and all the rest.
fn line_end(text: &str) -> (&str, &str) {
    text.find('\n').map_or(("", text), |at| text.split_at(at))
}

/// The text before `value`.
fn prefix(value: &Value) -> String {
    let text = value.decor().prefix().and_then(|p| p.as_str());
    text.unwrap_or_default().to_owned()
}

/// The text after `value`, when it has any of its own: a value made here
/// has none and is printed with the usual spacing.
fn suffix(value: &Value) -> Option<String> {
    let text = value.decor().suffix().and_then(|s| s.as_str());
    text.map(str::to_owned)
}

/// The text between the last entry of `list` (or the comma after it) and
/// the closing bracket.
fn tail(list: &Array) -> String {
    if list.trailing_comma() {
        return list.trailing().as_str().unwrap_or_default().to_owned();
    }
    let last = list.len().checked_sub(1).and_then(|i| list.get(i));
    last.and_then(suffix).unwrap_or_default()
}

/// Puts `text` between the last entry of `list` (or the comma after it)
/// and the closing bracket; see [`tail`].
fn set_tail(list: &mut Array, text: String) {
    let comma = list.trailing_comma();
    let last = list.len().checked_sub(1);
    match last.and_then(|i| list.get_mut(i)) {
        Some(last) if !comma => last.decor_mut().set_suffix(text),
        _ => list.set_trailing(text),
    }
}

/// Adds `table` at the end of `list` and returns where it is: on a line of
/// its own, indented like the last entry, when that one has its own line,
/// and after that entry's end-of-line comment (module docs).
pub(super) fn push(list: &mut Array, table: InlineTable) -> usize {
    let mut entry = Value::InlineTable(table);
    let Some(last) = list.len().checked_sub(1) else {
        list.push(entry);
        return 0;
    };
    let before = list.get(last).map(prefix).unwrap_or_default();
    let after = tail(list);
    let (comment, rest) = line_end(&after);
    let lead = match before.rfind('\n') {
        Some(at) => format!("{comment}{}", &before[at..]),
        None if comment.is_empty() => " ".to_owned(),
        // A comment ends its line, so the entry cannot follow it there.
        None => format!("{comment}\n"),
    };
    entry.decor_mut().set_prefix(lead);
    entry.decor_mut().set_suffix("");
    if !list.trailing_comma()
        && let Some(old) = list.get_mut(last)
    {
        // Its suffix was the text before the bracket, which moves behind
        // the new last entry.
        old.decor_mut().set_suffix("");
    }
    list.push_formatted(entry);
    set_tail(list, rest.to_owned());
    last + 1
}

/// Takes the entry at `index` out of `list`, with the comment above it and
/// the one at the end of its line; the end-of-line comment of the entry
/// before it, which the removed entry's prefix held, stays (module docs).
/// Nothing happens when the list has no such entry.
pub(super) fn remove(list: &mut Array, index: usize) {
    if index >= list.len() {
        return;
    }
    let was_last = index + 1 == list.len();
    // Read while the entry is still there: without a comma after the last
    // entry, the text before the bracket is the removed entry's suffix.
    let after = if was_last { tail(list) } else { String::new() };
    let removed = list.remove(index);
    let before = prefix(&removed);
    let (kept, _) = line_end(&before);
    if let Some(next) = list.get_mut(index) {
        let lead = prefix(next);
        let lead = match line_end(&lead) {
            // On the removed entry's line: it takes that entry's place,
            // the line break and indent without the comment above it.
            _ if !lead.contains('\n') => {
                let place = before
                    .rfind('\n')
                    .map_or(before.as_str(), |at| &before[at..]);
                format!("{kept}{place}")
            }
            (_, rest) => format!("{kept}{rest}"),
        };
        next.decor_mut().set_prefix(lead);
        return;
    }
    let (_, rest) = line_end(&after);
    let own = if list.trailing_comma() {
        String::new()
    } else {
        // The text between the new last entry and the comma that is gone.
        let last = index.checked_sub(1).and_then(|i| list.get(i));
        last.and_then(suffix).unwrap_or_default()
    };
    let left = format!("{own}{kept}{rest}");
    if list.is_empty() {
        list.set_trailing_comma(false);
        let left = if left.trim().is_empty() {
            String::new()
        } else {
            left
        };
        list.set_trailing(left);
    } else {
        set_tail(list, left);
    }
}

/// Runs `keys` on `table`, an entry of the list, and keeps the text between
/// its last value and its closing brace in front of the brace, whichever
/// value is last afterwards (module docs). A table made here has no such
/// text and is printed with the usual spacing.
pub(super) fn rewrite(table: &mut InlineTable, keys: impl FnOnce(&mut dyn TableLike)) {
    let last = |table: &InlineTable| table.iter().last().map(|(key, _)| key.to_owned());
    let was = last(table);
    let end = was.as_deref().and_then(|key| table.get(key));
    let end = end.and_then(suffix);
    keys(table);
    let now = last(table);
    let Some(end) = end.filter(|_| now != was) else {
        return;
    };
    if let Some(old) = was.as_deref().and_then(|key| table.get_mut(key)) {
        old.decor_mut().set_suffix("");
    }
    if let Some(new) = now.as_deref().and_then(|key| table.get_mut(key)) {
        new.decor_mut().set_suffix(end);
    }
}

#[cfg(test)]
mod tests;
