//! The list of a show's recording files by itself: what each call makes
//! of it, and the words of every end. How the controller feeds it is
//! tested with the stand-in ffmpeg (`output::tests::parts`).

use std::path::Path;

use super::*;

/// The parts of `parts` as the view lists them: each file's name and end.
fn listed(parts: &Parts) -> Vec<(String, PartEnd)> {
    parts
        .listed()
        .iter()
        .map(|part| (part.name(), part.end.clone()))
        .collect()
}

/// A list with the open parts of sessions 1 and 2, as a show has that was
/// started again once.
fn two_open() -> Parts {
    let mut parts = Parts::default();
    parts.begin(1, Path::new("/rec/show.mp4"));
    parts.begin(2, Path::new("/rec/show-2.mp4"));
    parts
}

#[test]
fn a_part_is_listed_open_from_its_beginning() {
    let mut parts = Parts::default();
    assert!(parts.listed().is_empty());
    parts.begin(1, Path::new("/rec/show.mp4"));
    assert_eq!(
        *parts.listed(),
        [RecordingPart {
            path: "/rec/show.mp4".into(),
            end: PartEnd::Open,
        }]
    );
}

#[test]
fn a_finish_closes_the_part_of_its_own_session_and_no_other() {
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    assert_eq!(
        listed(&parts),
        [
            (
                "show.mp4".to_owned(),
                PartEnd::Interrupted(Some(RecordingEnd::Cut))
            ),
            ("show-2.mp4".to_owned(), PartEnd::Open),
        ]
    );
    parts.close(2, Some(RecordingEnd::Complete), EndedBy::Stop);
    assert_eq!(
        listed(&parts)[1],
        (
            "show-2.mp4".to_owned(),
            PartEnd::Stopped(Some(RecordingEnd::Complete))
        )
    );
}

#[test]
fn an_encoder_that_stopped_by_itself_leaves_its_part_being_checked() {
    let mut parts = two_open();
    parts.interrupted(1);
    let checking = [
        ("show.mp4".to_owned(), PartEnd::Checking),
        ("show-2.mp4".to_owned(), PartEnd::Open),
    ];
    assert_eq!(listed(&parts), checking);
    // Told again, or of a session without a part: nothing changes.
    let held = parts.listed();
    parts.interrupted(1);
    parts.interrupted(9);
    assert!(Arc::ptr_eq(&held, &parts.listed()));
    // Its finish closes it, as it closes an open one.
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    let closed = PartEnd::Interrupted(Some(RecordingEnd::Cut));
    assert_eq!(listed(&parts)[0], ("show.mp4".to_owned(), closed.clone()));
    // A part only moves on: a closed one is not checked again.
    parts.interrupted(1);
    assert_eq!(listed(&parts)[0], ("show.mp4".to_owned(), closed));
}

#[test]
fn a_part_is_closed_once() {
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    let before = listed(&parts);
    // A second result for the session changes nothing, whatever it says.
    parts.close(1, Some(RecordingEnd::Complete), EndedBy::Stop);
    parts.close(1, None, EndedBy::Itself);
    assert_eq!(listed(&parts), before);
}

#[test]
fn a_result_for_a_session_without_a_part_changes_nothing() {
    let mut parts = two_open();
    let before = listed(&parts);
    // A session that only streamed, and one of an earlier show.
    parts.close(3, None, EndedBy::Stop);
    parts.close(0, Some(RecordingEnd::Cut), EndedBy::Itself);
    assert_eq!(listed(&parts), before);
    let mut none = Parts::default();
    none.close(1, Some(RecordingEnd::Complete), EndedBy::Stop);
    assert!(none.listed().is_empty());
}

#[test]
fn a_file_that_turned_out_empty_is_no_part_of_the_show() {
    for by in [EndedBy::Stop, EndedBy::Itself] {
        let mut parts = two_open();
        parts.close(1, Some(RecordingEnd::Empty), by);
        assert_eq!(listed(&parts), [("show-2.mp4".to_owned(), PartEnd::Open)]);
    }
}

#[test]
fn a_finish_that_read_nothing_still_closes_its_part() {
    let mut parts = two_open();
    parts.close(1, None, EndedBy::Itself);
    parts.close(2, None, EndedBy::Stop);
    assert_eq!(
        listed(&parts),
        [
            ("show.mp4".to_owned(), PartEnd::Interrupted(None)),
            ("show-2.mp4".to_owned(), PartEnd::Stopped(None)),
        ]
    );
}

#[test]
fn a_new_show_begins_an_empty_list_and_old_results_find_nothing() {
    let mut parts = two_open();
    let held = parts.listed();
    parts.clear();
    assert!(parts.listed().is_empty());
    // What a snapshot took before stays as it was.
    assert_eq!(held.len(), 2);
    // The new show's first session has a number of its own, so the late
    // finish of the old show's session 2 does not close its part.
    parts.begin(3, Path::new("/rec/show-3.mp4"));
    parts.close(2, Some(RecordingEnd::Cut), EndedBy::Itself);
    assert_eq!(listed(&parts), [("show-3.mp4".to_owned(), PartEnd::Open)]);
}

#[test]
fn giving_up_closes_every_open_part_without_a_reading() {
    let mut parts = two_open();
    parts.begin(3, Path::new("/rec/show-3.mp4"));
    parts.close(2, Some(RecordingEnd::Complete), EndedBy::Itself);
    // Session 3 was being stopped; session 1 had ended by itself.
    parts.give_up(Some(3));
    assert_eq!(
        listed(&parts),
        [
            ("show.mp4".to_owned(), PartEnd::Interrupted(None)),
            (
                "show-2.mp4".to_owned(),
                PartEnd::Interrupted(Some(RecordingEnd::Complete))
            ),
            ("show-3.mp4".to_owned(), PartEnd::Stopped(None)),
        ]
    );
    // Nothing is open any more, so a second call and a late result
    // change nothing.
    let before = listed(&parts);
    parts.give_up(None);
    parts.close(1, Some(RecordingEnd::Complete), EndedBy::Stop);
    assert_eq!(listed(&parts), before);
    // Without a session that was stopping, every open part was
    // interrupted.
    let mut parts = two_open();
    parts.give_up(None);
    assert_eq!(
        listed(&parts),
        [
            ("show.mp4".to_owned(), PartEnd::Interrupted(None)),
            ("show-2.mp4".to_owned(), PartEnd::Interrupted(None)),
        ]
    );
    // A part that was being checked had stopped by itself, whichever
    // session a stop was ending.
    let mut parts = two_open();
    parts.interrupted(1);
    parts.interrupted(2);
    parts.give_up(Some(2));
    assert_eq!(
        listed(&parts),
        [
            ("show.mp4".to_owned(), PartEnd::Interrupted(None)),
            ("show-2.mp4".to_owned(), PartEnd::Interrupted(None)),
        ]
    );
}

#[test]
fn the_view_is_handed_the_same_list_until_it_changes() {
    let mut parts = two_open();
    let (a, b) = (parts.listed(), parts.listed());
    assert!(Arc::ptr_eq(&a, &b));
    // Calls that change nothing leave it the same list.
    parts.close(7, None, EndedBy::Stop);
    parts.give_up(None);
    parts.give_up(None);
    let closed = parts.listed();
    assert!(Arc::ptr_eq(&closed, &parts.listed()));
    assert!(!Arc::ptr_eq(&a, &closed));
}

#[test]
fn every_end_has_its_words() {
    use RecordingEnd as E;
    let full = "the disk is full".to_owned();
    let gone = "the file or its drive is no longer there".to_owned();
    let cases = [
        (PartEnd::Open, "being written"),
        (PartEnd::Checking, "being checked"),
        (PartEnd::Stopped(Some(E::Complete)), "complete"),
        (
            PartEnd::Interrupted(Some(E::Complete)),
            "complete up to where the output stopped by itself",
        ),
        (
            PartEnd::Stopped(Some(E::Cut)),
            "not finished: its end may be missing",
        ),
        (
            PartEnd::Interrupted(Some(E::Cut)),
            "stops where the output stopped by itself: its last moments may be missing",
        ),
        (
            PartEnd::Stopped(Some(E::GivenUp(full.clone()))),
            "stopped during the show (the disk is full)",
        ),
        (
            PartEnd::Interrupted(Some(E::GivenUp(full))),
            "stopped during the show (the disk is full)",
        ),
        (
            PartEnd::Stopped(Some(E::Unknown(gone.clone()))),
            "could not be checked (the file or its drive is no longer there): play its end to \
             see whether it is all there",
        ),
        (
            PartEnd::Interrupted(Some(E::Unknown(gone))),
            "could not be checked (the file or its drive is no longer there): play its end to \
             see whether it is all there",
        ),
        (
            PartEnd::Stopped(None),
            "could not be checked: play its end to see whether it is all there",
        ),
        (
            PartEnd::Interrupted(None),
            "could not be checked: play its end to see whether it is all there",
        ),
        (PartEnd::Stopped(Some(E::Empty)), "nothing was recorded"),
        (PartEnd::Interrupted(Some(E::Empty)), "nothing was recorded"),
    ];
    for (end, words) in cases {
        assert_eq!(end.in_words(), words, "{end:?}");
    }
}

#[test]
fn complete_is_said_only_of_a_file_read_as_complete() {
    use RecordingEnd as E;
    let ends = [
        None,
        Some(E::Cut),
        Some(E::Empty),
        Some(E::GivenUp("the disk is full".into())),
        Some(E::Unknown("it is not a file".into())),
    ];
    for end in ends {
        for part in [PartEnd::Stopped(end.clone()), PartEnd::Interrupted(end)] {
            assert!(!part.in_words().contains("complete"), "{part:?}");
            assert!(part.is_doubtful(), "{part:?}");
        }
    }
    for unknown in [PartEnd::Open, PartEnd::Checking] {
        assert!(!unknown.in_words().contains("complete"), "{unknown:?}");
        assert!(!unknown.is_closed(), "{unknown:?}");
    }
    // The two that are whole need no look, and neither do the two of
    // which nothing is known yet.
    for fine in [
        PartEnd::Open,
        PartEnd::Checking,
        PartEnd::Stopped(Some(E::Complete)),
        PartEnd::Interrupted(Some(E::Complete)),
    ] {
        assert!(!fine.is_doubtful(), "{fine:?}");
    }
    for closed in [PartEnd::Stopped(None), PartEnd::Interrupted(None)] {
        assert!(closed.is_closed(), "{closed:?}");
    }
}

#[test]
fn a_part_is_named_by_its_file_alone() {
    let part = |path: &str, end| RecordingPart {
        path: path.into(),
        end,
    };
    let whole = part(
        "/Volumes/Shows/2026/show-2.mp4",
        PartEnd::Stopped(Some(RecordingEnd::Complete)),
    );
    assert_eq!(whole.name(), "show-2.mp4");
    assert_eq!(whole.in_words(), "show-2.mp4: complete");
    // A path without a file name is shown as it is.
    assert_eq!(part("/", PartEnd::Open).name(), "/");
    assert_eq!(part("..", PartEnd::Open).name(), "..");
}

#[test]
fn a_list_is_worth_showing_for_several_files_or_an_interrupted_one() {
    let part = |end| RecordingPart {
        path: "/rec/show.mp4".into(),
        end,
    };
    let whole = PartEnd::Stopped(Some(RecordingEnd::Complete));
    let cut = PartEnd::Stopped(Some(RecordingEnd::Cut));
    // One file that the operator's Stop ended: the session's own end
    // says all there is, whatever became of it.
    assert!(!worth_listing(&[]));
    assert!(!worth_listing(&[part(PartEnd::Open)]));
    assert!(!worth_listing(&[part(whole.clone())]));
    assert!(!worth_listing(&[part(cut)]));
    // One file that stops where the output stopped by itself, from the
    // moment that is found.
    assert!(worth_listing(&[part(PartEnd::Checking)]));
    assert!(worth_listing(&[part(PartEnd::Interrupted(None))]));
    assert!(worth_listing(&[part(PartEnd::Interrupted(Some(
        RecordingEnd::Complete
    )))]));
    // More than one file, however they ended.
    assert!(worth_listing(&[part(whole.clone()), part(PartEnd::Open)]));
    assert!(worth_listing(&[part(whole.clone()), part(whole)]));
}
