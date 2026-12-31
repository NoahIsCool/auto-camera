//! Whether a frame had what the Output panel says of the output's end in
//! sight ([`Console::end_in_sight`]): a window that goes later reads that
//! to know whether its operator can have read those words.

use std::path::Path;

use ac_engine::{PartEnd, RecordingPart};
use ac_output::RecordingEnd;

use super::*;

/// The reason in the status line of [`ended`].
const REASON: &str = "no space left on the device";

/// The last line that the Output panel draws of [`ended`].
const LAST: &str = "show-2.mp4";

/// A snapshot whose output failed and left a note and two files to read.
fn ended() -> EngineSnapshot {
    let cut = |name: &str| RecordingPart {
        path: Path::new("/Volumes/Shows").join(name),
        end: PartEnd::Interrupted(Some(RecordingEnd::Cut)),
        lost: None,
    };
    let mut snap = snapshot();
    snap.output.state = OutputState::Failed(REASON.into());
    snap.output.finish_note = Some("The recording had stopped during the show.".into());
    snap.output.recordings = [cut("show.mp4"), cut(LAST)].into();
    snap
}

/// Where `h` drew the Output panel's status line: the one line with
/// [`REASON`] that is in the side panel (the alarm in the status bar
/// gives the reason too).
fn status(h: &Harness<'_, Window>) -> egui::Rect {
    let side = h.get_by_label("OUTPUT").rect().left();
    let mut lines = h.get_all_by_label_contains(REASON).map(|line| line.rect());
    lines
        .find(|line| line.left() >= side)
        .expect("the status line")
}

/// The bottom of what the side panel of `h` shows: the top of the status
/// bar, where the alarm stands.
fn fold(h: &Harness<'_, Window>) -> f32 {
    let side = h.get_by_label("OUTPUT").rect().left();
    let mut lines = h.get_all_by_label_contains(REASON).map(|line| line.rect());
    let alarm = lines.find(|line| line.left() < side).expect("the alarm");
    alarm.top()
}

#[test]
fn a_window_that_shows_all_of_the_output_panel_has_the_end_in_sight() {
    let mut h = sized(ended(), vec2(1440.0, 1200.0));
    h.run();
    let fold = fold(&h);
    let last = h.get_by_label_contains(LAST).rect();
    assert!(last.bottom() <= fold, "{last:?} above {fold}");
    assert!(h.state().console.end_in_sight());
    // Whatever the output's state: the console says what was in sight,
    // and what that was the end of is the reader's to know.
    h.state_mut().snap = snapshot();
    h.run();
    assert!(h.state().console.end_in_sight());
}

#[test]
fn words_that_the_side_panel_cuts_off_are_not_in_sight() {
    // The window as it opens shows the status line of this end, and
    // not the last of its files: the side panel scrolls.
    let mut h = window(ended());
    h.run();
    let fold = fold(&h);
    let (first, last) = (status(&h), h.get_by_label_contains(LAST).rect());
    assert!(first.bottom() <= fold, "{first:?} above {fold}");
    assert!(last.bottom() > fold, "{last:?} under {fold}");
    assert!(!h.state().console.end_in_sight(), "not all of it");
    // Scrolled to the last line, all of it is in sight.
    h.get_by_label_contains(LAST).scroll_to_me();
    h.run();
    let (first, last) = (status(&h), h.get_by_label_contains(LAST).rect());
    assert!(last.bottom() <= fold, "{last:?} above {fold}");
    assert!(first.top() >= 0.0, "{first:?}");
    assert!(h.state().console.end_in_sight());
    // Scrolled back to the top of the panel, it is not again.
    h.get_by_label("DIRECTOR").scroll_to_me();
    h.run();
    assert!(!h.state().console.end_in_sight());
    // In a window so low that the Output panel begins under the fold,
    // nothing of it is.
    let mut h = sized(ended(), vec2(1100.0, 420.0));
    let top = status(&h).top();
    assert!(top > self::fold(&h), "{top}");
    assert!(!h.state().console.end_in_sight());
    h.get_by_label_contains(LAST).scroll_to_me();
    h.run();
    assert!(h.state().console.end_in_sight());
    // And in one lower than those words are tall, the first of them is
    // cut off above when the last shows: never all of it.
    let mut h = sized(ended(), vec2(1100.0, 200.0));
    h.get_by_label_contains(LAST).scroll_to_me();
    h.run();
    let (first, last) = (status(&h), h.get_by_label_contains(LAST).rect());
    let fold = self::fold(&h);
    assert!(last.bottom() <= fold, "{last:?} above {fold}");
    let roof = h.get_by_label(header::SOURCES).rect().bottom();
    assert!(first.top() < roof, "{first:?} under the header, {roof}");
    assert!(!h.state().console.end_in_sight());
}

#[test]
fn a_form_over_the_console_takes_the_end_out_of_sight() {
    let mut h = sized(ended(), vec2(1440.0, 1200.0));
    h.run();
    assert!(h.state().console.end_in_sight());
    // The source picker or the Settings panel lies over the console.
    h.state_mut().console.block(true);
    h.run();
    assert!(!h.state().console.end_in_sight());
    h.state_mut().console.block(false);
    h.run();
    assert!(h.state().console.end_in_sight());
}
