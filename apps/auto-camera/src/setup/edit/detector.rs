//! The Detector setting as the studio file spells it: the `[detector]`
//! table.
//!
//! # Theory
//!
//! A detector is a table of a `kind` and that kind's own tuning keys, and
//! the kinds share none, so changing the kind replaces the table. The new
//! table is the one the example studios carry, comments included: OWLv2's
//! from `config/file-source.example.toml` and SAM 3.1's from
//! `config/sam3-sidecar.example.toml`, both embedded in the binary. Those
//! tables hold the values measured on real footage (thresholds, the SAM
//! square, the timeouts), so a detector turned on in the window runs as the
//! examples' does.
//!
//! The examples name their model files relative to their own folder
//! (`../models/…`), which is right for a studio file in that folder. For a
//! studio file anywhere else each path is resolved against the examples'
//! folder, `home`, and written absolute, so the detector finds what the
//! installer put there wherever the studio file lives.
//!
//! The table goes where the old one was and keeps the comment above it,
//! except the note this app wrote there when it turned the detector off at
//! first run ([`NOTE_START`]), which a detector chosen later makes untrue.
//!
//! One of OWLv2's tuning keys is the window's to set by itself: `tiles`,
//! whether a pass also looks closer at enlarged parts of a wide picture
//! (`"auto"`) or only at the whole picture (`"off"`). The engine reads a
//! table without the key as `"auto"`, and so does [`look_closer`]; turning
//! the switch writes that one key into the table as it stands
//! ([`set_look_closer`]), whoever wrote the rest of it.
//!
//! # Invariants
//!
//! * The table is replaced only when the kind changes: the same kind chosen
//!   again keeps the operator's tuning keys, paths and comments.
//! * `tiles` is written only into an OWLv2 table, and only when the switch
//!   differs from what the table gives: a studio file from before the key
//!   existed keeps its table as it is until the operator turns the switch
//!   off.
//! * The paths written are read by the engine as files that exist exactly
//!   when the example's, read against `home`, exist.

use std::path::Path;

use ac_engine::{DetectorSettings, StudioConfig};
use toml_edit::{DocumentMut, Item, Table, value};

use super::super::{Detector, SAM_EXAMPLE, TEMPLATE, tidy};
use super::{parse, set_value};

/// The first line of the note above a `[detector]` this app turned off
/// when it made the studio file; the note runs to the end of its comment
/// block.
pub const NOTE_START: &str = "# The detector was turned off when this file was made";

/// The same line as builds before the Settings panel wrote it.
const OLD_NOTE_START: &str =
    "# The example's OWLv2 detector was turned off when this file was made";

/// Which detector `doc` runs: off when it has no `[detector]` table or a
/// kind this build does not know.
pub fn current(doc: &DocumentMut) -> Detector {
    let kind = doc
        .get("detector")
        .and_then(Item::as_table_like)
        .and_then(|t| t.get("kind"))
        .and_then(Item::as_str);
    match kind {
        Some("owl") => Detector::Owl,
        Some("sidecar") => Detector::Sam,
        Some("synthetic") => Detector::Synthetic,
        _ => Detector::Off,
    }
}

/// Whether the detector of `doc` looks closer for small or far-away
/// subjects: an OWLv2 table does unless its `tiles` is `"off"` (the engine
/// reads a table without the key as `"auto"`), and any other detector, which
/// has no such key, is said to (see [`Settings::look_closer`]).
///
/// [`Settings::look_closer`]: super::super::Settings::look_closer
pub fn look_closer(doc: &DocumentMut) -> bool {
    let table = doc.get("detector").and_then(Item::as_table_like);
    let text = |key| table.and_then(|t| t.get(key)).and_then(Item::as_str);
    !(text("kind") == Some("owl") && text("tiles") == Some("off"))
}

/// Writes whether the OWLv2 detector of `doc` looks closer as its `tiles`
/// key: in place, keeping its comment, when the key is there, and as the
/// table's last key when it is not. A detector of another kind has no such
/// key and is left as it is.
pub fn set_look_closer(doc: &mut DocumentMut, on: bool) {
    let Some(table) = doc
        .get_mut("detector")
        .and_then(Item::as_table_like_mut)
        .filter(|t| t.get("kind").and_then(Item::as_str) == Some("owl"))
    else {
        return;
    };
    set_value(table, "tiles", value(if on { "auto" } else { "off" }));
}

/// Replaces the `[detector]` table of `doc`, a studio file in the folder
/// `dir`, with `detector`'s (see the module docs); `home` is the folder the
/// examples' paths are read against. The error says why it cannot be.
pub fn write(
    doc: &mut DocumentMut,
    detector: Detector,
    dir: &Path,
    home: &Path,
) -> Result<(), String> {
    let mut table = match detector {
        Detector::Off => kind_only("none"),
        Detector::Synthetic => kind_only("synthetic"),
        Detector::Owl => example(TEMPLATE, dir, home)?,
        Detector::Sam => example(SAM_EXAMPLE, dir, home)?,
    };
    let old = doc.get("detector").and_then(Item::as_table);
    table.set_position(old.and_then(Table::position));
    let above = old
        .and_then(|t| t.decor().prefix())
        .and_then(|p| p.as_str())
        .map_or_else(|| "\n".to_owned(), without_note);
    table.decor_mut().set_prefix(above);
    doc.insert("detector", Item::Table(table));
    Ok(())
}

/// A detector table of `kind` alone.
fn kind_only(kind: &str) -> Table {
    let mut table = Table::new();
    table.insert("kind", value(kind));
    table
}

/// The `[detector]` table of the example studio `text`, its paths placed
/// for a studio file in `dir` (see the module docs).
fn example(text: &str, dir: &Path, home: &Path) -> Result<Table, String> {
    let broken = |why: String| format!("the built-in example studio cannot be read: {why}");
    let doc = parse(text).map_err(broken)?;
    let mut table = doc
        .get("detector")
        .and_then(Item::as_table)
        .cloned()
        .ok_or_else(|| broken("it has no detector".into()))?;
    if dir == home {
        return Ok(table);
    }
    // The engine's own reading says which values are paths and what they
    // resolve to, so nothing here has to know a detector's keys' meaning.
    let mut config = StudioConfig::parse(text, false).map_err(broken)?;
    config.resolve_paths(home);
    match &config.detector {
        DetectorSettings::Owl {
            model,
            text_encoder,
            tokenizer,
            ..
        } => {
            let paths = [
                ("model", Some(model)),
                ("text_encoder", text_encoder.as_ref()),
                ("tokenizer", Some(tokenizer)),
            ];
            for (key, path) in paths {
                if let Some(path) = path.and_then(|p| tidy(p).to_str().map(str::to_owned)) {
                    set_value(&mut table, key, value(path));
                }
            }
        }
        DetectorSettings::Sidecar(sidecar) => {
            let Some(written) = table.get_mut("command").and_then(Item::as_array_mut) else {
                return Ok(table);
            };
            for (slot, resolved) in written.iter_mut().zip(&sidecar.command) {
                // Resolving changes the path arguments and nothing else.
                if slot.as_str() != Some(resolved.as_str())
                    && let Some(path) = tidy(Path::new(resolved)).to_str()
                {
                    let mut new = toml_edit::Value::from(path);
                    *new.decor_mut() = slot.decor().clone();
                    *slot = new;
                }
            }
        }
        DetectorSettings::None | DetectorSettings::Synthetic { .. } => {}
    }
    Ok(table)
}

/// `above`, the text before a `[detector]` header, without the note this
/// app wrote there (from [`NOTE_START`] to the end of its comment block).
pub fn without_note(above: &str) -> String {
    let mut out = String::with_capacity(above.len());
    let mut in_note = false;
    for line in above.split_inclusive('\n') {
        if line.starts_with(NOTE_START) || line.starts_with(OLD_NOTE_START) {
            in_note = true;
        } else if !line.starts_with('#') {
            in_note = false;
        }
        if !in_note {
            out.push_str(line);
        }
    }
    out
}
