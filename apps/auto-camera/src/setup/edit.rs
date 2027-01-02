//! Editing a studio file's text: the picker's [`Choice`] written as its
//! `[[sources]]`, the Settings panel's [`Settings`] as its sound, detector
//! and output, and the areas a camera ignores as its `ignore` key
//! ([`areas_text`]), the rest of the document kept.
//!
//! # Theory
//!
//! The file is parsed as a TOML document (`toml_edit`), which keeps
//! comments, blank lines and the order of tables, so replacing one array
//! of tables leaves every other line byte for byte. The new source tables
//! are placed where the old ones were: `toml_edit` prints tables in the
//! order of their document positions, and a table without one follows the
//! table printed before it, so the first new table takes the old first
//! one's position and the others none.
//!
//! The settings are three sections, each read and written by a module of
//! its own ([`sound`], [`detector`], [`output`]). [`current_settings`]
//! reads all three and [`settings_text`] writes back only the sections
//! whose value differs from what the file gives, so a panel that changed
//! the frame rate rewrites one number and nothing else. The sound delay is
//! one more number, a key of `[output]` written by itself. The detector
//! section is two values: which detector, whose change replaces the
//! `[detector]` table, and whether OWLv2 looks closer, whose change writes
//! that table's `tiles` key and nothing else.
//!
//! # Invariants
//!
//! * Pure: text in, text out; no file is read or written here.
//! * A source table that stays (the same video path, a camera with the
//!   same unique ID, ignoring ASCII case) is kept whole; a camera's
//!   `width`, `height` and `fps` are set to the chosen mode.
//! * Every source gets an id no other source has: kept ones keep theirs,
//!   new ones take the lowest free `cam-N`.
//! * `settings_text(text, &current_settings(text, dir), ..)` is `text`.
//! * No error quotes the file: a line of it may hold the stream key
//!   ([`parse`]).

mod areas;
mod detector;
mod output;
mod sound;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::Path;

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, TableLike, value};

use super::{Camera, Choice, Current, Detector, MODES, Mode, Settings};

pub use areas::areas_text;

/// The comment a new studio file opens with, in place of the example's.
const HEADER: &str = "\
# Your studio: what Auto Camera opens when it starts without --config.
#
# You never need to edit this file: the window writes it. Sources… in the
# window's header chooses the video file or cameras, Settings… the sound,
# the detector and the output, and Areas to ignore… above the subjects
# marks what a camera leaves out. Each keeps everything else here,
# comments included. It started as config/file-source.example.toml, whose
# comments explain every setting.
";

/// The studio `base` with its sources replaced by `choice` (see the module
/// docs), for a file in the folder `dir` (which its relative paths are
/// read against); `template` swaps the example's opening comment for a
/// studio file's. The error says why the text cannot be edited.
pub fn studio_text(
    base: &str,
    choice: &Choice,
    template: bool,
    dir: &Path,
) -> Result<String, String> {
    let text = if template {
        with_header(base)
    } else {
        base.to_owned()
    };
    let mut doc = parse(&text)?;
    let old: Vec<Table> = doc
        .get("sources")
        .and_then(Item::as_array_of_tables)
        .map(|a| a.iter().cloned().collect())
        .unwrap_or_default();
    let mut tables = match choice {
        Choice::File(path) => vec![file_source(&old, path, dir)?],
        Choice::Cameras { cameras, mode } => {
            if cameras.is_empty() {
                return Err("pick at least one camera".into());
            }
            cameras
                .iter()
                .map(|c| camera_source(&old, c, *mode))
                .collect()
        }
    };
    assign_ids(&mut tables);
    let first = old.first().and_then(Table::position);
    let mut sources = ArrayOfTables::new();
    for (i, mut table) in tables.into_iter().enumerate() {
        table.set_position(if i == 0 { first } else { None });
        sources.push(table);
    }
    let ids: Vec<String> = sources
        .iter()
        .filter_map(|t| t.get("id").and_then(Item::as_str).map(str::to_owned))
        .collect();
    doc.insert("sources", Item::ArrayOfTables(sources));
    fix_audio_source(&mut doc, choice, &ids);
    Ok(doc.to_string())
}

/// The studio `text` with its `[detector]` turned off (`kind = "none"`),
/// and a note above it saying `why`, a sentence for the operator, and
/// where to turn one on.
pub fn without_detector(text: &str, why: &str) -> Result<String, String> {
    let mut doc = parse(text)?;
    detector::write(&mut doc, Detector::Off, Path::new(""), Path::new(""))?;
    if let Some(table) = doc.get_mut("detector").and_then(Item::as_table_mut) {
        let above = table
            .decor()
            .prefix()
            .and_then(|p| p.as_str())
            .unwrap_or("");
        let above = format!("{above}{}", detector_note(why));
        table.decor_mut().set_prefix(above);
    }
    Ok(doc.to_string())
}

/// The comment above a `[detector]` turned off when the file was made
/// because of `why`.
fn detector_note(why: &str) -> String {
    let why = why.replace(['\n', '\r'], " ");
    format!(
        "{}:\n# {why}\n# Without a detector only the wide shots exist. Turn one on in the \
         window with\n# Settings… once it is installed.\n",
        detector::NOTE_START
    )
}

/// What the Settings panel opens on: the sound, detector and output the
/// studio `text`, a file in the folder `dir`, gives; the engine's defaults
/// when the text is not TOML.
pub fn current_settings(text: &str, dir: &Path) -> Settings {
    settings_of(&parse(text).unwrap_or_default(), dir)
}

/// The settings `doc`, a studio file in the folder `dir`, gives.
fn settings_of(doc: &DocumentMut, dir: &Path) -> Settings {
    Settings {
        sound: sound::current(doc, dir),
        sound_delay_ms: output::sound_delay(doc),
        detector: detector::current(doc),
        look_closer: detector::look_closer(doc),
        output: output::current(doc),
    }
}

/// The studio `base`, a file in the folder `dir`, with `settings` written
/// into it: only the sections that differ from what `base` gives (see the
/// module docs). `home` is the folder the example studios' model paths are
/// read against. The error says why the text cannot be edited.
pub fn settings_text(
    base: &str,
    settings: &Settings,
    dir: &Path,
    home: &Path,
) -> Result<String, String> {
    let mut doc = parse(base)?;
    let now = settings_of(&doc, dir);
    if *settings == now {
        return Ok(base.to_owned());
    }
    if settings.sound != now.sound {
        sound::write(&mut doc, &settings.sound, dir)?;
    }
    if settings.sound_delay_ms != now.sound_delay_ms {
        output::set_sound_delay(&mut doc, settings.sound_delay_ms);
    }
    if settings.detector != now.detector {
        detector::write(&mut doc, settings.detector, dir, home)?;
    }
    // Asked of the table as it now is: a new OWLv2 table comes with the
    // example's own `tiles`.
    if settings.look_closer != detector::look_closer(&doc) {
        detector::set_look_closer(&mut doc, settings.look_closer);
    }
    if settings.output != now.output {
        output::write(&mut doc, &settings.output, &now.output);
    }
    Ok(doc.to_string())
}

/// What the studio `text` reads now, for the picker to open on; nothing
/// when the text is not TOML.
pub fn current(text: &str) -> Current {
    let Ok(doc) = parse(text) else {
        return Current::default();
    };
    let mut now = Current::default();
    let Some(sources) = doc.get("sources").and_then(Item::as_array_of_tables) else {
        return now;
    };
    for table in sources.iter() {
        let get = |key| table.get(key).and_then(Item::as_str);
        match get("kind") {
            Some("file") if now.file.is_none() => now.file = get("path").map(Into::into),
            Some("capture") => {
                let Some(unique_id) = get("unique_id") else {
                    continue;
                };
                let name = get("name").unwrap_or(unique_id);
                now.cameras.push(Camera {
                    name: name.to_owned(),
                    unique_id: unique_id.to_owned(),
                });
                if now.mode.is_none() {
                    now.mode = mode_of(table);
                }
            }
            _ => {}
        }
    }
    now
}

/// Parses `text` as a TOML document. The error gives the line and the
/// parser's reason and never quotes the file: the parser's own rendering
/// prints the offending line, which on the `rtmp_url` line is the stream
/// key, and this error is shown in the window and logged.
fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| {
        let place = e.span().map_or(String::new(), |span| {
            let before = &text.as_bytes()[..span.start.min(text.len())];
            let line = before.iter().filter(|b| **b == b'\n').count() + 1;
            format!("line {line}: ")
        });
        format!("the studio file is not valid TOML ({place}{})", e.message())
    })
}

/// `template` with its opening comment (the lines before the first line
/// that is neither a comment nor blank) replaced by [`HEADER`].
fn with_header(template: &str) -> String {
    let body = template
        .lines()
        .position(|l| !(l.trim().is_empty() || l.trim_start().starts_with('#')))
        .map_or("", |n| {
            let start: usize = template.lines().take(n).map(|l| l.len() + 1).sum();
            &template[start.min(template.len())..]
        });
    format!("{HEADER}\n{body}")
}

/// The kept table of the old video file source at `path` (its own path
/// read against `dir`), or a new one: the file in a loop, decoded at most
/// 1280 wide, with its audio.
fn file_source(old: &[Table], path: &Path, dir: &Path) -> Result<Table, String> {
    let wanted = path;
    let path = path
        .to_str()
        .ok_or_else(|| format!("{} is not a UTF-8 path", path.display()))?;
    let kept = old.iter().find(|t| {
        t.get("kind").and_then(Item::as_str) == Some("file")
            && t.get("path")
                .and_then(Item::as_str)
                .is_some_and(|p| p == path || dir.join(p) == wanted)
    });
    if let Some(table) = kept {
        return Ok(table.clone());
    }
    let name = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Video");
    let mut table = Table::new();
    table.insert("name", value(name));
    table.insert("kind", value("file"));
    table.insert("path", value(path));
    table.insert("loop_playback", value(true));
    table.insert("max_width", value(1280));
    table.insert("audio", value(true));
    Ok(table)
}

/// The kept table of the old capture source of `camera`, or a new one,
/// asking for `mode`.
fn camera_source(old: &[Table], camera: &Camera, mode: Mode) -> Table {
    let kept = old.iter().find(|t| {
        t.get("kind").and_then(Item::as_str) == Some("capture")
            && t.get("unique_id")
                .and_then(Item::as_str)
                .is_some_and(|id| id.trim().eq_ignore_ascii_case(camera.unique_id.trim()))
    });
    let mut table = kept.cloned().unwrap_or_else(|| {
        let mut table = Table::new();
        table.insert("name", value(camera.name.as_str()));
        table.insert("kind", value("capture"));
        table.insert("unique_id", value(camera.unique_id.as_str()));
        table
    });
    set_value(&mut table, "width", value(i64::from(mode.width)));
    set_value(&mut table, "height", value(i64::from(mode.height)));
    let fps = if mode.fps.fract() == 0.0 {
        // Whole rates as integers, as the examples write them.
        value(mode.fps as i64)
    } else {
        value(mode.fps)
    };
    set_value(&mut table, "fps", fps);
    table
}

/// Sets `key` of `table` to `item`, keeping the key's comments and place
/// when it is there.
fn set_value(table: &mut dyn TableLike, key: &str, item: Item) {
    match table.get_mut(key) {
        Some(slot) => match (slot.as_value_mut(), item) {
            (Some(old), Item::Value(mut new)) => {
                *new.decor_mut() = old.decor().clone();
                *old = new;
            }
            (_, item) => *slot = item,
        },
        None => {
            table.insert(key, item);
        }
    }
}

/// Gives every table without an id the lowest free `cam-N`, and puts the
/// id first in a new table.
fn assign_ids(tables: &mut [Table]) {
    let mut used: BTreeSet<String> = tables
        .iter()
        .filter_map(|t| t.get("id").and_then(Item::as_str).map(str::to_owned))
        .collect();
    for table in tables.iter_mut().filter(|t| !t.contains_key("id")) {
        let id = (1..)
            .map(|n| format!("cam-{n}"))
            .find(|id| !used.contains(id))
            .unwrap_or_default();
        used.insert(id.clone());
        let mut with_id = Table::new();
        with_id.insert("id", value(id));
        for (key, item) in table.iter() {
            with_id.insert(key, item.clone());
        }
        *table = with_id;
    }
}

/// Points `[output] audio_source` at what is left (see the parent module's
/// invariants): kept when it names an audio input, however the file spells
/// that list ([`sound`], "Two spellings"), else the new video file's
/// source, or removed for cameras. Unset stays unset.
fn fix_audio_source(doc: &mut DocumentMut, choice: &Choice, ids: &[String]) {
    let inputs = sound::ids(doc, "audio_inputs");
    let Some(output) = doc.get_mut("output").and_then(Item::as_table_like_mut) else {
        return;
    };
    let Some(source) = output.get("audio_source").and_then(Item::as_str) else {
        return;
    };
    if inputs.contains(source) {
        return;
    }
    match (choice, ids.first()) {
        (Choice::File(_), Some(id)) => {
            if let Some(slot) = output.get_mut("audio_source")
                && let Some(old) = slot.as_value_mut()
            {
                let mut new = toml_edit::Value::from(id.as_str());
                *new.decor_mut() = old.decor().clone();
                *old = new;
            }
        }
        _ => {
            output.remove("audio_source");
        }
    }
}

/// The capture mode a source table asks for, when it is one of [`MODES`].
fn mode_of(table: &Table) -> Option<Mode> {
    let int = |key| table.get(key).and_then(Item::as_integer);
    let width = u32::try_from(int("width")?).ok()?;
    let height = u32::try_from(int("height")?).ok()?;
    let fps = match table.get("fps")? {
        item if item.is_integer() => item.as_integer()? as f64,
        item => item.as_float()?,
    };
    MODES
        .into_iter()
        .find(|m| m.width == width && m.height == height && m.fps == fps)
}
