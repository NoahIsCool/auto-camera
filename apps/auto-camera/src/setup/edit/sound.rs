//! The Sound setting as the studio file spells it: one `audio_inputs` entry
//! and `[output] audio_source`.
//!
//! # Theory
//!
//! Program sound has one origin, the id `[output] audio_source` names: a
//! video source (its own sound track) or an audio input (a device or a
//! file). The Settings panel owns that one choice, so it owns the entry the
//! key names, called the program input here, and nothing else: an audio
//! input the operator wrote that the key does not name is never touched.
//!
//! The engine opens every audio input in the file whether or not the
//! program uses it, and raises an alarm while one is offline. So when
//! program sound moves away from an input, that entry is removed rather
//! than left behind: an unplugged soundboard that is no longer the
//! program's sound must not keep alarming, nor a microphone stay open.
//!
//! Moving to a device or a file reuses what is there, in this order: an
//! entry that already names the same device (or the same file) is pointed
//! at; else the program input is rewritten in place, keeping its id, so the
//! key and anything else naming it stay right; else a new entry is added,
//! at the end of the list the file has or, in a file without one, after
//! the sources. A rewritten entry loses the keys of its old kind and, when
//! its device or file changed, the channel numbers that described the old
//! one.
//!
//! The first entry of a new list goes right after the sources. TOML
//! comments belong to what follows them, so the lines under the last source
//! (the template's commented-out `start_s`, say) are, to the parser, the
//! top of the next table's comment. They are about the source, so they stay
//! under it: the new entry takes them as its own leading comment
//! ([`trailing_comment`]), and removing an entry hands such lines on to the
//! table after it. Adding an input and removing it again therefore gives
//! back the same text.
//!
//! # Two spellings
//!
//! TOML writes a list of tables in two ways, and the engine reads both:
//! `[[audio_inputs]]` headers, every entry a table on lines of its own,
//! or one `audio_inputs = [ { .. }, { .. } ]` key whose entries are inline
//! tables. The window writes headers; a file written by hand may have the
//! key. Everything here reads whichever the file has ([`entries`]) and
//! edits it as it is spelled: a new entry joins the list that is there, as
//! one more inline table when the list is inline ([`inline`]), so the other
//! inputs, their order and their comments stay. Replacing the key with
//! headers instead would drop every input the operator wrote in it. Only a
//! file without the list gets headers, after the sources. An inline list
//! whose last entry goes stays as `[]`, under the comment above its key.
//!
//! # Invariants
//!
//! * After a write `audio_source` names a file source or an audio input
//!   that exists, or is absent: never a camera, never an id that is gone.
//! * An entry's keys always fit its `kind` (the engine refuses a device
//!   entry with a `path`, or a file entry with a `uid`).
//! * A new entry's id is one no source or audio input has, in either
//!   spelling.
//! * The list keeps the spelling the file gave it, and an entry that
//!   program sound neither moves to nor away from keeps its keys, its
//!   values and its comments.

use std::collections::BTreeSet;
use std::path::Path;

use toml_edit::{
    Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, Value, value,
};

use super::super::{Device, Sound};
use super::set_value;

mod inline;

/// The id a new audio input gets; `sound-2` and so on when it is taken.
const NEW_ID: &str = "sound";

/// The key of the audio input list.
const INPUTS: &str = "audio_inputs";

/// Where program sound comes from in `doc`, a studio file in the folder
/// `dir`: silent without `audio_source`, the audio input the key names, or
/// else the video's own sound.
pub fn current(doc: &DocumentMut, dir: &Path) -> Sound {
    let Some(id) = audio_source(doc) else {
        return Sound::Silent;
    };
    let inputs = entries(doc, INPUTS);
    let Some(table) = input_index(doc, &id).and_then(|i| inputs.get(i).copied().flatten()) else {
        return Sound::Video;
    };
    let text = |key| table.get(key).and_then(Item::as_str);
    match text("kind") {
        Some("device") => Sound::Device(Device {
            uid: text("uid").unwrap_or_default().to_owned(),
            name: text("name").unwrap_or(&id).to_owned(),
            channels: channels(table),
        }),
        _ => Sound::File(dir.join(text("path").unwrap_or_default())),
    }
}

/// Makes `sound` the program sound of `doc`, a studio file in the folder
/// `dir`; see the module docs. The error says why it cannot be.
pub fn write(doc: &mut DocumentMut, sound: &Sound, dir: &Path) -> Result<(), String> {
    let old = audio_source(doc).and_then(|id| input_index(doc, &id));
    match sound {
        Sound::Silent => {
            remove_input(doc, old);
            if let Some(output) = doc.get_mut("output").and_then(Item::as_table_like_mut) {
                output.remove("audio_source");
            }
        }
        Sound::Video => {
            let id = video_source(doc)?;
            remove_input(doc, old);
            set_audio_source(doc, &id);
        }
        Sound::Device(device) => {
            if device.uid.trim().is_empty() {
                return Err("choose an audio device".into());
            }
            let same = position(doc, |t| is_device(t, &device.uid));
            let at = entry(doc, same, old);
            let id = fill(doc, at, |table| device_keys(table, device));
            set_audio_source(doc, &id);
        }
        Sound::File(path) => {
            let text = path
                .to_str()
                .filter(|p| !p.is_empty())
                .ok_or_else(|| format!("{} is not a UTF-8 path", path.display()))?;
            let same = position(doc, |t| is_file(t, path, dir));
            let at = entry(doc, same, old);
            let id = fill(doc, at, |table| file_keys(table, text, path, dir));
            set_audio_source(doc, &id);
        }
    }
    Ok(())
}

/// The id `[output] audio_source` names.
fn audio_source(doc: &DocumentMut) -> Option<String> {
    let output = doc.get("output")?.as_table_like()?;
    output.get("audio_source")?.as_str().map(str::to_owned)
}

/// The entries of the list `key` of `doc` (`sources` or `audio_inputs`) in
/// file order, in either spelling (module docs, "Two spellings"). `None`
/// stands for a value of an inline list that is not a table, so that an
/// entry's place here is its place in the file.
fn entries<'a>(doc: &'a DocumentMut, key: &str) -> Vec<Option<&'a dyn TableLike>> {
    match doc.get(key) {
        Some(Item::ArrayOfTables(list)) => {
            let tables = list.iter().map(|t| Some(t as &dyn TableLike));
            tables.collect()
        }
        Some(Item::Value(Value::Array(list))) => {
            let tables = list.iter().map(Value::as_inline_table);
            tables.map(|t| t.map(|t| t as &dyn TableLike)).collect()
        }
        _ => Vec::new(),
    }
}

/// The ids the entries of the list `key` of `doc` have, in either spelling.
pub(super) fn ids(doc: &DocumentMut, key: &str) -> BTreeSet<String> {
    let id = |table: &dyn TableLike| table.get("id").and_then(Item::as_str).map(str::to_owned);
    let tables = entries(doc, key).into_iter().flatten();
    tables.filter_map(id).collect()
}

/// Where the audio input with the id `id` is among the inputs.
fn input_index(doc: &DocumentMut, id: &str) -> Option<usize> {
    position(doc, |t| t.get("id").and_then(Item::as_str) == Some(id))
}

/// Where the first audio input that `is` is among the inputs.
fn position(doc: &DocumentMut, is: impl Fn(&dyn TableLike) -> bool) -> Option<usize> {
    let inputs = entries(doc, INPUTS);
    inputs.iter().position(|t| t.is_some_and(&is))
}

/// Whether `table` is the device input with the UID `uid`.
fn is_device(table: &dyn TableLike, uid: &str) -> bool {
    let text = |key| table.get(key).and_then(Item::as_str);
    text("kind") == Some("device") && text("uid") == Some(uid)
}

/// Whether `table` is the file input of `path`, its own path read against
/// `dir`.
fn is_file(table: &dyn TableLike, path: &Path, dir: &Path) -> bool {
    let text = |key| table.get(key).and_then(Item::as_str);
    text("kind") == Some("file") && text("path").is_some_and(|p| dir.join(p) == path)
}

/// The channel pick `table` gives: two numbers, or one for both sides.
fn channels(table: &dyn TableLike) -> Option<(u16, u16)> {
    let numbers: Vec<u16> = table
        .get("channels")?
        .as_array()?
        .iter()
        .filter_map(|v| u16::try_from(v.as_integer()?).ok())
        .collect();
    match *numbers {
        [both] => Some((both, both)),
        [left, right] => Some((left, right)),
        _ => None,
    }
}

/// The id of the first video file source, whose sound track is decoded
/// from now on; the error says that the studio plays no video file.
fn video_source(doc: &mut DocumentMut) -> Result<String, String> {
    let file = doc
        .get_mut("sources")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|sources| {
            sources
                .iter_mut()
                .find(|t| t.get("kind").and_then(Item::as_str) == Some("file"))
        });
    let Some(table) = file else {
        return Err("this studio plays no video file, so there is no video sound to use".into());
    };
    if table.get("audio").and_then(Item::as_bool) == Some(false) {
        set_value(table, "audio", value(true));
    }
    table
        .get("id")
        .and_then(Item::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "the video file source has no id".into())
}

/// Removes the audio input at `index`. Under headers the whole list goes
/// with its last entry, and the comment lines the entry held for the table
/// before it (see the module docs) go to the table after it; an inline
/// list keeps its key and the comments of its other entries ([`inline`]).
fn remove_input(doc: &mut DocumentMut, index: Option<usize>) {
    let Some(index) = index else {
        return;
    };
    let list = match doc.get_mut(INPUTS) {
        Some(Item::ArrayOfTables(list)) => list,
        Some(Item::Value(Value::Array(list))) => return inline::remove(list, index),
        _ => return,
    };
    if index >= list.len() {
        return;
    }
    let removed = list.remove(index);
    if list.is_empty() {
        doc.remove(INPUTS);
    }
    let above = above(&removed);
    let (kept, _) = trailing_comment(&above);
    if !kept.is_empty()
        && let Some(position) = removed.position()
        && let Some(next) = following(doc, position)
    {
        let rest = self::above(next);
        next.decor_mut().set_prefix(format!("{kept}{rest}"));
    }
}

/// The text above `table`'s header: its comments and blank lines.
fn above(table: &Table) -> String {
    let prefix = table.decor().prefix().and_then(|p| p.as_str());
    prefix.unwrap_or_default().to_owned()
}

/// Splits `above`, the text above a table's header, into the comment lines
/// that belong to the table before it and the rest: the lines up to the
/// first blank one, when there is a blank one (a comment that runs on to
/// the header is the table's own, and then the first part is empty).
fn trailing_comment(above: &str) -> (&str, &str) {
    let mut at = 0;
    for line in above.split_inclusive('\n') {
        if line.trim().is_empty() {
            return above.split_at(at);
        }
        at += line.len();
    }
    ("", above)
}

/// The top-level table that follows document position `after`, to change:
/// the one with the lowest position above it.
fn following(doc: &mut DocumentMut, after: isize) -> Option<&mut Table> {
    let mut next: Option<(isize, String, usize)> = None;
    for (key, item) in doc.iter() {
        let tables: Vec<&Table> = match item {
            Item::Table(table) => vec![table],
            Item::ArrayOfTables(list) => list.iter().collect(),
            _ => continue,
        };
        for (index, table) in tables.into_iter().enumerate() {
            if let Some(position) = table.position()
                && position > after
                && next.as_ref().is_none_or(|(best, ..)| position < *best)
            {
                next = Some((position, key.to_owned(), index));
            }
        }
    }
    let (_, key, index) = next?;
    match doc.get_mut(&key)? {
        Item::Table(table) => Some(table),
        Item::ArrayOfTables(list) => list.get_mut(index),
        _ => None,
    }
}

/// Where the entry program sound moves to is: `same`, the one that already
/// is the device or file (the program input `old`, if another, goes); else
/// `old`, to be rewritten; else a new one, after the sources.
fn entry(doc: &mut DocumentMut, same: Option<usize>, old: Option<usize>) -> usize {
    match (same, old) {
        (Some(same), Some(old)) if same != old => {
            remove_input(doc, Some(old));
            same - usize::from(old < same)
        }
        (Some(at), _) | (None, Some(at)) => at,
        (None, None) => add_input(doc),
    }
}

/// Adds an empty audio input with a free id and returns where it is: at
/// the end of the list the file has, in that list's spelling, or as the
/// first entry of a new one ([`first_input`]).
fn add_input(doc: &mut DocumentMut) -> usize {
    let mut used = ids(doc, "sources");
    used.append(&mut ids(doc, INPUTS));
    let id = std::iter::once(NEW_ID.to_owned())
        .chain((2..).map(|n| format!("{NEW_ID}-{n}")))
        .find(|id| !used.contains(id))
        .unwrap_or_default();
    match doc.get_mut(INPUTS) {
        Some(Item::ArrayOfTables(list)) => {
            let mut table = Table::new();
            table.insert("id", value(id));
            list.push(table);
            list.len() - 1
        }
        Some(Item::Value(Value::Array(list))) => {
            let mut table = InlineTable::new();
            table.insert("id", id.into());
            inline::push(list, table)
        }
        _ => first_input(doc, id),
    }
}

/// Gives `doc`, a file without the list, its first audio input, with the
/// id `id`, and returns where it is: under a header, right after the
/// sources (see [`super`] on positions, and the module docs on the comments
/// there).
fn first_input(doc: &mut DocumentMut, id: String) -> usize {
    let sources = doc.get("sources").and_then(Item::as_array_of_tables);
    let sources = sources.into_iter().flat_map(ArrayOfTables::iter);
    let after_sources = sources.filter_map(Table::position).last();
    let mut table = Table::new();
    table.insert("id", value(id));
    table.set_position(after_sources);
    // The comment lines under the last source stay under it.
    if let Some(next) = after_sources.and_then(|p| following(doc, p)) {
        let all = above(next);
        let (kept, rest) = trailing_comment(&all);
        if !kept.is_empty() {
            table.decor_mut().set_prefix(format!("{kept}\n"));
            next.decor_mut().set_prefix(rest);
        }
    }
    let mut list = ArrayOfTables::new();
    list.push(table);
    doc.insert(INPUTS, Item::ArrayOfTables(list));
    0
}

/// Writes the audio input at `at` with `keys` and returns its id; nothing
/// is written, and the id is empty, when the list has no table there.
fn fill(doc: &mut DocumentMut, at: usize, keys: impl FnOnce(&mut dyn TableLike)) -> String {
    let id = |table: &dyn TableLike| {
        let id = table.get("id").and_then(Item::as_str);
        id.unwrap_or_default().to_owned()
    };
    match doc.get_mut(INPUTS) {
        Some(Item::ArrayOfTables(list)) => list.get_mut(at).map_or_else(String::new, |table| {
            keys(table);
            id(table)
        }),
        Some(Item::Value(Value::Array(list))) => match list.get_mut(at) {
            Some(Value::InlineTable(table)) => {
                inline::rewrite(table, keys);
                id(table)
            }
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// Makes `table` the input of `device`: its UID and channel pick, without
/// a file input's keys, and, when it was another device or a file, with the
/// new device's name and without the old one's channel count.
fn device_keys(table: &mut dyn TableLike, device: &Device) {
    if !is_device(table, &device.uid) {
        set_value(table, "name", value(device.name.as_str()));
        table.remove("channel_count");
    }
    set_value(table, "kind", value("device"));
    set_value(table, "uid", value(device.uid.as_str()));
    table.remove("path");
    table.remove("loop_playback");
    match device.channels {
        Some((left, right)) => {
            let mut pick = Array::new();
            pick.push(i64::from(left));
            pick.push(i64::from(right));
            set_value(table, "channels", value(pick));
        }
        None => {
            table.remove("channels");
        }
    }
}

/// Makes `table` the input of the audio file `path` (written as `text`):
/// played in a loop when the entry is new, without a device input's keys,
/// and, when it was another file or a device, named after the file and
/// without the channel numbers that described the old input.
fn file_keys(table: &mut dyn TableLike, text: &str, path: &Path, dir: &Path) {
    if is_file(table, path, dir) {
        return;
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Audio file");
    set_value(table, "name", value(name));
    let was_file = table.get("kind").and_then(Item::as_str) == Some("file");
    set_value(table, "kind", value("file"));
    set_value(table, "path", value(text));
    if !was_file {
        set_value(table, "loop_playback", value(true));
    }
    table.remove("uid");
    table.remove("channels");
    table.remove("channel_count");
}

/// Sets `[output] audio_source` to `id`, making the table when the file
/// has none.
fn set_audio_source(doc: &mut DocumentMut, id: &str) {
    let output = super::output::table(doc);
    set_value(output, "audio_source", value(id));
}
