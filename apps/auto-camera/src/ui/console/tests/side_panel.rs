//! The side panel's two parts ([`super::super::side`]): the column that
//! scrolls, and the output's controls at its foot, which stay where they
//! are whatever the column holds. And its width, which is the same
//! whatever it lists.

use std::path::Path;
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId, TrackState};
use ac_engine::{PartEnd, RecordingPart, ShotStatus, SubjectView};
use ac_output::RecordingEnd;

use super::super::side::{FOOT_GUESS, FOOT_SHARE, SIDE_WIDTH};
use super::*;
use crate::ui::output::STATISTICS;
use crate::ui::panels::ADD;
use crate::ui::{MIN_SIZE, fixtures};

/// The statistics' heading as the side panel draws it.
fn statistics() -> String {
    STATISTICS.to_uppercase()
}

/// [`snapshot`] with `count` subjects listed.
fn with_subjects(count: u32) -> EngineSnapshot {
    let mut snap = snapshot();
    let bbox = Rect::new(0.4, 0.2, 0.2, 0.6);
    snap.subjects = (1..=count)
        .map(|id| SubjectView {
            source: SourceId("stage".into()),
            id: SubjectId(id),
            query: QueryId("speaker".into()),
            aliases: Vec::new(),
            bbox,
            anchor: bbox,
            state: TrackState::Tracking,
            confidence: 0.9,
            pinned: false,
            hidden: false,
            protected: false,
        })
        .collect();
    snap
}

/// The row of subject `id` in the Subjects list.
fn subject_row(id: u32) -> String {
    format!("speaker #{id}")
}

/// Where the status bar begins: the bottom of what the side panel has.
fn status_top(h: &Harness<'_, Window>) -> f32 {
    h.get_by_label_contains("dropped:").rect().top()
}

/// The rectangles of the foot's heading, its two fields' labels and its
/// button.
fn controls(h: &Harness<'_, Window>) -> [egui::Rect; 4] {
    ["OUTPUT", "Stream", "Record", "Start"].map(|label| h.get_by_label(label).rect())
}

/// A snapshot whose output ended by itself and left `files` files and a
/// note to read.
fn ended(files: usize) -> EngineSnapshot {
    let mut snap = snapshot();
    snap.output.state = OutputState::Failed("no space left on the device".into());
    snap.output.finish_note = Some("The recording had stopped during the show.".into());
    snap.output.recordings = (1..=files)
        .map(|n| RecordingPart {
            path: Path::new("/Volumes/Shows").join(format!("part-{n}.mp4")),
            end: PartEnd::Interrupted(Some(RecordingEnd::Cut)),
            lost: None,
        })
        .collect();
    snap
}

#[test]
fn the_controls_stand_at_the_foot_whatever_the_column_holds() {
    for size in [vec2(1440.0, 900.0), egui::Vec2::from(MIN_SIZE)] {
        let mut h = sized(with_subjects(0), size);
        let empty = controls(&h);
        let floor = status_top(&h);
        // All of them in sight, and the button at the very foot: what
        // is under it is the card's margin and the status bar.
        for at in empty {
            assert!(at.top() > 0.0 && at.bottom() <= floor, "{at:?}, {floor}");
        }
        let gap = floor - empty[3].bottom();
        assert!((10.0..=24.0).contains(&gap), "{gap} under Start at {size}");
        // However many subjects and queries the column lists, and
        // wherever it is scrolled to, they stand where they stood.
        for subjects in [1, 4, 12, 40] {
            h.state_mut().snap = with_subjects(subjects);
            h.run();
            assert_eq!(controls(&h), empty, "{subjects} subjects at {size}");
            h.get_by_label(&subject_row(subjects)).scroll_to_me();
            h.run();
            assert_eq!(controls(&h), empty, "scrolled to subject {subjects}");
        }
        let mut crowded = with_subjects(12);
        let query = crowded.queries[0].clone();
        for n in 0..6 {
            let mut more = query.clone();
            more.id = QueryId(format!("more-{n}"));
            crowded.queries.push(more);
        }
        h.state_mut().snap = crowded;
        h.run();
        assert_eq!(controls(&h), empty, "seven queries at {size}");
    }
}

#[test]
fn the_column_scrolls_above_the_foot() {
    let mut h = sized(with_subjects(40), MIN_SIZE.into());
    let foot = h.get_by_label("OUTPUT").rect().top();
    // The list is longer than the column: its end is under the fold,
    // which is the foot's top and not the window's.
    let last = h.get_by_label(&subject_row(40)).rect();
    assert!(last.top() > foot, "{last:?} under {foot}");
    h.get_by_label(&subject_row(40)).scroll_to_me();
    h.run();
    let last = h.get_by_label(&subject_row(40)).rect();
    assert!(last.bottom() <= foot, "{last:?} above {foot}");
    // And then its beginning is out above.
    let first = h.get_by_label("DIRECTOR").rect();
    assert!(first.bottom() < 0.0, "{first:?}");
    // A click at the foot's button is the button's, not a row's that
    // is scrolled under it.
    h.state_mut().console.output_form().record_path = "/tmp/show.mp4".into();
    h.run();
    let _ = sent(&mut h);
    h.get_by_label("Start").click();
    h.run();
    let asked = sent(&mut h);
    assert!(
        matches!(asked.as_slice(), [EngineCommand::StartOutput { .. }]),
        "{asked:?}"
    );
}

#[test]
fn the_statistics_end_the_column_while_there_are_some() {
    // An output nobody started has none, and no heading for them.
    let mut h = sized(with_subjects(2), vec2(1440.0, 1200.0));
    assert!(h.query_by_label(&statistics()).is_none());
    // A live one has them under the subjects and above the foot.
    let mut live = with_subjects(2);
    live.output.state = OutputState::Running;
    live.output.record_path = Some("/shows/show.mp4".into());
    live.output.frames_pushed = 300;
    live.output.stats = Some(fixtures::encoder_stats());
    h.state_mut().snap = live.clone();
    h.run();
    let heading = h.get_by_label(&statistics()).rect();
    let subjects = h.get_by_label(&subject_row(2)).rect();
    let foot = h.get_by_label("OUTPUT").rect();
    assert!(
        subjects.bottom() < heading.top() && heading.bottom() < foot.top(),
        "{subjects:?}, {heading:?}, {foot:?}"
    );
    for line in ["/shows/show.mp4", "300 frames pushed", "encoder libx264"] {
        let at = h.get_by_label(line).rect();
        assert!(
            heading.bottom() <= at.top() && at.bottom() <= foot.top(),
            "{line} at {at:?} between {heading:?} and {foot:?}"
        );
    }
    // The foot has the state and Stop, and none of the numbers.
    let (stop, state) = (
        h.get_by_label("Stop").rect(),
        h.get_by_label("running").rect(),
    );
    assert!(stop.top() > foot.bottom() && state.top() > foot.bottom());
    // They scroll with the column: a long list pushes them under the
    // fold, and the foot stays.
    live.subjects = with_subjects(40).subjects;
    h.state_mut().snap = live;
    h.run();
    let heading = h.get_by_label(&statistics()).rect();
    assert!(heading.top() > foot.top(), "{heading:?} under {foot:?}");
    assert_eq!(h.get_by_label("OUTPUT").rect(), foot);
}

#[test]
fn the_foot_grows_with_what_an_output_left_and_the_button_stays_in_sight() {
    let mut h = sized(snapshot(), vec2(1440.0, 900.0));
    let idle = controls(&h);
    let floor = status_top(&h);
    h.state_mut().snap = ended(2);
    h.run();
    // The foot ends where it ended, over the status bar.
    assert_eq!(status_top(&h), floor);
    let last = h.get_by_label_contains("part-2.mp4").rect();
    assert!(last.bottom() <= floor && last.bottom() > floor - 24.0);
    // The heading went up by what was added under the button, and all
    // of it is in sight: the state, the note and the files.
    let now = controls(&h);
    assert!(now[0].top() < idle[0].top() - 40.0, "{now:?} for {idle:?}");
    assert!(now[3].bottom() < last.top());
    assert!(h.state().console.end_in_sight());
    // Back to an idle output, the foot is as low as it was.
    h.state_mut().snap = snapshot();
    h.run();
    assert_eq!(controls(&h), idle);
}

#[test]
fn the_foot_opens_about_as_high_as_the_controls_of_an_idle_output() {
    // The first frame places the foot by a guess, and the frames after
    // it by what the controls took: for an output that nobody has
    // started, as a window opens, the two are the same to two points, so
    // the first frame shows the controls where the second does.
    let mut idle = snapshot();
    idle.output = ac_engine::OutputView::default();
    let h = window(idle);
    let foot = h.state().console.foot.expect("a foot that was drawn");
    assert!((foot - FOOT_GUESS).abs() <= 2.0, "{foot}");
}

#[test]
fn the_foot_takes_no_more_than_its_share_of_the_panel() {
    // Sixty files are more than any window shows under the controls.
    let mut h = sized(ended(60), MIN_SIZE.into());
    let side = status_top(&h) - h.get_by_label(header::SOURCES).rect().bottom();
    let heading = h.get_by_label("OUTPUT").rect();
    let foot = status_top(&h) - heading.top();
    let most = side * FOOT_SHARE;
    // The heading is the foot's top but for its margin, and the panel
    // is the window less the header and the status bar, but for theirs.
    assert!(
        foot <= most + 24.0 && foot >= most - 48.0,
        "a foot of {foot} in a panel of {side}"
    );
    // So the column keeps room, and its first card is in sight.
    let director = h.get_by_label("DIRECTOR").rect();
    assert!(director.top() > 0.0 && director.bottom() < heading.top());
    // The last file is scrolled out within the foot, which says so of
    // the output's end.
    let last = h.get_by_label_contains("part-60.mp4").rect();
    assert!(last.top() > status_top(&h), "{last:?}");
    assert!(!h.state().console.end_in_sight());
    // The foot scrolls within itself, and the column does not move.
    h.get_by_label_contains("part-60.mp4").scroll_to_me();
    h.run();
    let last = h.get_by_label_contains("part-60.mp4").rect();
    assert!(last.bottom() <= status_top(&h), "{last:?}");
    assert_eq!(h.get_by_label("DIRECTOR").rect(), director);
}

#[test]
fn the_form_for_a_new_query_folds_under_its_line() {
    let fields = ["Name", "Prompt", "Add query"];
    let shown = |h: &Harness<'_, Window>| fields.map(|label| h.query_by_label(label).is_some());
    // A studio with a query opens with the form folded away.
    let mut h = window(snapshot());
    h.run();
    assert!(!h.state().snap.queries.is_empty());
    assert_eq!(shown(&h), [false; 3]);
    let folded = h.get_by_label("SUBJECTS").rect().top();
    // Its line unfolds it, and the subjects give way.
    h.get_by_label(ADD).click();
    h.run();
    assert_eq!(shown(&h), [true; 3]);
    let unfolded = h.get_by_label("SUBJECTS").rect().top();
    assert!(unfolded > folded + 100.0, "{unfolded} for {folded}");
    // What is typed there is kept while it is folded.
    h.state_mut().console.query_form().name = "Drummer".into();
    h.get_by_label(ADD).click();
    h.run();
    assert_eq!(shown(&h), [false; 3]);
    assert_eq!(h.get_by_label("SUBJECTS").rect().top(), folded);
    assert_eq!(h.state_mut().console.query_form().name, "Drummer");
    // The fold is the operator's: queries that come and go leave it.
    h.state_mut().snap.queries.clear();
    h.run();
    assert_eq!(shown(&h), [false; 3]);
    h.get_by_label(ADD).click();
    h.run();
    h.state_mut().snap = snapshot();
    h.run();
    assert_eq!(shown(&h), [true; 3]);
}

#[test]
fn a_query_is_added_through_the_unfolded_form() {
    let mut h = window(snapshot());
    h.get_by_label(ADD).click();
    h.run();
    // Nothing to add yet.
    assert!(h.get_by_label("Add query").accesskit_node().is_disabled());
    let form = h.state_mut().console.query_form();
    (form.name, form.prompt) = ("Drummer".into(), "drummer".into());
    h.run();
    let _ = sent(&mut h);
    h.get_by_label("Add query").click();
    h.run();
    let asked = sent(&mut h);
    assert!(
        matches!(
            asked.as_slice(),
            [EngineCommand::AddQuery { name, prompt, presets: Some(presets), literal: false }]
                if name == "Drummer" && prompt == "drummer" && !presets.is_empty()
        ),
        "{asked:?}"
    );
    // The form is empty again, and still unfolded for the next.
    assert_eq!(h.state_mut().console.query_form().name, "");
    assert!(h.query_by_label("Add query").is_some());
}

#[test]
fn a_studio_without_a_query_opens_with_the_form_unfolded() {
    let mut empty = snapshot();
    empty.queries.clear();
    let mut h = window(empty);
    h.run();
    for label in ["Name", "Prompt", "Add query", ADD] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // Adding the first query does not fold it: the next may follow.
    h.state_mut().snap = snapshot();
    h.run();
    assert!(h.query_by_label("Add query").is_some());
}

/// A prompt that is longer than three lines of the side panel.
const LONG_PROMPT: &str = "the second guitarist from the left with the red guitar, who steps \
                           forward for the solo and back again, and not the bass player";

/// A studio that lists all that it can, each at its longest: two
/// cameras, a long prompt, six subjects with long names that are on
/// air, pinned and hidden, a held preview with a long name, and a live
/// output that records to a long path.
fn crowded() -> EngineSnapshot {
    let mut snap = with_subjects(6);
    let mut second = snap.sources[0].clone();
    second.id = SourceId("balcony-left-camera".into());
    snap.sources.push(second);
    for s in &mut snap.subjects {
        s.query = QueryId("the-second-guitarist-from-the-left".into());
        (s.protected, s.pinned, s.hidden) = (true, true, true);
    }
    let query = &mut snap.queries[0];
    query.name = "The second guitarist from the left".into();
    query.prompt = LONG_PROMPT.into();
    query.parse.model_phrase = LONG_PROMPT.into();
    let mut shot = fixtures::subject_shot("stage/7/medium-close", ShotStatus::Tracking, 0.9);
    shot.name = "The second guitarist from the left 7 Medium close".into();
    snap.director.mode = DirectorMode::Suggest;
    snap.director.preview_held = Some(shot.id.clone());
    snap.director.reason_text = LONG_PROMPT.into();
    snap.shots.push(shot);
    snap.output.state = OutputState::Running;
    snap.output.record_path = Some(
        Path::new("/Volumes/Shows of the year/The second guitarist from the left")
            .join("a-recording-with-a-very-long-name-for-its-file-2027-01-02.mp4"),
    );
    snap.output.stats = Some(fixtures::encoder_stats());
    snap
}

#[test]
fn the_panel_is_as_wide_as_it_opens_whatever_it_lists() {
    for size in [vec2(1440.0, 900.0), egui::Vec2::from(MIN_SIZE)] {
        // The cards begin a margin inside the panel, which ends the
        // window: the last 360 points of it, the width that the cards'
        // own tests draw them at.
        let edge = HARNESS_MARGIN + size.x - fixtures::SIDE_OPEN + 1.0 + 14.0;
        let mut plain = sized(snapshot(), size);
        // A panel is as wide as its contents were on the frame before:
        // one more frame shows what the last made of it.
        plain.step();
        let headings = |h: &Harness<'_, Window>| {
            ["DIRECTOR", "PROMPTS", "OUTPUT"].map(|label| h.get_by_label(label).rect().left())
        };
        assert_eq!(headings(&plain), [edge; 3], "at {size}");
        let monitor = plain.get_by_label_contains("PROGRAM").rect();
        // A studio that lists all it can at its longest takes no more.
        let mut h = sized(crowded(), size);
        h.step();
        assert_eq!(headings(&h), [edge; 3], "crowded at {size}");
        assert_eq!(
            h.get_by_label_contains("PROGRAM").rect().x_range(),
            monitor.x_range()
        );
        // Scrolled to its end too, where the subjects and the output's
        // statistics are.
        h.get_by_label(&statistics()).scroll_to_me();
        h.run();
        h.step();
        assert_eq!(headings(&h)[2], edge, "scrolled at {size}");
        assert_eq!(
            h.get_by_label_contains("PROGRAM").rect().x_range(),
            monitor.x_range()
        );
    }
}

/// Drags the side panel's edge, which is at `from` points from the
/// window's left, to `to`, as a mouse does: a frame each for the move
/// onto it, the press, the move and the release.
fn drag_edge(h: &mut Harness<'_, Window>, from: f32, to: f32) {
    let button = |x: f32, pressed: bool| Event::PointerButton {
        pos: pos2(x, 300.0),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let steps = [
        Event::PointerMoved(pos2(from, 300.0)),
        button(from, true),
        Event::PointerMoved(pos2(to, 300.0)),
        button(to, false),
    ];
    for event in steps {
        h.input_mut().events.push(event);
        h.step();
    }
    h.run();
    h.step();
}

#[test]
fn the_panel_is_as_wide_as_its_edge_is_dragged_whatever_it_lists() {
    let size = vec2(1440.0, 900.0);
    let right = HARNESS_MARGIN + size.x;
    // Where the panel's edge is, by the cards that begin a margin inside
    // (the harness gives rectangles in pixels).
    let edge = |h: &Harness<'_, Window>| {
        let headings = ["DIRECTOR", "PROMPTS", "OUTPUT"]
            .map(|label| h.get_by_label(label).rect().left() / h.ctx.pixels_per_point());
        assert_eq!(headings, [headings[0]; 3]);
        headings[0] - 14.0 - 1.0
    };
    // A display of two pixels a point, where an edge can be dragged to
    // half a point.
    let mut h = harness(size, 2.0).build_ui_state(
        |ui, w: &mut Window| {
            let sent = w.console.frame(ui, &w.snap, Vec::new(), w.quitting);
            w.sent.extend(sent);
        },
        state(crowded()),
    );
    h.run();
    h.step();
    assert_eq!(edge(&h), right - SIDE_WIDTH);
    // Wider, narrower, and to half a point: the panel is as wide as
    // that, on the frames after too.
    let mut at = right - SIDE_WIDTH;
    for width in [420.0, 320.5, 331.0] {
        drag_edge(&mut h, at, right - width);
        at = right - width;
        for _ in 0..3 {
            assert_eq!(edge(&h), at, "dragged to {width}");
            h.step();
        }
        // Whatever of the column is in sight.
        h.get_by_label(&statistics()).scroll_to_me();
        h.run();
        h.step();
        assert_eq!(edge(&h), at, "scrolled at {width}");
    }
    // No narrower than its narrowest, however far the edge is dragged.
    drag_edge(&mut h, at, right - 120.0);
    assert_eq!(edge(&h), right - 300.0);
    // The monitors have the rest.
    let monitor = h.get_by_label_contains("PROGRAM").rect() / h.ctx.pixels_per_point();
    assert!(monitor.right() <= right - 300.0, "{monitor:?}");
}

#[test]
fn an_alarm_over_the_status_bar_lifts_the_foot_whole() {
    let mut h = sized(snapshot(), vec2(1440.0, 900.0));
    let idle = controls(&h);
    // The output fails in a later snapshot, and the console raises its
    // alarm over the status bar.
    let mut failed = snapshot();
    failed.output.state = OutputState::Failed("ffmpeg exited".into());
    failed.tick = h.state().snap.tick + 30;
    failed.media_time = h.state().snap.media_time + Duration::from_secs(1);
    h.state_mut().snap = failed;
    h.run();
    h.step();
    let alarm = h
        .get_all_by_label_contains("output failed: ffmpeg exited")
        .find(|line| line.accesskit_node().role() == Role::Label)
        .expect("the alarm's line")
        .rect();
    assert!(alarm.left() < idle[0].left() && alarm.top() < status_top(&h));
    // The foot stands over it: every control went up by as much, none
    // changed its size, and Start is still the foot's end.
    let now = controls(&h);
    let lift = idle[0].top() - now[0].top();
    assert!(lift > 20.0, "{lift}");
    for (was, is) in idle.iter().zip(now) {
        assert_eq!(is.size(), was.size());
        assert!(
            (was.top() - is.top() - lift).abs() < 0.01,
            "{was:?} to {is:?}"
        );
        assert_eq!(is.x_range(), was.x_range());
    }
    assert!(now[3].bottom() < alarm.top(), "{now:?} over {alarm:?}");
    assert!(h.state().console.end_in_sight());
}
