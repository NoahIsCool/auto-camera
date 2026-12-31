//! The notes about a show's recording files, from lists made by hand;
//! that the watcher gives them with the output's other notes is in the
//! watcher's tests.

use std::path::PathBuf;

use ac_engine::PartEnd;
use ac_output::RecordingEnd;

use super::*;

/// The file `name` of a show, ended as `end`.
fn part(name: &str, end: PartEnd) -> RecordingPart {
    RecordingPart {
        path: PathBuf::from("/Volumes/Shows").join(name),
        end,
    }
}

/// The end of a file whose encoder was killed.
fn cut() -> PartEnd {
    PartEnd::Interrupted(Some(RecordingEnd::Cut))
}

/// The end of a file the operator's Stop finished.
fn whole() -> PartEnd {
    PartEnd::Stopped(Some(RecordingEnd::Complete))
}

/// What `noted` adds for `parts`.
fn seen(noted: &mut Noted, parts: &[RecordingPart]) -> Vec<Note> {
    let mut notes = Vec::new();
    noted.observe(parts, &mut notes);
    notes
}

/// The warning for `show.mp4`, cut where its encoder died.
const CUT: &str = "recording /Volumes/Shows/show.mp4: stops where the output stopped by itself: \
                   its last moments may be missing";

#[test]
fn a_file_is_noted_once_when_its_end_is_known() {
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[]), []);
    // Being written, and being checked: nothing is known yet.
    assert_eq!(seen(&mut noted, &[part("show.mp4", PartEnd::Open)]), []);
    assert_eq!(seen(&mut noted, &[part("show.mp4", PartEnd::Checking)]), []);
    let closed = [part("show.mp4", whole())];
    assert_eq!(
        seen(&mut noted, &closed),
        [(
            Level::INFO,
            "recording /Volumes/Shows/show.mp4: complete".to_owned()
        )]
    );
    // The list stays as it is until the next show.
    assert_eq!(seen(&mut noted, &closed), []);
    assert_eq!(seen(&mut noted, &closed), []);
}

#[test]
fn a_file_that_needs_a_look_is_a_warning() {
    let mut noted = Noted::default();
    let notes = seen(&mut noted, &[part("show.mp4", cut())]);
    assert_eq!(notes, [(Level::WARN, CUT.to_owned())]);
    // One that ended in order by itself is none.
    let ended = PartEnd::Interrupted(Some(RecordingEnd::Complete));
    let notes = seen(&mut Noted::default(), &[part("show.mp4", ended)]);
    assert_eq!(notes[0].0, Level::INFO);
    // One nobody could read is.
    let notes = seen(
        &mut Noted::default(),
        &[part("show.mp4", PartEnd::Stopped(None))],
    );
    assert_eq!(
        notes,
        [(
            Level::WARN,
            "recording /Volumes/Shows/show.mp4: could not be checked: play its end to see \
             whether it is all there"
                .to_owned()
        )]
    );
}

#[test]
fn each_file_of_a_show_that_was_started_again_has_its_line() {
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[part("show.mp4", PartEnd::Open)]), []);
    // The encoder died, and the next one is up before the first file
    // was read.
    let list = [
        part("show.mp4", PartEnd::Checking),
        part("show-2.mp4", PartEnd::Open),
    ];
    assert_eq!(seen(&mut noted, &list), []);
    let list = [part("show.mp4", cut()), part("show-2.mp4", PartEnd::Open)];
    assert_eq!(seen(&mut noted, &list), [(Level::WARN, CUT.to_owned())]);
    assert_eq!(seen(&mut noted, &list), []);
    // The Stop: the second file's line, and not the first's again.
    let list = [part("show.mp4", cut()), part("show-2.mp4", whole())];
    assert_eq!(
        seen(&mut noted, &list),
        [(
            Level::INFO,
            "recording /Volumes/Shows/show-2.mp4: complete".to_owned()
        )]
    );
    // Two files that close between two looks: a line each, in order.
    let notes = seen(&mut Noted::default(), &list);
    let texts: Vec<&str> = notes.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(
        texts,
        [CUT, "recording /Volumes/Shows/show-2.mp4: complete"]
    );
}

#[test]
fn the_next_show_is_noted_anew() {
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[part("show.mp4", whole())]).len(), 1);
    // The file was moved away, and the next show took its name: seen
    // open in between, it is noted again when it ends the same way.
    assert_eq!(seen(&mut noted, &[part("show.mp4", PartEnd::Open)]), []);
    assert_eq!(seen(&mut noted, &[part("show.mp4", whole())]).len(), 1);
    // A list that was empty in between does the same.
    assert_eq!(seen(&mut noted, &[]), []);
    assert_eq!(seen(&mut noted, &[part("show.mp4", whole())]).len(), 1);
    // And so does a file that ends otherwise than the one before it.
    assert_eq!(
        seen(&mut noted, &[part("show.mp4", cut())]),
        [(Level::WARN, CUT.to_owned())]
    );
}

#[test]
fn two_files_of_one_name_are_two_files() {
    // The first was moved away in mid-show, and the encoder started
    // again took its name.
    let mut noted = Noted::default();
    let list = [part("show.mp4", cut()), part("show.mp4", PartEnd::Open)];
    assert_eq!(seen(&mut noted, &list).len(), 1);
    let list = [part("show.mp4", cut()), part("show.mp4", cut())];
    assert_eq!(seen(&mut noted, &list), [(Level::WARN, CUT.to_owned())]);
    assert_eq!(seen(&mut noted, &list), []);
}
