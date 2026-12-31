//! The notes about a show's recording files, from lists made by hand;
//! that the watcher gives them with the output's other notes is in the
//! watcher's tests.

use ac_engine::PartEnd;
use ac_output::RecordingEnd;

use super::*;

/// The file `name` of a show, ended as `end`.
fn part(name: &str, end: PartEnd) -> RecordingPart {
    RecordingPart {
        path: PathBuf::from("/Volumes/Shows").join(name),
        end,
        lost: None,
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

/// What `noted` adds for `parts`, as a list of the engine's that it
/// has not seen yet.
fn seen(noted: &mut Noted, parts: &[RecordingPart]) -> Vec<Note> {
    let mut notes = Vec::new();
    noted.observe(&parts.to_vec().into(), &mut notes);
    notes
}

/// The warning for `show.mp4`, cut where its encoder died.
const CUT: &str = "recording /Volumes/Shows/show.mp4: stops where the output stopped \
                   unexpectedly: its last moments may be missing";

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
fn a_list_that_is_seen_again_is_not_read_again() {
    // The engine hands out one list until it changes, and the watcher
    // keeps it to know it by: nothing is noted a second time.
    let list: Arc<[RecordingPart]> = vec![part("show.mp4", cut())].into();
    let mut noted = Noted::default();
    let mut notes = Vec::new();
    noted.observe(&list, &mut notes);
    assert_eq!(notes, [(Level::WARN, CUT.to_owned())]);
    assert_eq!(Arc::strong_count(&list), 2, "the watcher holds the list");
    noted.observe(&list, &mut notes);
    noted.observe(&list, &mut notes);
    assert_eq!(notes.len(), 1);
    assert_eq!(Arc::strong_count(&list), 2);
    // The next list takes its place, and what was told stays told.
    let next: Arc<[RecordingPart]> = list.to_vec().into();
    noted.observe(&next, &mut notes);
    assert_eq!(notes.len(), 1);
    assert_eq!(Arc::strong_count(&list), 1);
    assert_eq!(Arc::strong_count(&next), 2);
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
fn a_recording_lost_in_mid_show_has_its_line_when_it_is_lost() {
    let lost = |end| RecordingPart {
        lost: Some("the disk is full".into()),
        ..part("show.mp4", end)
    };
    let stopped = || {
        let said = "recording /Volumes/Shows/show.mp4: stopped during the show (the disk is full)";
        (Level::WARN, said.to_owned())
    };
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[part("show.mp4", PartEnd::Open)]), []);
    // The session streams on, perhaps for an hour: the line is written
    // now, and once.
    assert_eq!(seen(&mut noted, &[lost(PartEnd::Open)]), [stopped()]);
    assert_eq!(seen(&mut noted, &[lost(PartEnd::Open)]), []);
    // The output stops by itself, and the finish has nothing to add:
    // the file holds the show up to the loss.
    assert_eq!(seen(&mut noted, &[lost(PartEnd::Checking)]), []);
    let gave_up = RecordingEnd::GivenUp("the disk is full".into());
    let closed = [lost(PartEnd::Interrupted(Some(gave_up)))];
    assert_eq!(seen(&mut noted, &closed), []);
    assert_eq!(seen(&mut noted, &closed), []);
    // A loss that is first seen with its session over is noted then.
    assert_eq!(seen(&mut Noted::default(), &closed), [stopped()]);
    // The file proves to hold nothing: that is news, and it is told
    // under the file's name, which the line of the loss gave as that of
    // a file with the show up to there.
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[lost(PartEnd::Open)]), [stopped()]);
    let never = || RecordingEnd::NeverBegun("the disk is full".into());
    let closed = [lost(PartEnd::Interrupted(Some(never())))];
    let unrecorded = || {
        let said = "recording /Volumes/Shows/show.mp4: nothing was recorded (the disk is full)";
        (Level::WARN, said.to_owned())
    };
    assert_eq!(seen(&mut noted, &closed), [unrecorded()]);
    assert_eq!(seen(&mut noted, &closed), []);
    // So it is when the loss and the end are first seen together.
    assert_eq!(seen(&mut Noted::default(), &closed), [unrecorded()]);
    // And when the finish found the file empty without a word of
    // ffmpeg's: the reason is the one the loss was told with.
    let emptied = [lost(PartEnd::Stopped(Some(RecordingEnd::Empty)))];
    assert_eq!(seen(&mut Noted::default(), &emptied), [unrecorded()]);
    // The restart loses its recording the same way, under the name
    // that is free again: another part, and another line, although it
    // ends as the one before did.
    let again = [closed[0].clone(), lost(PartEnd::Open)];
    assert_eq!(seen(&mut noted, &again), [stopped()]);
    let both = [closed[0].clone(), closed[0].clone()];
    assert_eq!(seen(&mut noted, &both), [unrecorded()]);
    assert_eq!(seen(&mut noted, &both), []);
    // A part of which no loss was told is told without a name: a
    // restart that had to go on without the recording never had a file
    // of its own, and the name it was asked under is the first file's.
    let without = part("show.mp4", PartEnd::Interrupted(Some(never())));
    assert_eq!(
        seen(&mut Noted::default(), &[without]),
        [(
            Level::WARN,
            "recording: a part of the show was not recorded (the disk is full)".to_owned()
        )]
    );
    // One that had no reason to give has its line without one.
    let empty = part("show.mp4", PartEnd::Interrupted(Some(RecordingEnd::Empty)));
    assert_eq!(
        seen(&mut Noted::default(), &[empty]),
        [(
            Level::WARN,
            "recording: a part of the show was not recorded".to_owned()
        )]
    );
    // And the part of a session that was given no frame is forgotten
    // by the engine: nothing more is said of it.
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[lost(PartEnd::Open)]).len(), 1);
    assert_eq!(seen(&mut noted, &[]), []);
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
    // A file of another name is another file, also when it ends as the
    // one before did and no list was seen in between; one of the same
    // name is then not known apart (a show shorter than a look).
    let mut noted = Noted::default();
    assert_eq!(seen(&mut noted, &[part("show.mp4", whole())]).len(), 1);
    assert_eq!(
        seen(&mut noted, &[part("show-2.mp4", whole())]),
        [(
            Level::INFO,
            "recording /Volumes/Shows/show-2.mp4: complete".to_owned()
        )]
    );
    assert_eq!(seen(&mut noted, &[part("show-2.mp4", whole())]), []);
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
