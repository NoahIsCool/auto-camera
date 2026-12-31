//! The lines of the list by themselves; that the card draws them is in
//! the console's tests.

use ac_engine::PartEnd;
use ac_output::RecordingEnd;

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

#[test]
fn one_file_that_a_stop_ended_is_not_listed() {
    assert_eq!(lines(&[]), []);
    assert_eq!(lines(&[part(1, PartEnd::Open)]), []);
    assert_eq!(lines(&[part(1, whole())]), []);
    // Whatever became of it: the state and its note say so.
    let stopped_cut = PartEnd::Stopped(Some(RecordingEnd::Cut));
    assert_eq!(lines(&[part(1, stopped_cut)]), []);
}

#[test]
fn one_file_that_stops_where_the_output_stopped_has_a_line() {
    let shown = lines(&[part(1, cut())]);
    assert_eq!(
        shown,
        [Line {
            text: "show.mp4: stops where the output stopped by itself: its last moments may \
                   be missing"
                .into(),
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
        ["show.mp4: complete up to where the output stopped by itself"]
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
            "Recorded in 2 files:",
            "show.mp4: stops where the output stopped by itself: its last moments may be missing",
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
}

#[test]
fn a_long_list_counts_its_oldest_files_in_one_line() {
    // Up to one file more than the rows: a line each.
    for files in [2, MAX_ROWS, MAX_ROWS + 1] {
        let shown = lines(&show_of(files));
        assert_eq!(shown.len(), files + 1, "{files} files");
        assert_eq!(shown[1].text, part(1, cut()).in_words(), "{files} files");
    }
    // Beyond that the newest keep their lines, and the rest are counted.
    let files = MAX_ROWS + 4;
    let shown = lines(&show_of(files));
    assert_eq!(shown.len(), MAX_ROWS + 2);
    assert_eq!(shown[0].text, format!("Recorded in {files} files:"));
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
    // None of the three counted files does.
    let mut parts: Vec<_> = (1..=3).map(|n| part(n, ended())).chain(rest(4)).collect();
    let counted = &lines(&parts)[1];
    assert_eq!(counted.text, "3 earlier files");
    assert!(!counted.doubtful);
    // One of them does.
    parts[1].end = cut();
    let counted = &lines(&parts)[1];
    assert_eq!(
        counted.text,
        "3 earlier files, 1 of them to look at: the log names each"
    );
    assert!(counted.doubtful);
    // A doubtful file among the newest is not the count's.
    parts[1].end = ended();
    parts[5].end = cut();
    let shown = lines(&parts);
    assert!(!shown[1].doubtful);
    assert_eq!(shown.iter().filter(|line| line.doubtful).count(), 1);
}
