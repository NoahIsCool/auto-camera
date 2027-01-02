//! The director's and the queries' cards: that they draw without asking
//! for anything, what a query's row says and asks for, and that no line
//! of theirs widens the side panel.

use std::time::Duration;

use ac_core::QueryId;
use ac_engine::{MatchView, ShotStatus};
use eframe::egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::ui::fixtures::{
    FLOW_CLEAR, SIDE_NARROW, SIDE_OPEN, Side, draw_at, side, snapshot, subject_shot, widths,
};

#[test]
fn the_panels_render_headless_without_commands() {
    let ctx = egui::Context::default();
    let mut snap = snapshot();
    // A query with prompt feedback from two passes, one empty.
    let mut second = snap.queries[0].clone();
    second.id = QueryId("other".into());
    for count in [2, 0] {
        second.matches.push(found(&snap, count));
    }
    snap.queries.push(second);
    snap.sources[0].discovery_enabled = true;
    let mut q = QueryForm::default();
    let mut commands = Vec::new();
    let prompts = PromptReader::new(ac_core::Lexicon::builtin(), false);
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        commands.clear();
        commands.extend(director(ui, &snap, snap.director.suggestion.as_ref()));
        commands.extend(queries(ui, &snap, &mut q, &prompts));
        status_bar(ui, &snap, true, Some(("cut: no preview", true)));
    });
    assert!(commands.is_empty(), "{commands:?}");
}

/// What the newest pass on the first source of `snap` found: `count`
/// boxes, the best at 0.8.
fn found(snap: &EngineSnapshot, count: usize) -> MatchView {
    MatchView {
        source: snap.sources[0].id.clone(),
        seq: 7,
        pts: Duration::from_secs(1),
        count,
        best: (count > 0).then_some(0.8),
        kept: count,
        floor: 0.35,
        ignored: 0,
    }
}

/// [`snapshot`] with a detector that found two boxes for its query, and
/// a second query whose prompt is `prompt`.
fn two_queries(prompt: &str) -> EngineSnapshot {
    let mut snap = snapshot();
    snap.sources[0].discovery_enabled = true;
    let pass = found(&snap, 2);
    snap.queries[0].matches.push(pass);
    let mut second = snap.queries[0].clone();
    second.id = QueryId("guitar".into());
    second.name = "Guitar".into();
    second.prompt = prompt.into();
    second.parse.model_phrase = prompt.into();
    second.presets.truncate(1);
    second.matches.clear();
    snap.queries.push(second);
    snap
}

/// What a card of these tests draws from and asks for.
struct Drawn {
    /// The snapshot drawn.
    snap: EngineSnapshot,
    /// The form for a new query.
    form: QueryForm,
    /// The commands asked for, oldest first.
    asked: Vec<EngineCommand>,
}

/// A window with the queries' card for `snap` in a side panel that opens
/// `width` wide.
fn prompts(snap: EngineSnapshot, width: f32) -> Harness<'static, Side<Drawn>> {
    let state = Drawn {
        snap,
        form: QueryForm::default(),
        asked: Vec::new(),
    };
    let reader = PromptReader::new(ac_core::Lexicon::builtin(), false);
    side(state, "Prompts", width, move |ui, drawn| {
        let asked = queries(ui, &drawn.snap, &mut drawn.form, &reader);
        drawn.asked.extend(asked);
    })
}

/// A window with the director's card for `snap` in a side panel that
/// opens `width` wide.
fn directing(snap: EngineSnapshot, width: f32) -> Harness<'static, Side<Drawn>> {
    let state = Drawn {
        snap,
        form: QueryForm::default(),
        asked: Vec::new(),
    };
    side(state, "Director", width, |ui, drawn| {
        let asked = director(ui, &drawn.snap, None);
        drawn.asked.extend(asked);
    })
}

/// How many lines of text a label `height` high has, in a row whose
/// first line is `first` high: the lines after the first are as high as
/// their text.
fn lines_of(height: f32, first: f32) -> f32 {
    1.0 + (height - first) / 16.0
}

/// Every remove button, top to bottom.
fn removes(h: &Harness<'_, Side<Drawn>>) -> Vec<egui::Rect> {
    let mut found: Vec<egui::Rect> = h.query_all_by_label(REMOVE).map(|n| n.rect()).collect();
    found.sort_by(|a, b| a.top().total_cmp(&b.top()));
    found
}

#[test]
fn a_query_says_its_name_its_caption_and_what_the_detector_found_beside_its_button() {
    let snap = two_queries("guitar");
    let h = prompts(snap.clone(), SIDE_OPEN);
    let inner = h.state().inner;
    let buttons = removes(&h);
    assert_eq!(buttons.len(), 2);
    for (q, button) in snap.queries.iter().zip(&buttons) {
        let name = h.get_by_label(&q.name).rect();
        let caption = h.get_by_label(&query_line(q)).rect();
        let feedback = &match_lines(&snap, q)[0].0;
        let feedback = h.get_by_label(feedback).rect();
        // The button begins the card, on the middle of the name's line.
        assert!((button.left() - inner.min).abs() < 0.01, "{button:?}");
        assert!((button.center().y - name.center().y).abs() <= 1.0);
        // All that is said stands beside it, from one left edge: the
        // name, the caption after or under it, and the feedback under
        // both.
        assert!((name.left() - button.right() - 8.0).abs() < 0.01);
        assert!(caption.left() >= name.left() - 0.01);
        assert!((feedback.left() - name.left()).abs() < 0.01);
        assert!(feedback.top() >= caption.bottom() - 0.01);
        for said in [name, caption, feedback] {
            assert!(said.right() <= inner.max + 0.01, "{said:?} in {inner:?}");
        }
    }
    // The short caption has its name's line, and the rows follow one
    // another without running together.
    let short = h.get_by_label(&query_line(&snap.queries[1])).rect();
    let name = h.get_by_label("Guitar").rect();
    assert!((short.center().y - name.center().y).abs() <= 1.0);
    assert!((short.left() - name.right() - 8.0).abs() < 1.0);
    assert!(
        buttons[1].top()
            > h.get_by_label(&match_lines(&snap, &snap.queries[0])[0].0)
                .rect()
                .bottom()
    );
    assert_eq!(h.state().panel, SIDE_OPEN);
}

#[test]
fn a_long_prompt_reads_on_under_its_name_and_the_panel_is_as_wide_as_it_was() {
    // The fixture's own prompt is too long for one line of the panel as
    // it opens; the second is longer than three.
    let long = "the second guitarist from the left with the red guitar, who steps forward for \
                the solo and back again, and not the bass player beside them";
    let snap = two_queries(long);
    for width in [SIDE_OPEN, SIDE_NARROW] {
        let h = prompts(snap.clone(), width);
        assert_eq!(h.state().panel, width, "the panel grew");
        let inner = h.state().inner;
        assert!((inner.span() - (width - 28.0)).abs() < 0.01, "{inner:?}");
        let buttons = removes(&h);
        let first = h.get_by_label("Speaker").rect().height();
        let mut lines = Vec::new();
        for (q, button) in snap.queries.iter().zip(&buttons) {
            let name = h.get_by_label(&q.name).rect();
            let caption = h.get_by_label(&query_line(q)).rect();
            // Several lines, none past the card's right edge, and those
            // that follow the first begin under the name.
            let rows = lines_of(caption.height(), first);
            assert!(rows > 1.5 && (rows - rows.round()).abs() < 0.01, "{rows}");
            assert!(caption.right() <= inner.max + 0.01, "{caption:?}");
            assert!((caption.left() - name.left()).abs() < 0.01, "{caption:?}");
            assert!((caption.top() - name.top()).abs() < 0.01, "{caption:?}");
            // The button stays on the first line.
            assert!((button.center().y - name.center().y).abs() <= 1.0);
            lines.push(rows.round());
        }
        // The longer the prompt, the more lines; the narrower the panel,
        // the more lines.
        let fewest = if width == SIDE_OPEN { 2.0 } else { 3.0 };
        assert_eq!(lines[0], fewest, "{lines:?} at {width}");
        assert!(lines[1] >= lines[0] + 2.0, "{lines:?} at {width}");
        // The second query begins under all of the first.
        let first = &match_lines(&snap, &snap.queries[0])[0].0;
        assert!(buttons[1].top() > h.get_by_label(first).rect().bottom());
        // The form's line ends the card, whole.
        let add = h.get_by_label(ADD).rect();
        assert!(add.top() > buttons[1].bottom() && add.right() <= inner.max);
    }
}

/// [`two_queries`] with a short second prompt, and with a camera more
/// for each of `names`, whose newest passes found three boxes each for
/// the first query.
fn more_cameras(names: &[&str]) -> EngineSnapshot {
    let mut snap = two_queries("guitar");
    for (n, name) in names.iter().enumerate() {
        let id = ac_core::SourceId(format!("camera-{n}"));
        let mut camera = snap.sources[0].clone();
        camera.id = id.clone();
        camera.name = (*name).into();
        snap.sources.push(camera);
        let mut pass = found(&snap, 3);
        pass.source = id;
        snap.queries[0].matches.push(pass);
    }
    snap
}

/// [`more_cameras`] with two more.
fn three_cameras(names: [&str; 2]) -> EngineSnapshot {
    more_cameras(&names)
}

/// Where each line of what was found for the first query of `snap`
/// stands in `h`, in the cameras' order.
fn found_lines(h: &Harness<'_, Side<Drawn>>, snap: &EngineSnapshot) -> Vec<egui::Rect> {
    match_lines(snap, &snap.queries[0])
        .iter()
        .map(|(text, _, _)| h.get_by_label(text).rect())
        .collect()
}

#[test]
fn what_one_camera_found_has_a_row_of_the_card_with_the_line_on_its_middle() {
    // A caption of one line, so that the row is the name's line and the
    // line of what was found.
    let mut snap = two_queries("guitar");
    snap.queries.swap(0, 1);
    let pass = found(&snap, 3);
    snap.queries[0].matches.push(pass);
    let h = prompts(snap.clone(), SIDE_OPEN);
    let names = ["Guitar", "Speaker"].map(|name| h.get_by_label(name).rect());
    let lines = found_lines(&h, &snap);
    assert_eq!(lines.len(), 1);
    // The name's row, the card's gap, a row with the line, the gap.
    let (row, gap) = (names[0].height(), 6.0);
    assert_eq!(row, 26.0);
    assert!((names[1].top() - names[0].bottom() - (gap + row + gap)).abs() < 0.01);
    let middle = names[0].bottom() + gap + row / 2.0;
    assert!((lines[0].center().y - middle).abs() < 0.5, "{lines:?}");
    assert!(lines[0].height() < row / 2.0 + 1.0, "{lines:?}");
}

#[test]
fn what_each_camera_found_is_a_line_of_its_own_under_the_name() {
    let snap = three_cameras(["Balcony left", "Organ loft"]);
    let said = match_lines(&snap, &snap.queries[0]);
    assert_eq!(said.len(), 3);
    assert!(said[1].0.starts_with("Balcony left: ") && said[2].0.starts_with("Organ loft: "));
    let one = two_queries("guitar");
    for width in [SIDE_OPEN, SIDE_NARROW] {
        let h = prompts(snap.clone(), width);
        assert_eq!(h.state().panel, width, "the panel grew");
        let inner = h.state().inner;
        let name = h.get_by_label("Speaker").rect();
        let lines = found_lines(&h, &snap);
        // One line each, from the name's left edge, within the card.
        let text = lines[0].height();
        for line in &lines {
            assert!((line.left() - name.left()).abs() < 0.01, "{lines:?}");
            assert!(line.right() <= inner.max + 0.01, "{lines:?}");
            assert_eq!(line.height(), text, "{lines:?}");
        }
        // In the cameras' order, one close under the other.
        for pair in lines.windows(2) {
            assert!(
                (pair[1].top() - pair[0].bottom() - 2.0).abs() < 0.01,
                "{lines:?}"
            );
        }
        // The two lines more are all that the card is higher by than
        // with one camera.
        let before = prompts(one.clone(), width);
        let alone = found_lines(&before, &one)[0];
        assert!(
            (lines[0].top() - alone.top()).abs() < 0.01,
            "{alone:?} {lines:?}"
        );
        let next = |h: &Harness<'_, Side<Drawn>>| h.get_by_label("Guitar").rect().top();
        let more = next(&h) - next(&before);
        assert!((more - 2.0 * (text + 2.0)).abs() < 0.01, "{more}");
    }
}

#[test]
fn a_cameras_line_with_no_room_wraps_by_itself() {
    // A camera's name that no line of the panel holds with what it found.
    let long = "The camera on the balcony to the left of the organ";
    let snap = three_cameras([long, "Organ loft"]);
    for width in [SIDE_OPEN, SIDE_NARROW] {
        let h = prompts(snap.clone(), width);
        assert_eq!(h.state().panel, width, "the panel grew");
        let inner = h.state().inner;
        let name = h.get_by_label("Speaker").rect();
        let lines = found_lines(&h, &snap);
        let text = lines[0].height();
        // The long line is a block of its own: more than one line high,
        // from the name's left edge, and not past the card's right one.
        let rows = lines[1].height() / text;
        assert!(
            rows > 1.5 && (rows - rows.round()).abs() < 0.05,
            "{lines:?}"
        );
        assert!((lines[1].left() - name.left()).abs() < 0.01, "{lines:?}");
        assert!(lines[1].right() <= inner.max + 0.01, "{lines:?}");
        // The lines before and after it are as without it.
        for line in [lines[0], lines[2]] {
            assert_eq!(line.height(), text, "{lines:?}");
            assert!((line.left() - name.left()).abs() < 0.01, "{lines:?}");
        }
        for pair in lines.windows(2) {
            assert!(
                (pair[1].top() - pair[0].bottom() - 2.0).abs() < 0.01,
                "{lines:?}"
            );
        }
    }
}

#[test]
fn a_query_that_no_detector_looks_for_says_nothing_under_itself() {
    let with = two_queries("guitar");
    let mut without = with.clone();
    for source in &mut without.sources {
        source.discovery_enabled = false;
    }
    assert!(match_lines(&without, &without.queries[0]).is_empty());
    // From the end of what the first query says of itself to the next
    // query's first line.
    let under = |snap: &EngineSnapshot| {
        let h = prompts(snap.clone(), SIDE_OPEN);
        let caption = h.get_by_label(&query_line(&snap.queries[0])).rect();
        h.get_by_label("Guitar").rect().top() - caption.bottom()
    };
    // With no detector no room is kept for what none found: the next
    // query follows at the card's gap.
    assert!((under(&without) - 6.0).abs() < 0.01, "{}", under(&without));
    // With one, a row of the card and its gap more.
    assert!((under(&with) - 38.0).abs() < 0.01, "{}", under(&with));
}

#[test]
fn a_remove_button_asks_for_its_own_query() {
    let snap = two_queries("guitar");
    let mut h = prompts(snap, SIDE_OPEN);
    for (row, id) in [(1, "guitar"), (0, "speaker")] {
        let mut found: Vec<_> = h.query_all_by_label(REMOVE).collect();
        found.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        found[row].click();
        h.run();
        let asked = std::mem::take(&mut h.state_mut().state.asked);
        let wanted = EngineCommand::RemoveQuery {
            query: h.state().state.snap.queries[row].id.clone(),
        };
        assert_eq!(asked, [wanted]);
        assert_eq!(h.state().state.snap.queries[row].id.0, id);
    }
}

#[test]
fn a_held_preview_wraps_before_its_release_button() {
    let mut snap = snapshot();
    snap.director.mode = DirectorMode::Suggest;
    let mut shot = subject_shot("stage/7/medium-close", ShotStatus::Tracking, 0.9);
    shot.name = "The second guitarist from the left 7 Medium close".into();
    snap.director.preview_held = Some(shot.id.clone());
    snap.shots.push(shot);
    for width in [SIDE_OPEN, SIDE_NARROW] {
        let mut h = directing(snap.clone(), width);
        assert_eq!(h.state().panel, width, "the panel grew");
        let inner = h.state().inner;
        let held = h
            .get_by_label("Preview held: The second guitarist from the left 7 Medium close")
            .rect();
        let release = h.get_by_label("Release").rect();
        let line = h.get_by_label("Mode").rect().height();
        assert!(held.height() > 1.5 * line, "{held:?} at {width}");
        for part in [held, release] {
            assert!(part.left() >= inner.min - 0.01 && part.right() <= inner.max + 0.01);
        }
        h.get_by_label("Release").click();
        h.run();
        assert_eq!(h.state().state.asked, [EngineCommand::ReleasePreview]);
    }
    // A short one has its button on its line.
    let mut short = snapshot();
    short.director.mode = DirectorMode::Suggest;
    short.director.preview_held = Some(short.shots[0].id.clone());
    let h = directing(short, SIDE_OPEN);
    let held = h.get_by_label_contains("Preview held:").rect();
    let release = h.get_by_label("Release").rect();
    assert!(release.left() > held.right() && held.y_range().contains(release.center().y));
    // With the director off nothing is held.
    let mut off = snapshot();
    off.director.preview_held = Some(off.shots[0].id.clone());
    off.director.mode = DirectorMode::Off;
    let h = directing(off, SIDE_OPEN);
    assert!(h.query_by_label("Release").is_none());
}

/// A prompt that is longer than three lines of the side panel.
const LONG: &str = "the second guitarist from the left with the red guitar, who steps forward for \
                    the solo and back again, and not the bass player beside them";

#[test]
fn at_no_width_do_the_queries_take_more_than_their_card() {
    // Prompts of two and of many lines, and cameras with names that
    // wrap: at one width or another every word is the last that has room
    // on its line.
    let mut snap = more_cameras(&[
        "The camera on the balcony to the left of the organ",
        "A second camera at the back of the hall, by the sound desk",
        "The camera that looks down from the gallery over the choir",
        "One more on a stand between the pulpit and the piano",
        "The small camera that the drummer has beside the hi-hat",
        "Loft",
    ]);
    snap.queries[1].prompt = LONG.into();
    snap.queries[1].parse.model_phrase = LONG.into();
    let captions: Vec<String> = snap.queries.iter().map(query_line).collect();
    let mut h = prompts(snap, SIDE_NARROW);
    // In the look as it is, and with half a point more between the
    // remove button and the text: what is left beside the button is then
    // half a point more than a whole number, which text is not to be
    // given to wrap in.
    for apart in [0.0, 0.5] {
        h.ctx
            .all_styles_mut(|style| style.spacing.item_spacing.x += apart);
        for width in widths(420.0) {
            draw_at(&mut h, width);
            // What reads on beside a name keeps clear of the card's edge.
            let edge = h.state().inner.max - FLOW_CLEAR;
            for caption in &captions {
                let at = h.get_by_label(caption).rect();
                assert!(at.right() <= edge, "{at:?} at {width}");
            }
        }
    }
    // Nor does the form for a new query, unfolded, with a prompt typed.
    let mut empty = snapshot();
    empty.queries.clear();
    let mut h = prompts(empty, SIDE_NARROW);
    h.state_mut().state.form.name = "The second guitarist".into();
    h.state_mut().state.form.prompt = LONG.into();
    h.run();
    assert!(h.query_by_label("Add query").is_some());
    for width in widths(420.0) {
        draw_at(&mut h, width);
        // The form has the card's width: its labels begin at the card's
        // left edge, and its fields end at the right one.
        let inner = h.state().inner;
        let name = h.get_by_label("Name").rect();
        assert!(
            (name.left() - inner.min).abs() < 0.01,
            "{name:?} at {width}"
        );
        let fields: Vec<egui::Rect> = h
            .get_all_by_role(Role::TextInput)
            .map(|field| field.rect())
            .collect();
        assert_eq!(fields.len(), 2);
        for field in fields {
            assert!(
                (field.right() - inner.max).abs() < 0.01,
                "{field:?} at {width}"
            );
        }
    }
}

#[test]
fn at_no_width_does_the_director_take_more_than_its_card() {
    // A suggestion and a held preview, both with a long name.
    let mut snap = snapshot();
    snap.director.mode = DirectorMode::Suggest;
    let mut shot = subject_shot("stage/7/medium-close", ShotStatus::Tracking, 0.9);
    shot.name = "The second guitarist from the left 7 Medium close".into();
    snap.director.preview_held = Some(shot.id.clone());
    snap.director.suggestion = Some(shot.id.clone());
    snap.director.reason_text = LONG.into();
    snap.shots.push(shot);
    let mut h = directing(snap, SIDE_NARROW);
    assert!(h.query_by_label("Release").is_some());
    for width in widths(420.0) {
        draw_at(&mut h, width);
        let edge = h.state().inner.max - FLOW_CLEAR;
        let held = h.get_by_label_contains("Preview held:").rect();
        assert!(held.right() <= edge, "{held:?} at {width}");
    }
}
