//! The Output settings as the studio file spells them: keys of `[output]`.
//!
//! # Theory
//!
//! Each setting is one key, and a key is written only when its value
//! changes, so the comments on the others and their order stay as they
//! were. A missing key reads as the engine's default
//! ([`OutputSettings::default`]), which is what the engine would run with.
//!
//! The two destinations are text the operator may clear. An emptied one is
//! written as an empty string, which the engine reads as none, rather than
//! removed: the key's comments stay, and nothing is added to a file that
//! never had the key.
//!
//! The sound delay (`audio_delay_ms`) is a key of the same table, read and
//! written here by itself ([`sound_delay`], [`set_sound_delay`]): the
//! panel shows it with the sound, not with the picture and the encoder.
//!
//! A table written on one line (`output = { fps = 30 }`) takes a new key
//! at its end. What stands before its closing brace (a space, or none) is
//! kept with the value that was last, and would then stand before the new
//! comma; it belongs to the brace, so it is moved to the value that is
//! last now ([`Brace`]). Nothing else of such a table is touched: a key
//! that was not written keeps its spacing, however the operator set it.
//!
//! # Invariants
//!
//! * Reading a file and writing the value back changes nothing.
//! * The stream address is written as typed and appears in no message
//!   here: it carries the stream key.

use ac_engine::{EncoderSetting, OutputSettings};
use toml_edit::{DocumentMut, Item, Table, TableLike, value};

use super::super::Output;
use super::set_value;

/// The output settings `doc` gives, the engine's defaults where it gives
/// none.
pub fn current(doc: &DocumentMut) -> Output {
    let default = OutputSettings::default();
    let table = doc.get("output").and_then(Item::as_table_like);
    let get = |key| table.and_then(|t| t.get(key));
    let number = |key, default: u32| {
        get(key)
            .and_then(Item::as_integer)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(default)
    };
    let text = |key| {
        get(key)
            .and_then(Item::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    Output {
        width: number("width", default.width),
        height: number("height", default.height),
        fps: number("fps", default.fps),
        video_bitrate_kbps: number("video_bitrate_kbps", default.video_bitrate_kbps),
        encoder: get("encoder")
            .and_then(Item::as_str)
            .and_then(encoder_named)
            .unwrap_or(default.encoder),
        stream: text("rtmp_url"),
        recording: text("record_path"),
    }
}

/// The sound delay `doc` gives, in milliseconds: none where it gives
/// none, or a number that is no count of milliseconds.
pub fn sound_delay(doc: &DocumentMut) -> i32 {
    doc.get("output")
        .and_then(Item::as_table_like)
        .and_then(|t| t.get("audio_delay_ms"))
        .and_then(Item::as_integer)
        .and_then(|n| i32::try_from(n).ok())
        .unwrap_or(OutputSettings::default().audio_delay_ms)
}

/// Writes the sound delay `ms` into `doc`.
pub fn set_sound_delay(doc: &mut DocumentMut, ms: i32) {
    let brace = Brace::of(doc);
    set_value(table(doc), "audio_delay_ms", value(i64::from(ms)));
    brace.keep(doc);
}

/// What stands before the closing brace of a one-line `output` table,
/// taken before keys are written so that it can be put back there after;
/// see the module docs.
struct Brace {
    /// The key the table ended with and the blank text between its value
    /// and the brace; none for a table of its own lines, an empty one, or
    /// one whose last value is followed by more than blanks.
    last: Option<(String, String)>,
}

impl Brace {
    /// What stands before the closing brace of `doc`'s `output` table now.
    fn of(doc: &DocumentMut) -> Self {
        let inline = doc.get("output").and_then(Item::as_inline_table);
        let last = inline.and_then(|t| t.iter().last()).and_then(|(key, v)| {
            let suffix = v.decor().suffix().and_then(|s| s.as_str())?;
            suffix
                .trim()
                .is_empty()
                .then(|| (key.to_owned(), suffix.to_owned()))
        });
        Self { last }
    }

    /// Puts it back before the brace of `doc`'s `output` table: off the
    /// value that was last and onto the value that is last now, which is
    /// the same one unless keys were added behind it.
    fn keep(self, doc: &mut DocumentMut) {
        let Some((key, blank)) = self.last else {
            return;
        };
        let Some(inline) = doc.get_mut("output").and_then(Item::as_inline_table_mut) else {
            return;
        };
        if let Some(value) = inline.get_mut(&key) {
            value.decor_mut().set_suffix("");
        }
        if let Some((_, value)) = inline.iter_mut().last() {
            value.decor_mut().set_suffix(blank);
        }
    }
}

/// Writes into `doc` every setting of `wanted` that differs from `now`,
/// what the file gives.
pub fn write(doc: &mut DocumentMut, wanted: &Output, now: &Output) {
    let brace = Brace::of(doc);
    let output = table(doc);
    let numbers = [
        ("width", wanted.width, now.width),
        ("height", wanted.height, now.height),
        ("fps", wanted.fps, now.fps),
        (
            "video_bitrate_kbps",
            wanted.video_bitrate_kbps,
            now.video_bitrate_kbps,
        ),
    ];
    for (key, wanted, now) in numbers {
        if wanted != now {
            set_value(output, key, value(i64::from(wanted)));
        }
    }
    if wanted.encoder != now.encoder {
        set_value(output, "encoder", value(encoder_name(wanted.encoder)));
    }
    let texts = [
        ("rtmp_url", &wanted.stream, &now.stream),
        ("record_path", &wanted.recording, &now.recording),
    ];
    for (key, wanted, now) in texts {
        // An emptied destination stays as "" (none) so its comments stay.
        if wanted != now && (!wanted.is_empty() || output.contains_key(key)) {
            set_value(output, key, value(wanted.as_str()));
        }
    }
    brace.keep(doc);
}

/// The `[output]` table of `doc`, made at the end of the file when there
/// is none: after the last table in document order, whichever table was
/// added to the document last (see [`super`] on positions).
pub fn table(doc: &mut DocumentMut) -> &mut dyn TableLike {
    if doc.get("output").and_then(Item::as_table_like).is_none() {
        let last = doc
            .iter()
            .flat_map(|(_, item)| match item {
                Item::Table(table) => vec![table.position()],
                Item::ArrayOfTables(list) => list.iter().map(Table::position).collect(),
                _ => Vec::new(),
            })
            .flatten()
            .max();
        let mut table = Table::new();
        table.set_position(last.map(|p| p + 1));
        doc.insert("output", Item::Table(table));
    }
    doc.get_mut("output")
        .and_then(Item::as_table_like_mut)
        .expect("the table was just made")
}

/// The encoder the config calls `name`.
fn encoder_named(name: &str) -> Option<EncoderSetting> {
    [
        EncoderSetting::Auto,
        EncoderSetting::Libx264,
        EncoderSetting::Videotoolbox,
    ]
    .into_iter()
    .find(|e| encoder_name(*e) == name)
}

/// What the config calls `encoder`.
fn encoder_name(encoder: EncoderSetting) -> &'static str {
    match encoder {
        EncoderSetting::Auto => "auto",
        EncoderSetting::Libx264 => "libx264",
        EncoderSetting::Videotoolbox => "videotoolbox",
    }
}
