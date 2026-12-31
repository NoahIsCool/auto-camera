//! The lines of the list by themselves, and the colour each is drawn
//! in; that the card draws them is in the console's tests.

use ac_engine::PartEnd;
use ac_output::RecordingEnd;
use eframe::egui;

use super::*;

/// The `n`th file of a show, ended as `end`: `show.mp4`, `show-2.mp4`.
fn part(n: usize, end: PartEnd) -> RecordingPart {
    let name = match n {
        1 => "show.mp4".to_owned(),
        n => format!("show-{n}.mp4"),
    };
    RecordingPart {
        path: PathBuf::from("/Volumes/Shows").join(name),
        end,
        lost: None,
    }
}

/// [`part`], of a recording that stopped in mid-show on a full disk.
fn lost(n: usize, end: PartEnd) -> RecordingPart {
    RecordingPart {
        lost: Some("the disk is full".into()),
        ..part(n, end)
    }
}

/// How a recording reads that ffmpeg gave up on a full disk.
fn gave_up() -> RecordingEnd {
    RecordingEnd::GivenUp("the disk is full".into())
}

/// The end of a file whose encoder was killed.
fn cut() -> PartEnd {
    PartEnd::Interrupted(Some(RecordingEnd::Cut))
}

/// The end of a file the operator's Stop finished.
fn whole() -> PartEnd {
    PartEnd::Stopped(Some(RecordingEnd::Complete))
}

/// The line of the first file of a show when its encoder was killed.
const CUT: &str =
    "show.mp4: stops where the output stopped unexpectedly: its last moments may be missing";

/// A show of `files` files: every encoder but the last was killed, and
/// the last is still writing.
fn show_of(files: usize) -> Vec<RecordingPart> {
    (1..=files)
        .map(|n| part(n, if n < files { cut() } else { PartEnd::Open }))
        .collect()
}

/// The texts of `lines`.
fn texts(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

/// The colour that [`show`] gives each text it paints for `parts`: the
/// colour the text was given, or `None` for the theme's own.
fn painted(parts: &[RecordingPart]) -> Vec<(String, Option<egui::Color32>)> {
    let ctx = egui::Context::default();
    let out = ctx.run_ui(egui::RawInput::default(), |ui| show(ui, parts));
    let text = |clipped: &egui::epaint::ClippedShape| match &clipped.shape {
        egui::Shape::Text(t) => {
            let given = t.galley.job.sections.first().map(|s| s.format.color);
            let given = given.filter(|colour| *colour != egui::Color32::PLACEHOLDER);
            Some((t.galley.text().to_owned(), given))
        }
        _ => None,
    };
    out.shapes.iter().filter_map(text).collect()
}

#[test]
fn one_file_that_a_stop_ended_is_not_listed() {
    assert_eq!(lines(&[]), []);
    assert_eq!(lines(&[part(1, PartEnd::Open)]), []);
    assert_eq!(lines(&[part(1, whole())]), []);
    // Whatever became of it: the state and its note say so.
    let stopped_cut = PartEnd::Stopped(Some(RecordingEnd::Cut));
    assert_eq!(lines(&[part(1, stopped_cut)]), []);
    // Nor one file whose recording was lost in mid-show, while its
    // session runs or after a Stop: the header says so of the one, and
    // the note of the finish of the other.
    assert_eq!(lines(&[lost(1, PartEnd::Open)]), []);
    assert_eq!(lines(&[lost(1, PartEnd::Stopped(Some(gave_up())))]), []);
}

#[test]
fn a_recording_lost_before_the_output_stopped_by_itself_has_its_line() {
    // Nothing else on the card speaks of this file once its session is
    // over: no header pill, no alarm, and no note without a Stop.
    let said = "show.mp4: stopped during the show (the disk is full)";
    for end in [PartEnd::Checking, PartEnd::Interrupted(Some(gave_up()))] {
        let shown = lines(&[lost(1, end)]);
        assert_eq!(texts(&shown), [said]);
        assert!(shown[0].doubtful);
        assert_eq!(shown[0].path, Some("/Volumes/Shows/show.mp4".into()));
    }
}

#[test]
fn a_part_of_the_show_that_was_never_recorded_is_said_above_the_files() {
    let never = || PartEnd::Interrupted(Some(RecordingEnd::NeverBegun("the disk is full".into())));
    let unrecorded = "A part of the show was not recorded (the disk is full)";
    // The first session never recorded and stopped by itself, the next
    // one records under the name that was free again: one file, and a
    // line that is no file's.
    let parts = [lost(1, never()), part(1, whole())];
    let shown = lines(&parts);
    assert_eq!(texts(&shown), [unrecorded, "show.mp4: complete"]);
    assert_eq!(
        shown[0],
        Line {
            text: unrecorded.into(),
            doubtful: true,
            path: None,
        }
    );
    assert!(!shown[1].doubtful);
    // By itself, when no session recorded after it, it is all there is
    // of the show.
    let nothing = "Nothing of the show was recorded (the disk is full)";
    assert_eq!(
        lines(&[lost(1, never())]),
        [Line {
            text: nothing.into(),
            doubtful: true,
            path: None,
        }]
    );
    // Such a part is no file: the heading and the count are of files.
    let parts = [part(1, cut()), lost(2, never()), part(2, whole())];
    assert_eq!(
        texts(&lines(&parts)),
        [
            unrecorded,
            "Recorded in 2 files, with a gap between them:",
            CUT,
            "show-2.mp4: complete",
        ]
    );
    // Neighbours are one stretch of the show, however many sessions
    // failed in it, and its reason is the newest that is known: an
    // empty file of a session that had frames has none to give.
    let empty = || PartEnd::Interrupted(Some(RecordingEnd::Empty));
    let parts = [
        lost(1, never()),
        lost(1, never()),
        part(1, empty()),
        part(1, whole()),
    ];
    assert_eq!(texts(&lines(&parts)), [unrecorded, "show.mp4: complete"]);
    // When that is all the show has, the Stop's own part included, it
    // is not a part of the show that is missing.
    let stopped = PartEnd::Stopped(Some(RecordingEnd::NeverBegun("the disk is full".into())));
    assert_eq!(
        texts(&lines(&[lost(1, never()), lost(1, stopped)])),
        [nothing]
    );
    // Several stretches, with files between them, are said together.
    let other = PartEnd::Interrupted(Some(RecordingEnd::NeverBegun(
        "the drive was unplugged".into(),
    )));
    let parts = [
        lost(1, never()),
        part(1, cut()),
        part(2, other),
        part(2, PartEnd::Open),
    ];
    assert_eq!(
        texts(&lines(&parts)),
        [
            "2 parts of the show were not recorded (the drive was unplugged)",
            "Recorded in 2 files, with a gap between them:",
            CUT,
            "show-2.mp4: being written",
        ]
    );
    let parts = [part(1, empty()), part(1, whole())];
    assert_eq!(
        texts(&lines(&parts)),
        ["A part of the show was not recorded", "show.mp4: complete"]
    );
    // One that the operator's Stop ended, alone: the state says it.
    let stopped = PartEnd::Stopped(Some(RecordingEnd::NeverBegun("the disk is full".into())));
    assert_eq!(lines(&[lost(1, stopped)]), []);
    // In a long list the files are counted as ever, and it is not one.
    let mut long = show_of(MAX_ROWS + 2);
    long.insert(3, lost(4, never()));
    let shown = lines(&long);
    assert_eq!(shown[0].text, unrecorded);
    assert_eq!(
        shown[1].text,
        format!(
            "Recorded in {} files, with gaps between them:",
            MAX_ROWS + 2
        )
    );
    assert_eq!(
        shown[2].text,
        "2 earlier files, all of them to look at: the log names each"
    );
    assert_eq!(shown.len(), MAX_ROWS + 3);
}

#[test]
fn one_file_that_stops_where_the_output_stopped_has_a_line() {
    let shown = lines(&[part(1, cut())]);
    assert_eq!(
        shown,
        [Line {
            text: CUT.into(),
            doubtful: true,
            path: Some("/Volumes/Shows/show.mp4".into()),
        }]
    );
    // While its end is being read it is listed, and nothing is amber.
    let checking = lines(&[part(1, PartEnd::Checking)]);
    assert_eq!(texts(&checking), ["show.mp4: being checked"]);
    assert!(!checking[0].doubtful);
    // One that ended in order is no cause for a look.
    let ended = PartEnd::Interrupted(Some(RecordingEnd::Complete));
    let shown = lines(&[part(1, ended)]);
    assert_eq!(
        texts(&shown),
        ["show.mp4: complete up to where the output stopped unexpectedly"]
    );
    assert!(!shown[0].doubtful);
}

#[test]
fn a_show_in_several_files_lists_each_under_a_heading() {
    let parts = [part(1, cut()), part(2, PartEnd::Open)];
    let shown = lines(&parts);
    assert_eq!(
        texts(&shown),
        [
            "Recorded in 2 files, with a gap between them:",
            CUT,
            "show-2.mp4: being written",
        ]
    );
    let doubtful: Vec<bool> = shown.iter().map(|line| line.doubtful).collect();
    assert_eq!(doubtful, [false, true, false]);
    assert_eq!(shown[0].path, None);
    assert_eq!(shown[2].path, Some("/Volumes/Shows/show-2.mp4".into()));
    // After the Stop: two files, the second whole.
    let parts = [part(1, cut()), part(2, whole())];
    assert_eq!(texts(&lines(&parts))[2], "show-2.mp4: complete");
    // Two whole files are still two files to collect.
    let ended = PartEnd::Interrupted(Some(RecordingEnd::Complete));
    let shown = lines(&[part(1, ended), part(2, whole())]);
    assert_eq!(shown.len(), 3);
    assert!(shown.iter().all(|line| !line.doubtful));
    // Three files have two gaps.
    let shown = lines(&show_of(3));
    assert_eq!(
        shown[0].text,
        "Recorded in 3 files, with gaps between them:"
    );
}

#[test]
fn a_recording_lost_in_mid_show_is_a_line_to_look_at_while_the_show_goes_on() {
    // The second file's recording stopped on a full disk; its session
    // streams on, so the engine still has it open.
    let shown = lines(&[part(1, cut()), lost(2, PartEnd::Open)]);
    assert_eq!(
        texts(&shown),
        [
            "Recorded in 2 files, with a gap between them:",
            CUT,
            "show-2.mp4: stopped during the show (the disk is full)",
        ]
    );
    assert!(shown[2].doubtful, "it is not being written any more");
}

#[test]
fn a_long_list_counts_its_oldest_files_in_one_line() {
    // Up to one file more than the rows: a line each.
    for files in [2, MAX_ROWS, MAX_ROWS + 1] {
        let shown = lines(&show_of(files));
        assert_eq!(shown.len(), files + 1, "{files} files");
        assert_eq!(shown[1].text, part(1, cut()).in_words(), "{files} files");
    }
    // The first list that counts: two files, since a count of one would
    // take the room of that file's own line.
    let shown = lines(&show_of(MAX_ROWS + 2));
    assert_eq!(shown.len(), MAX_ROWS + 2);
    assert_eq!(
        shown[1].text,
        "2 earlier files, all of them to look at: the log names each"
    );
    assert_eq!(shown[2].text, part(3, cut()).in_words());
    // Beyond that the newest keep their lines, and the rest are counted.
    let files = MAX_ROWS + 4;
    let shown = lines(&show_of(files));
    assert_eq!(shown.len(), MAX_ROWS + 2);
    assert_eq!(
        shown[0].text,
        format!("Recorded in {files} files, with gaps between them:")
    );
    assert_eq!(
        shown[1],
        Line {
            text: "4 earlier files, all of them to look at: the log names each".into(),
            doubtful: true,
            path: None,
        }
    );
    assert_eq!(shown[2].text, part(5, cut()).in_words());
    let last = shown.last().unwrap();
    assert_eq!(last.text, format!("show-{files}.mp4: being written"));
    // Every file is in a line of its own or in the count.
    let own = shown.iter().filter(|line| line.path.is_some()).count();
    assert_eq!(own + 4, files);
}

#[test]
fn the_count_says_how_many_of_its_files_need_a_look() {
    let ended = || PartEnd::Interrupted(Some(RecordingEnd::Complete));
    let rest = |from: usize| (from..=MAX_ROWS + 3).map(|n| part(n, whole()));
    // None of the three counted files does: they are still files to
    // collect, and the log has their names.
    let mut parts: Vec<_> = (1..=3).map(|n| part(n, ended())).chain(rest(4)).collect();
    let counted = &lines(&parts)[1];
    assert_eq!(counted.text, "3 earlier files: the log names each");
    assert!(!counted.doubtful);
    // One of them does.
    parts[1].end = cut();
    let counted = &lines(&parts)[1];
    assert_eq!(
        counted.text,
        "3 earlier files, 1 of them to look at: the log names each"
    );
    assert!(counted.doubtful);
    // One whose recording was lost in mid-show does too, whatever the
    // end of its session reads.
    parts[1].end = ended();
    parts[2].lost = Some("the disk is full".into());
    let counted = &lines(&parts)[1];
    assert_eq!(
        counted.text,
        "3 earlier files, 1 of them to look at: the log names each"
    );
    parts[2].lost = None;
    // A doubtful file among the newest is not the count's.
    parts[5].end = cut();
    let shown = lines(&parts);
    assert!(!shown[1].doubtful);
    assert_eq!(shown.iter().filter(|line| line.doubtful).count(), 1);
}

#[test]
fn a_line_is_drawn_amber_when_its_file_needs_a_look_and_only_then() {
    let parts = [
        part(1, cut()),
        part(2, PartEnd::Interrupted(Some(RecordingEnd::Complete))),
        part(3, PartEnd::Open),
    ];
    let drawn = painted(&parts);
    let colours: Vec<_> = lines(&parts)
        .iter()
        .map(|line| {
            let (_, colour) = drawn
                .iter()
                .find(|(text, _)| *text == line.text)
                .unwrap_or_else(|| panic!("{:?} was not drawn: {drawn:?}", line.text));
            *colour
        })
        .collect();
    // The heading, the file that is cut short, the one that ended in
    // order and the one being written.
    assert_eq!(colours, [None, Some(theme::AMBER), None, None]);
    // A count is amber when it holds a file to look at.
    let long = show_of(MAX_ROWS + 3);
    let drawn = painted(&long);
    let counted = "3 earlier files, all of them to look at: the log names each";
    let colour = drawn.iter().find(|(text, _)| text == counted);
    assert_eq!(colour.map(|(_, colour)| *colour), Some(Some(theme::AMBER)));
    // Nothing is drawn for a list that is not shown.
    assert_eq!(painted(&[part(1, whole())]), []);
}
