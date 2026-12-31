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

/// A part of `/rec/show.mp4` that ended as `end` says.
fn part(end: PartEnd) -> RecordingPart {
    RecordingPart {
        path: "/rec/show.mp4".into(),
        end,
        lost: None,
    }
}

/// [`part`], of a recording that stopped in mid-show because the disk
/// was full.
fn lost(end: PartEnd) -> RecordingPart {
    RecordingPart {
        lost: Some("the disk is full".into()),
        ..part(end)
    }
}

#[test]
fn a_part_is_listed_open_from_its_beginning() {
    let mut parts = Parts::default();
    assert!(parts.listed().is_empty());
    parts.begin(1, Path::new("/rec/show.mp4"));
    assert_eq!(*parts.listed(), [part(PartEnd::Open)]);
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
fn a_part_that_was_being_checked_stops_where_the_output_stopped_whoever_finished_it() {
    // The encoder was gone when the operator pressed Stop: the finish is
    // the Stop's, the end of the file is not.
    let mut parts = two_open();
    parts.interrupted(2);
    parts.close(2, Some(RecordingEnd::Complete), EndedBy::Stop);
    assert_eq!(
        listed(&parts)[1],
        (
            "show-2.mp4".to_owned(),
            PartEnd::Interrupted(Some(RecordingEnd::Complete))
        )
    );
    // The open one beside it is the Stop's to end.
    parts.close(1, None, EndedBy::Stop);
    assert_eq!(
        listed(&parts)[0],
        ("show.mp4".to_owned(), PartEnd::Stopped(None))
    );
}

#[test]
fn a_part_is_closed_once() {
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    let before = listed(&parts);
    // A second result for the session changes nothing, whatever it says.
    parts.close(1, Some(RecordingEnd::Complete), EndedBy::Stop);
    parts.close(1, None, EndedBy::Itself);
    parts.close(1, Some(RecordingEnd::Empty), EndedBy::Itself);
    assert_eq!(listed(&parts), before);
}

#[test]
fn a_result_for_a_session_without_a_part_changes_nothing() {
    let mut parts = two_open();
    let before = listed(&parts);
    // A session that only streamed, and one of an earlier show.
    parts.close(3, None, EndedBy::Stop);
    parts.close(0, Some(RecordingEnd::Cut), EndedBy::Itself);
    parts.lost(3, "the disk is full");
    assert_eq!(listed(&parts), before);
    assert_eq!(parts.listed()[0].lost, None);
    let mut none = Parts::default();
    none.close(1, Some(RecordingEnd::Complete), EndedBy::Stop);
    assert!(none.listed().is_empty());
}

#[test]
fn a_file_that_holds_nothing_leaves_a_part_without_a_file() {
    let nothing = [
        RecordingEnd::Empty,
        RecordingEnd::NeverBegun("the disk is full".into()),
    ];
    for end in nothing {
        // It is closed like any other part, by whoever ended its
        // session.
        let mut parts = two_open();
        parts.close(1, Some(end.clone()), EndedBy::Stop);
        let stopped = PartEnd::Stopped(Some(end.clone()));
        assert_eq!(listed(&parts)[0], ("show.mp4".to_owned(), stopped));
        let mut parts = two_open();
        parts.interrupted(1);
        parts.close(1, Some(end.clone()), EndedBy::Stop);
        let gone = PartEnd::Interrupted(Some(end.clone()));
        assert_eq!(listed(&parts)[0], ("show.mp4".to_owned(), gone));
        // And it says of itself that it left no file: a part of the
        // show to look into, of which no file stops anywhere.
        let left = &parts.listed()[0];
        assert!(!left.has_file(), "{end:?}");
        assert!(left.is_doubtful(), "{end:?}");
        assert!(!left.is_interrupted(), "{end:?}");
        assert!(parts.listed()[1].has_file());
    }
    // Every other part has its file, whatever is known of it.
    let with_a_file = [
        PartEnd::Open,
        PartEnd::Checking,
        PartEnd::Stopped(None),
        PartEnd::Interrupted(None),
        PartEnd::Stopped(Some(RecordingEnd::Cut)),
        PartEnd::Interrupted(Some(RecordingEnd::Complete)),
        PartEnd::Stopped(Some(RecordingEnd::GivenUp("the disk is full".into()))),
        PartEnd::Interrupted(Some(RecordingEnd::Unknown("it is not a file".into()))),
    ];
    for end in with_a_file {
        assert!(part(end.clone()).has_file(), "{end:?}");
        assert!(lost(end.clone()).has_file(), "{end:?}");
        assert_eq!(part(end.clone()).why_nothing(), None, "{end:?}");
    }
}

#[test]
fn the_reason_nothing_was_recorded_is_ffmpegs_where_it_gave_one() {
    let never = |why: &str| PartEnd::Interrupted(Some(RecordingEnd::NeverBegun(why.into())));
    // What the finish learned stands over what was said in mid-show.
    let told_otherwise = RecordingPart {
        lost: Some("the drive was unplugged".into()),
        ..part(never("the disk is full"))
    };
    assert_eq!(told_otherwise.why_nothing(), Some("the disk is full"));
    assert_eq!(
        told_otherwise.how(),
        "nothing was recorded (the disk is full)"
    );
    // An empty file has no reason of its own: the one told, if any.
    let empty = PartEnd::Stopped(Some(RecordingEnd::Empty));
    assert_eq!(part(empty.clone()).why_nothing(), None);
    assert_eq!(part(empty.clone()).how(), "nothing was recorded");
    assert_eq!(lost(empty.clone()).why_nothing(), Some("the disk is full"));
    assert_eq!(
        lost(empty).in_words(),
        "show.mp4: nothing was recorded (the disk is full)"
    );
}

#[test]
fn a_restart_without_its_recording_is_a_part_without_a_file_from_its_beginning() {
    let mut parts = Parts::default();
    parts.begin(1, Path::new("/rec/show.mp4"));
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    // The restart cannot prepare the recording any more and goes on
    // with the stream: no file, and nothing more to learn of it.
    parts.begin_without(2, Path::new("/rec/show.mp4"), "the folder is gone");
    let listed = parts.listed();
    let [_, without] = &listed[..] else {
        panic!("{listed:?}");
    };
    let never = RecordingEnd::NeverBegun("the folder is gone".into());
    assert_eq!(*without, part(PartEnd::Interrupted(Some(never))));
    assert!(!without.has_file());
    assert_eq!(without.why_nothing(), Some("the folder is gone"));
    assert_eq!(without.how(), "nothing was recorded (the folder is gone)");
    assert!(!without.is_interrupted());
    assert!(without.is_doubtful());
    // It is closed: nothing that is said of its session changes it, and
    // a shutdown finds nothing to give up.
    parts.lost(2, "the disk is full");
    parts.interrupted(2);
    parts.close(2, None, EndedBy::Stop);
    parts.give_up(Some(2));
    assert!(Arc::ptr_eq(&listed, &parts.listed()));
    // Alone on the list it is still worth showing: nobody's Stop ended
    // it, and its session's own end says nothing of it.
    let mut parts = Parts::default();
    parts.begin_without(1, Path::new("/rec/show.mp4"), "the folder is gone");
    assert!(worth_listing(&parts.listed()));
    assert!(!parts.has_others(1));
    assert!(parts.has_others(2));
}

#[test]
fn neighbours_without_a_file_stay_parts_of_their_own() {
    // An output that cannot write fails at every restart: the list is
    // what happened, and what is shown makes one stretch of them.
    let mut parts = Parts::default();
    for session in 1..=3 {
        parts.begin(session, Path::new("/rec/show.mp4"));
        let never = RecordingEnd::NeverBegun(format!("reason {session}"));
        parts.close(session, Some(never), EndedBy::Itself);
    }
    let reasons: Vec<_> = parts
        .listed()
        .iter()
        .map(|part| part.why_nothing().map(str::to_owned))
        .collect();
    let told = |n: u32| Some(format!("reason {n}"));
    assert_eq!(reasons, [told(1), told(2), told(3)]);
}

#[test]
fn a_file_stops_where_the_output_stopped_only_if_it_was_written_then() {
    let cut = || Some(RecordingEnd::Cut);
    // From the moment the encoder is found gone, before its end is read.
    assert!(part(PartEnd::Checking).is_interrupted());
    assert!(part(PartEnd::Interrupted(None)).is_interrupted());
    assert!(part(PartEnd::Interrupted(cut())).is_interrupted());
    // Not one that is written, or that a Stop ended.
    assert!(!part(PartEnd::Open).is_interrupted());
    assert!(!part(PartEnd::Stopped(cut())).is_interrupted());
    assert!(!part(PartEnd::Stopped(None)).is_interrupted());
    // Not one whose recording had stopped before: it stops there.
    assert!(!lost(PartEnd::Checking).is_interrupted());
    assert!(!lost(PartEnd::Interrupted(cut())).is_interrupted());
    // And a part without a file stops nowhere.
    let empty = PartEnd::Interrupted(Some(RecordingEnd::Empty));
    assert!(!part(empty).is_interrupted());
}

#[test]
fn a_session_that_was_given_no_frame_is_forgotten() {
    let rest = [("show-2.mp4".to_owned(), PartEnd::Open)];
    let mut parts = two_open();
    parts.forget(1);
    assert_eq!(listed(&parts), rest);
    // Also one that was being checked, or whose recording was known to
    // have stopped.
    let mut parts = two_open();
    parts.interrupted(1);
    parts.forget(1);
    assert_eq!(listed(&parts), rest);
    let mut parts = two_open();
    parts.lost(1, "the disk is full");
    parts.forget(1);
    assert_eq!(listed(&parts), rest);
    // A part that is closed is nobody's to forget, nor is one of
    // another session: the list is not even made anew.
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    let before = parts.listed();
    parts.forget(1);
    parts.forget(3);
    assert!(Arc::ptr_eq(&before, &parts.listed()));
    assert_eq!(listed(&parts).len(), 2);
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
fn a_new_show_begins_a_new_list_and_old_results_find_nothing() {
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Cut), EndedBy::Itself);
    parts.close(2, Some(RecordingEnd::Complete), EndedBy::Stop);
    let held = parts.listed();
    parts.begin_show();
    assert!(parts.listed().is_empty());
    // What a snapshot took before stays as it was.
    assert_eq!(held.len(), 2);
    // The new show's first session has a number of its own, so a late
    // result for the old show's session 2 does not close its part.
    parts.begin(3, Path::new("/rec/show-3.mp4"));
    parts.close(2, Some(RecordingEnd::Cut), EndedBy::Itself);
    assert_eq!(listed(&parts), [("show-3.mp4".to_owned(), PartEnd::Open)]);
}

#[test]
fn a_file_whose_end_is_still_awaited_stays_on_the_next_shows_list() {
    // Session 1 ended well; session 2 died, and its file is still being
    // read when the operator starts again.
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Complete), EndedBy::Itself);
    parts.interrupted(2);
    parts.begin_show();
    assert_eq!(
        listed(&parts),
        [("show-2.mp4".to_owned(), PartEnd::Checking)]
    );
    parts.begin(3, Path::new("/rec/show-3.mp4"));
    // Its finish still finds it, and says how it ended beside the new
    // show's file.
    parts.close(2, Some(RecordingEnd::Cut), EndedBy::Itself);
    assert_eq!(
        listed(&parts),
        [
            (
                "show-2.mp4".to_owned(),
                PartEnd::Interrupted(Some(RecordingEnd::Cut))
            ),
            ("show-3.mp4".to_owned(), PartEnd::Open),
        ]
    );
    // Told once, it goes with the Start after: by then it is closed.
    parts.close(3, Some(RecordingEnd::Complete), EndedBy::Stop);
    parts.begin_show();
    assert!(parts.listed().is_empty());
    // An open part is awaited as well.
    let mut parts = two_open();
    parts.close(1, None, EndedBy::Itself);
    parts.begin_show();
    assert_eq!(listed(&parts), [("show-2.mp4".to_owned(), PartEnd::Open)]);
}

#[test]
fn a_recording_that_stopped_in_mid_show_says_so_whatever_follows() {
    let mut parts = two_open();
    parts.lost(2, "the disk is full");
    let view = parts.listed();
    assert_eq!(view[0], part(PartEnd::Open));
    let stopped = &view[1];
    // The session runs on, and the file is written no more.
    assert_eq!(stopped.end, PartEnd::Open);
    assert_eq!(stopped.lost.as_deref(), Some("the disk is full"));
    assert_eq!(
        stopped.in_words(),
        "show-2.mp4: stopped during the show (the disk is full)"
    );
    assert!(stopped.is_doubtful());
    // Told again, with whatever reason: the first one stands.
    parts.lost(2, "the drive is no longer connected");
    assert!(Arc::ptr_eq(&view, &parts.listed()));
    // The output then stops by itself, and the finish reports: the file
    // had stopped before, and still says why.
    let said = "stopped during the show (the disk is full)";
    parts.interrupted(2);
    assert_eq!(parts.listed()[1].end, PartEnd::Checking);
    assert_eq!(parts.listed()[1].how(), said);
    assert!(!parts.listed()[1].is_interrupted());
    let gave_up = RecordingEnd::GivenUp("the disk is full".into());
    parts.close(2, Some(gave_up.clone()), EndedBy::Itself);
    let closed = parts.listed()[1].clone();
    assert_eq!(closed.end, PartEnd::Interrupted(Some(gave_up)));
    assert_eq!(closed.how(), said);
    assert!(closed.is_doubtful() && !closed.is_interrupted());
    // Only an open part can lose its recording: the one of a session
    // whose encoder is gone, or that is closed, is left as it is.
    let mut parts = two_open();
    parts.interrupted(1);
    parts.close(2, Some(RecordingEnd::Complete), EndedBy::Stop);
    let before = parts.listed();
    parts.lost(1, "the disk is full");
    parts.lost(2, "the disk is full");
    assert!(Arc::ptr_eq(&before, &parts.listed()));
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
    // A call that changes nothing leaves it the same list.
    parts.close(7, None, EndedBy::Stop);
    assert!(Arc::ptr_eq(&a, &parts.listed()));
    parts.give_up(None);
    let closed = parts.listed();
    assert!(!Arc::ptr_eq(&a, &closed));
    // Giving up a second time finds nothing to close.
    parts.give_up(None);
    parts.give_up(Some(2));
    assert!(Arc::ptr_eq(&closed, &parts.listed()));
}

#[test]
fn a_list_knows_whether_the_show_is_in_other_files_too() {
    let mut parts = Parts::default();
    assert!(!parts.has_others(1));
    parts.begin(1, Path::new("/rec/show.mp4"));
    assert!(!parts.has_others(1), "its own file is no other");
    // A session that has no file of its own (it only streams) asks too.
    assert!(parts.has_others(2));
    parts.begin(2, Path::new("/rec/show-2.mp4"));
    assert!(parts.has_others(1) && parts.has_others(2));
    // A part that left no file is a part of the show all the same.
    parts.close(1, Some(RecordingEnd::Empty), EndedBy::Itself);
    assert!(parts.has_others(2));
    // One that was forgotten is none.
    let mut parts = two_open();
    parts.forget(1);
    assert!(!parts.has_others(2));
    assert!(parts.has_others(1));
}

#[test]
fn a_file_kept_from_the_show_before_is_no_part_of_the_new_show() {
    // The old show's second file is still being read at the Start.
    let mut parts = two_open();
    parts.close(1, Some(RecordingEnd::Complete), EndedBy::Itself);
    parts.interrupted(2);
    parts.begin_show();
    parts.begin(3, Path::new("/rec/show-3.mp4"));
    assert_eq!(listed(&parts).len(), 2);
    assert!(!parts.has_others(3), "the new show is in one file");
    // Nor is it one once its end is known.
    parts.close(2, Some(RecordingEnd::Cut), EndedBy::Itself);
    assert!(!parts.has_others(3));
    // The new show's own second part is.
    parts.begin(4, Path::new("/rec/show-4.mp4"));
    assert!(parts.has_others(3) && parts.has_others(4));
    // A kept file that proves to have held nothing is forgotten, and
    // so is a part of the new show: either way the kept ones stay the
    // older, and the new show's parts are counted as before.
    let mut parts = two_open();
    parts.interrupted(1);
    parts.interrupted(2);
    parts.begin_show();
    parts.begin(3, Path::new("/rec/show-3.mp4"));
    parts.forget(1);
    assert_eq!(listed(&parts).len(), 2);
    assert!(!parts.has_others(3));
    parts.begin(4, Path::new("/rec/show-4.mp4"));
    assert!(parts.has_others(3) && parts.has_others(4));
    parts.forget(3);
    assert!(!parts.has_others(4), "the kept file is still the older");
    parts.forget(2);
    assert!(!parts.has_others(4));
    parts.begin(5, Path::new("/rec/show-5.mp4"));
    assert!(parts.has_others(4) && parts.has_others(5));
    // The Start after counts anew: what is kept then is the older.
    parts.interrupted(4);
    parts.close(5, Some(RecordingEnd::Complete), EndedBy::Stop);
    parts.begin_show();
    parts.begin(6, Path::new("/rec/show-6.mp4"));
    assert_eq!(listed(&parts).len(), 2);
    assert!(!parts.has_others(6));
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
            "complete up to where the output stopped unexpectedly",
        ),
        (
            PartEnd::Stopped(Some(E::Cut)),
            "not finished: its end may be missing",
        ),
        (
            PartEnd::Interrupted(Some(E::Cut)),
            "stops where the output stopped unexpectedly: its last moments may be missing",
        ),
        (
            PartEnd::Stopped(Some(E::GivenUp(full.clone()))),
            "could not be finished (the disk is full): its end may be missing",
        ),
        (
            PartEnd::Interrupted(Some(E::GivenUp(full.clone()))),
            "stopped during the show (the disk is full)",
        ),
        (
            PartEnd::Stopped(Some(E::Unknown(gone.clone()))),
            "could not be checked (the file or its drive is no longer there): play its end to \
             see whether it is all there",
        ),
        (
            PartEnd::Interrupted(Some(E::Unknown(gone))),
            "stops where the output stopped unexpectedly and could not be checked (the file or \
             its drive is no longer there): its last moments may be missing",
        ),
        (
            PartEnd::Stopped(None),
            "could not be checked: play its end to see whether it is all there",
        ),
        (
            PartEnd::Interrupted(None),
            "stops where the output stopped unexpectedly and could not be checked: its last \
             moments may be missing",
        ),
        (PartEnd::Stopped(Some(E::Empty)), "nothing was recorded"),
        (PartEnd::Interrupted(Some(E::Empty)), "nothing was recorded"),
        (
            PartEnd::Stopped(Some(E::NeverBegun(full.clone()))),
            "nothing was recorded (the disk is full)",
        ),
        (
            PartEnd::Interrupted(Some(E::NeverBegun(full))),
            "nothing was recorded (the disk is full)",
        ),
    ];
    for (end, words) in cases {
        let part = part(end.clone());
        assert_eq!(part.how(), words, "{end:?}");
        // A recording that had stopped in mid-show says that, whatever
        // became of its session, unless its file proved to hold
        // nothing.
        let said = if part.has_file() {
            "stopped during the show (the disk is full)"
        } else {
            "nothing was recorded (the disk is full)"
        };
        assert_eq!(lost(end.clone()).how(), said, "{end:?}");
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
        Some(E::NeverBegun("the disk is full".into())),
        Some(E::Unknown("it is not a file".into())),
    ];
    for end in ends {
        for end in [PartEnd::Stopped(end.clone()), PartEnd::Interrupted(end)] {
            let part = part(end);
            assert!(!part.how().contains("complete"), "{part:?}");
            assert!(part.is_doubtful(), "{part:?}");
            assert!(part.end.is_closed(), "{part:?}");
        }
    }
    for unknown in [PartEnd::Open, PartEnd::Checking] {
        let part = part(unknown);
        assert!(!part.how().contains("complete"), "{part:?}");
        assert!(!part.end.is_closed(), "{part:?}");
    }
    // The two that are whole need no look, and neither do the two of
    // which nothing is known yet.
    let fine = [
        PartEnd::Open,
        PartEnd::Checking,
        PartEnd::Stopped(Some(E::Complete)),
        PartEnd::Interrupted(Some(E::Complete)),
    ];
    for end in fine {
        assert!(!part(end.clone()).is_doubtful(), "{end:?}");
        // Unless the recording had stopped in mid-show: that file needs
        // a look from then on, and is not called complete whatever its
        // end reads.
        let stopped = lost(end);
        assert!(stopped.is_doubtful(), "{stopped:?}");
        assert!(!stopped.how().contains("complete"), "{stopped:?}");
    }
}

#[test]
fn a_part_is_named_by_its_file_alone() {
    let named = |path: &str, end| RecordingPart {
        path: path.into(),
        ..part(end)
    };
    let whole = named(
        "/Volumes/Shows/2026/show-2.mp4",
        PartEnd::Stopped(Some(RecordingEnd::Complete)),
    );
    assert_eq!(whole.name(), "show-2.mp4");
    assert_eq!(whole.in_words(), "show-2.mp4: complete");
    // A path without a file name is shown as it is.
    assert_eq!(named("/", PartEnd::Open).name(), "/");
    assert_eq!(named("..", PartEnd::Open).name(), "..");
}

#[test]
fn a_list_is_worth_showing_for_several_files_or_an_interrupted_one() {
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
    // One file whose recording had stopped before. While its session
    // runs the header and the alarm say so, and after a Stop the note
    // of the finish does.
    assert!(!worth_listing(&[lost(PartEnd::Open)]));
    assert!(!worth_listing(&[lost(PartEnd::Stopped(None))]));
    // Once the output has stopped by itself nothing else speaks of the
    // file: the list is the one place left.
    assert!(worth_listing(&[lost(PartEnd::Checking)]));
    assert!(worth_listing(&[lost(PartEnd::Interrupted(None))]));
    // Such a file does not stop where the output stopped, all the same.
    assert!(!lost(PartEnd::Checking).is_interrupted());
    assert!(!lost(PartEnd::Interrupted(None)).is_interrupted());
    // The same of a part that left no file.
    let never = RecordingEnd::NeverBegun("the disk is full".into());
    assert!(worth_listing(&[lost(PartEnd::Interrupted(Some(
        never.clone()
    )))]));
    assert!(!worth_listing(&[lost(PartEnd::Stopped(Some(never)))]));
    // More than one file, however they ended.
    assert!(worth_listing(&[part(whole.clone()), part(PartEnd::Open)]));
    assert!(worth_listing(&[part(whole.clone()), part(whole)]));
    assert!(worth_listing(&[lost(PartEnd::Open), part(PartEnd::Open)]));
}

#[test]
fn an_abandoned_list_leaves_no_file_written_or_checked() {
    let whole = part(PartEnd::Stopped(Some(RecordingEnd::Complete)));
    let cut = part(PartEnd::Interrupted(Some(RecordingEnd::Cut)));
    let list = [
        whole.clone(),
        cut.clone(),
        part(PartEnd::Checking),
        lost(PartEnd::Open),
        part(PartEnd::Open),
    ];
    let left = abandoned(&list);
    // What was closed stays as it was read; the rest stops where the
    // output stopped, and nobody read it.
    assert_eq!(
        *left,
        [
            whole,
            cut,
            part(PartEnd::Interrupted(None)),
            lost(PartEnd::Interrupted(None)),
            part(PartEnd::Interrupted(None)),
        ]
    );
    assert!(left.iter().all(|part| part.end.is_closed()));
    assert_eq!(
        left[4].how(),
        "stops where the output stopped unexpectedly and could not be checked: its last \
         moments may be missing"
    );
    assert!(abandoned(&[]).is_empty());
}
