//! What the form that marks areas to ignore says in words: its lines for
//! the operator and the names its parts have for a screen reader (and
//! for the tests, which find them by those names).
//!
//! # Theory
//!
//! The form shows what Apply would do before it does anything, and a
//! sentence is the part of that which does not depend on seeing the
//! picture: how many subjects the areas as drawn would take
//! ([`outcome`]), where each area lies ([`area_line`]), and whether
//! Apply saves ([`unsaved_line`]). Numbers are said as the operator
//! thinks of a picture, in percent of it from its left and top, and a
//! count of one is said in the singular.
//!
//! # Invariants
//!
//! * A line is a pure function of what it is given: the same areas and
//!   subjects give the same words.
//! * [`outcome`] counts by the engine's own rule ([`taken`]: a subject's
//!   box or the box the detector last gave it, four fifths inside the
//!   areas), and counts apart the subjects the engine spares while they
//!   are on air or pinned.
//! * An area's number in a line is the one painted on it: from one.

use ac_core::{IgnoredAreas, Rect};
use ac_engine::SubjectView;

/// What stands beside the button that opens the form when `marked` areas
/// are in use.
pub fn marked_line(marked: usize) -> String {
    if marked == 1 {
        "1 area marked".into()
    } else {
        format!("{marked} areas marked")
    }
}

/// The accessible name of the picture of the source named `name`, which
/// says what a drag on it does.
pub fn picture_name(name: &str) -> String {
    format!("Picture of {name}: drag to mark an area")
}

/// The accessible name of the Remove button of area `index` (from zero).
pub fn remove_name(index: usize) -> String {
    format!("Remove area {}", index + 1)
}

/// What the form says when a camera has as many areas as it can take.
pub fn full_line() -> String {
    format!(
        "A camera takes {} areas at most. Remove one to mark another.",
        IgnoredAreas::MAX
    )
}

/// What the form says in place of [`super::SAVED`] where the areas are
/// not written into a studio file, for the reason `why` (a sentence).
/// They are the running app's then: a restart of the studio keeps them
/// ([`crate::ui::shell`]), the next launch does not.
pub fn unsaved_line(why: &str) -> String {
    format!(
        "Apply puts the areas to use at once, but they are not saved: they last until Auto \
         Camera is closed. {why}"
    )
}

/// The line of area `index` (from zero) in the list: where it is on the
/// picture and how large, in percent of the picture.
pub fn area_line(index: usize, area: &Rect) -> String {
    format!(
        "Area {} · left {} %, top {} %, {} % wide, {} % high",
        index + 1,
        percent(area.x),
        percent(area.y),
        percent(area.w),
        percent(area.h)
    )
}

/// `fraction` as a number of percent, with a decimal only when it has
/// one.
fn percent(fraction: f64) -> String {
    let tenths = (fraction * 1000.0).round();
    if tenths % 10.0 == 0.0 {
        format!("{}", tenths / 10.0)
    } else {
        format!("{:.1}", tenths / 10.0)
    }
}

/// Whether `areas` take `subject` by the engine's rule for a list that
/// is newly set: its own box lies in them, or the box the detector last
/// gave it does (a tracker drifts; the store's `ignore` asks both).
pub fn taken(subject: &SubjectView, areas: &IgnoredAreas) -> bool {
    areas.ignores(&subject.bbox) || areas.ignores(&subject.anchor)
}

/// What Apply would do to the subjects `here` (the source's) with
/// `areas`, in a line for the operator; nothing when no subject lies in
/// them. A subject on program or preview, or pinned, is not given up by
/// the engine ([`ac_engine::EngineCommand::SetIgnored`]) and is counted
/// apart: it stays a subject that the detector no longer finds there,
/// and goes as any such subject does.
pub fn outcome(here: &[&SubjectView], areas: &IgnoredAreas) -> Option<String> {
    let inside: Vec<&&SubjectView> = here.iter().filter(|s| taken(s, areas)).collect();
    let spared = inside.iter().filter(|s| s.protected || s.pinned).count();
    let go = inside.len() - spared;
    let subjects = |n: usize| if n == 1 { "subject" } else { "subjects" };
    let mut parts = Vec::new();
    if go > 0 {
        let verb = if go == 1 { "lies" } else { "lie" };
        parts.push(format!(
            "{go} {} here {verb} in these areas and will be given up.",
            subjects(go)
        ));
    }
    if spared > 0 {
        let (verb, it) = if spared == 1 {
            ("stays", "it")
        } else {
            ("stay", "them")
        };
        parts.push(format!(
            "{spared} {} on air or pinned {verb} for now; the detector will not find {it} \
             there again.",
            subjects(spared)
        ));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}
