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
//! at its end. The space before its closing brace is kept with the value
//! that was last, and would then stand before the new comma, so it is
//! taken out there ([`tidy`]).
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
    set_value(table(doc), "audio_delay_ms", value(i64::from(ms)));
    tidy(doc);
}

/// Takes the spaces off the values of a one-line `output` table that a
/// comma now follows; see the module docs. A table of its own lines is
/// left as it is.
fn tidy(doc: &mut DocumentMut) {
    let Some(inline) = doc.get_mut("output").and_then(Item::as_inline_table_mut) else {
        return;
    };
    let last = inline.len().saturating_sub(1);
    for (_, value) in inline.iter_mut().take(last) {
        let suffix = value.decor().suffix().and_then(|s| s.as_str());
        if suffix.is_some_and(|s| !s.is_empty() && s.trim().is_empty()) {
            value.decor_mut().set_suffix("");
        }
    }
}

/// Writes into `doc` every setting of `wanted` that differs from `now`,
/// what the file gives.
pub fn write(doc: &mut DocumentMut, wanted: &Output, now: &Output) {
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
    tidy(doc);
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
