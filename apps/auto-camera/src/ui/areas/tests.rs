//! Tests of the form that marks areas to ignore: its arithmetic by
//! itself, and the form driven like an operator would, by drags and
//! clicks on what its AccessKit tree names.

use super::geometry::{FRAME, LIST_LEAST, MARGIN, SHORTEST, SMALLEST, TALLEST};
use super::*;
use crate::ui::fixtures::snapshot;
use ac_core::{QueryId, SubjectId, TrackState};
use ac_media::VideoFrame;
use eframe::egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

/// The form under test, the snapshot it draws over, and its last answer.
struct Form {
    /// The form.
    form: AreasForm,
    /// The studio it is drawn over.
    snap: EngineSnapshot,
    /// Its last answer.
    action: Option<Action>,
}

/// A harness on a form opened on `snap` as `ask` says.
fn harness(snap: EngineSnapshot, ask: &Ask, saving: Saving) -> Harness<'static, Form> {
    let form = AreasForm::new(&snap, ask, saving);
    let mut h = Harness::builder()
        .with_size(vec2(720.0, 900.0))
        .build_ui_state(
            |ui, f: &mut Form| {
                if let Some(a) = f.form.show(ui, &f.snap) {
                    f.action = Some(a);
                }
            },
            Form {
                form,
                snap,
                action: None,
            },
        );
    h.run();
    h
}

/// The height of the first frame of a form opened on `snap` as `ask`
/// says, in a window `window` points high: what a form lays out before
/// any frame has measured it (a harness has drawn several frames by the
/// time it can be asked).
fn first_height(snap: &EngineSnapshot, ask: &Ask, saving: Saving, window: f32) -> f32 {
    let mut form = AreasForm::new(snap, ask, saving);
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(720.0, window),
        )),
        ..Default::default()
    };
    let mut high = 0.0;
    let _ = egui::Context::default().run_ui(input, |ui| {
        let top = ui.cursor().top();
        form.show(ui, snap);
        high = ui.min_rect().bottom() - top;
    });
    high
}

/// A form on the one-camera studio of the fixtures, whose source ignores
/// `areas` as it opens.
fn stage(areas: &[Rect]) -> Harness<'static, Form> {
    let mut snap = snapshot();
    snap.sources[0].ignore = areas.to_vec();
    harness(snap, &on_stage(), Saving::Saved)
}

/// What opens the form on the fixtures' camera.
fn on_stage() -> Ask {
    Ask {
        source: SourceId("stage".into()),
        around: None,
    }
}

/// A subject of the fixtures' camera with the number `id` at `bbox`.
fn subject(id: u32, bbox: Rect) -> SubjectView {
    SubjectView {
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
    }
}

/// Where the picture of the source shown is drawn.
fn picture(h: &Harness<'_, Form>) -> egui::Rect {
    let form = &h.state().form;
    let name = picture_name(&form.entries[form.shown].name);
    h.get_by_label(&name).rect()
}

/// Drags from `from` to `to`, each a place on the picture as fractions
/// of it (which may lie outside it), the way a mouse does: down, two
/// moves, up.
fn drag(h: &mut Harness<'_, Form>, from: (f32, f32), to: (f32, f32)) {
    let p = picture(h);
    let place = |(x, y): (f32, f32)| pos2(p.left() + p.width() * x, p.top() + p.height() * y);
    let (a, b) = (place(from), place(to));
    h.drag_at(a);
    h.hover_at(a + (b - a) * 0.5);
    h.hover_at(b);
    h.drop_at(b);
    h.run();
}

/// Where the last frame painted pictures: the bounds of every mesh with
/// a texture of its own (text is no mesh, and a thumbnail is one).
fn painted(h: &Harness<'_, Form>) -> Vec<egui::Rect> {
    /// Collects them from `shape` and the shapes inside it.
    fn walk(shape: &egui::Shape, found: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, found)),
            egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                found.push(mesh.calc_bounds());
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

/// The outlines one point wide that the last frame painted in `color`,
/// which is how the form draws a subject (an area's outline is wider).
fn outlines(h: &Harness<'_, Form>, color: Color32) -> Vec<egui::Rect> {
    /// Collects them from `shape` and the shapes inside it.
    fn walk(shape: &egui::Shape, color: Color32, found: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, color, found)),
            egui::Shape::Rect(r) if r.stroke == Stroke::new(1.0, color) => found.push(r.rect),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, color, &mut found);
    }
    found
}

/// The areas the form holds for the source shown.
fn drawn(h: &Harness<'_, Form>) -> Vec<Rect> {
    let form = &h.state().form;
    form.entries[form.shown].rects.clone()
}

/// True when `a` and `b` are the same rectangle to within `slack`.
fn near(a: &Rect, b: &Rect, slack: f64) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(p, q)| (p - q).abs() <= slack)
}

/// True when `size` is `width` by `height` points, to a hundredth.
fn sized(size: Vec2, width: f32, height: f32) -> bool {
    (size.x - width).abs() < 0.01 && (size.y - height).abs() < 0.01
}

/// Whether the button `label` is off.
fn off(h: &Harness<'_, Form>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn a_drag_between_two_places_is_the_rectangle_between_them() {
    let wanted = Some(Rect::new(0.25, 0.5, 0.5, 0.25));
    assert_eq!(dragged((0.25, 0.5), (0.75, 0.75)), wanted);
    // From any corner to the one across.
    assert_eq!(dragged((0.75, 0.75), (0.25, 0.5)), wanted);
    assert_eq!(dragged((0.25, 0.75), (0.75, 0.5)), wanted);
    assert_eq!(dragged((0.75, 0.5), (0.25, 0.75)), wanted);
    // To a thousandth of the picture, each number short.
    assert_eq!(
        dragged((0.12345, 0.30004), (0.40061, 0.89999)),
        Some(Rect::new(0.123, 0.3, 0.278, 0.6))
    );
    assert_eq!(
        dragged((0.1, 0.1), (0.4, 0.7)),
        Some(Rect::new(0.1, 0.1, 0.3, 0.6))
    );
    // Places outside the picture count as its edge.
    assert_eq!(
        dragged((-0.5, 0.5), (0.5, 7.0)),
        Some(Rect::new(0.0, 0.5, 0.5, 0.5))
    );
    assert_eq!(
        dragged((0.0, 0.0), (1.0, 1.0)),
        Some(Rect::new(0.0, 0.0, 1.0, 1.0))
    );
}

#[test]
fn a_drag_shorter_than_the_smallest_area_marks_nothing() {
    assert_eq!(SMALLEST, 0.02);
    assert_eq!(dragged((0.5, 0.5), (0.5, 0.5)), None);
    assert_eq!(dragged((0.5, 0.5), (0.519, 0.9)), None);
    assert_eq!(dragged((0.5, 0.5), (0.9, 0.519)), None);
    assert_eq!(
        dragged((0.5, 0.5), (0.52, 0.52)),
        Some(Rect::new(0.5, 0.5, 0.02, 0.02))
    );
    // Also one that is long but lies outside the picture.
    assert_eq!(dragged((1.0, 0.2), (3.0, 0.8)), None);
    assert_eq!(dragged((0.2, -4.0), (0.8, 0.01)), None);
    // And places that are no numbers mark nothing.
    assert_eq!(dragged((f64::NAN, 0.2), (0.5, 0.8)), None);
}

#[test]
fn an_area_around_a_box_covers_it_with_room_to_spare() {
    let bbox = Rect::new(0.4, 0.3, 0.1, 0.2);
    let area = around(&bbox).unwrap();
    assert_eq!(area, Rect::new(0.39, 0.28, 0.12, 0.24));
    let areas = IgnoredAreas::new(vec![area]).unwrap();
    assert!(areas.covered(&bbox) > 0.999_999, "{}", areas.covered(&bbox));
    // The box may move by a tenth of its size and is still taken.
    let moved = Rect::new(0.41, 0.32, 0.1, 0.2);
    assert!(areas.covered(&moved) > 0.99, "{}", areas.covered(&moved));
    // Numbers that are not short are rounded outward, never inward.
    let odd = Rect::new(0.41237, 0.30009, 0.0911, 0.2003);
    let area = around(&odd).unwrap();
    assert_eq!(area, Rect::new(0.403, 0.28, 0.11, 0.241));
    assert!(area.x <= odd.x - MARGIN * odd.w && area.y <= odd.y - MARGIN * odd.h);
    assert!(area.right() >= odd.right() + MARGIN * odd.w - 1e-9);
    assert!(area.bottom() >= odd.bottom() + MARGIN * odd.h - 1e-9);
    for v in [area.x, area.y, area.w, area.h] {
        assert!(((v * 1000.0).round() - v * 1000.0).abs() < 1e-9, "{v}");
    }
}

#[test]
fn an_area_around_a_box_stays_in_the_picture_and_needs_a_box() {
    // At the picture's corner it is cut to the picture.
    let corner = around(&Rect::new(0.9, 0.0, 0.1, 0.5)).unwrap();
    assert_eq!(corner, Rect::new(0.89, 0.0, 0.11, 0.55));
    // A box that reaches past the picture too.
    let past = around(&Rect::new(-0.2, 0.8, 0.5, 0.5)).unwrap();
    assert_eq!(past, Rect::new(0.0, 0.75, 0.35, 0.25));
    // A very small box still gets an area the engine takes.
    let small = around(&Rect::new(0.5, 0.5, 0.0004, 0.0004)).unwrap();
    assert!(IgnoredAreas::new(vec![small]).is_ok(), "{small:?}");
    assert!(small.w >= 0.001 && small.h >= 0.001, "{small:?}");
    for bad in [
        Rect::new(0.5, 0.5, 0.0, 0.1),
        Rect::new(0.5, 0.5, 0.1, -0.1),
        Rect::new(f64::NAN, 0.5, 0.1, 0.1),
        Rect::new(0.5, 0.5, f64::INFINITY, 0.1),
        Rect::new(1.5, 0.5, 0.1, 0.1),
        Rect::new(0.5, -0.5, 0.1, 0.1),
    ] {
        assert_eq!(around(&bad), None, "{bad:?}");
    }
}

#[test]
fn a_place_is_a_fraction_of_the_picture_whatever_its_shape() {
    let picture = egui::Rect::from_min_size(pos2(100.0, 50.0), vec2(640.0, 360.0));
    assert_eq!(at(pos2(100.0, 50.0), picture), (0.0, 0.0));
    assert_eq!(at(pos2(740.0, 410.0), picture), (1.0, 1.0));
    assert_eq!(at(pos2(420.0, 140.0), picture), (0.5, 0.25));
    // Outside it is the nearest edge.
    assert_eq!(at(pos2(0.0, 1000.0), picture), (0.0, 1.0));
    assert_eq!(at(pos2(2000.0, -3.0), picture), (1.0, 0.0));
    // A picture without size has no places, and none is a number that
    // is none.
    let none = egui::Rect::from_min_size(pos2(5.0, 5.0), vec2(0.0, 0.0));
    assert_eq!(at(pos2(9.0, 9.0), none), (0.0, 0.0));
    // And back.
    assert_eq!(on((0.5, 0.25), picture), pos2(420.0, 140.0));
}

#[test]
fn the_picture_keeps_its_shape_within_the_form() {
    assert_eq!(picture_size((1920, 1080), TALLEST), vec2(640.0, 360.0));
    assert_eq!(picture_size((320, 180), TALLEST), vec2(640.0, 360.0));
    let four_by_three = picture_size((1024, 768), TALLEST);
    assert!(sized(four_by_three, 533.333, 400.0), "{four_by_three:?}");
    assert_eq!(picture_size((1080, 1920), TALLEST), vec2(225.0, 400.0));
    // A very wide one is as wide as the form.
    assert_eq!(picture_size((3840, 1080), TALLEST), vec2(640.0, 180.0));
    // A source that has said no size yet is drawn 16 by 9.
    assert_eq!(picture_size((0, 0), TALLEST), vec2(640.0, 360.0));
    assert_eq!(picture_size((1920, 0), TALLEST), vec2(640.0, 360.0));
    // In a low window it may not be as tall, and keeps its shape.
    assert_eq!(picture_size((1920, 1080), 180.0), vec2(320.0, 180.0));
    assert_eq!(picture_size((1024, 768), 150.0), vec2(200.0, 150.0));
    assert_eq!(picture_size((3840, 1080), 180.0), vec2(640.0, 180.0));
    assert_eq!(picture_size((0, 0), 360.0), vec2(640.0, 360.0));
}

#[test]
fn the_picture_and_the_list_share_what_the_window_has_left() {
    // A tall window: the picture at its tallest, the list with the rest.
    assert_eq!(tallest(1200.0, 250.0), TALLEST);
    assert_eq!(
        list_room(1200.0, 250.0, 360.0),
        1200.0 - FRAME - 250.0 - 360.0
    );
    // A lower one: the list keeps its least, the picture takes the rest.
    let picture = tallest(700.0, 250.0);
    assert_eq!(picture, 700.0 - FRAME - 250.0 - LIST_LEAST);
    assert_eq!(list_room(700.0, 250.0, picture), LIST_LEAST);
    // A picture that is less tall than it might be leaves the list more.
    assert_eq!(list_room(700.0, 250.0, picture - 40.0), LIST_LEAST + 40.0);
    // Where the window has the room, the parts add up to it and no more.
    for window in [560.0_f32, 600.0, 640.0, 760.0, 900.0, 1400.0] {
        for around in [180.0_f32, 250.0, 330.0] {
            let picture = tallest(window, around);
            let list = list_room(window, around, picture);
            assert!((SHORTEST..=TALLEST).contains(&picture), "{picture}");
            assert!(list >= LIST_LEAST, "{list}");
            let needs = FRAME + around + picture + list;
            let least = FRAME + around + SHORTEST + LIST_LEAST;
            assert!(
                needs <= window.max(least) + 0.01,
                "{window} {around}: {needs}"
            );
        }
    }
    // Too low for even that: both at their least, and the form is taller
    // than the window (which the app's smallest window never is).
    assert_eq!(tallest(300.0, 250.0), SHORTEST);
    assert_eq!(list_room(300.0, 250.0, SHORTEST), LIST_LEAST);
}

#[test]
fn a_wide_shot_of_the_program_s_shape_shows_the_whole_picture() {
    assert!(whole(&Rect::FULL));
    assert!(whole(&Rect::new(0.0, 0.0, 1.0, 0.9995)));
    // A 4 by 3 camera under a 16 by 9 program, and a 16 by 9 camera
    // under a 4 by 3 one.
    assert!(!whole(&Rect::new(0.0, 0.125, 1.0, 0.75)));
    assert!(!whole(&Rect::new(0.125, 0.0, 0.75, 1.0)));
    // Where the wide shot's picture lies on a picture 400 by 300.
    let picture = egui::Rect::from_min_size(pos2(20.0, 40.0), vec2(400.0, 300.0));
    assert_eq!(
        placed(&Rect::new(0.0, 0.125, 1.0, 0.75), picture),
        egui::Rect::from_min_size(pos2(20.0, 77.5), vec2(400.0, 225.0))
    );
    assert_eq!(placed(&Rect::FULL, picture), picture);
}

#[test]
fn an_area_s_line_says_where_it_is_in_percent() {
    assert_eq!(
        area_line(0, &Rect::new(0.0, 0.8, 1.0, 0.2)),
        "Area 1 · left 0 %, top 80 %, 100 % wide, 20 % high"
    );
    assert_eq!(
        area_line(7, &Rect::new(0.625, 0.05, 0.3, 0.123)),
        "Area 8 · left 62.5 %, top 5 %, 30 % wide, 12.3 % high"
    );
    assert_eq!(remove_name(0), "Remove area 1");
    assert_eq!(
        full_line(),
        "A camera takes 8 areas at most. Remove one to mark another."
    );
}

#[test]
fn what_apply_would_give_up_is_said_in_plain_words() {
    let areas = IgnoredAreas::new(vec![Rect::new(0.0, 0.0, 0.5, 1.0)]).unwrap();
    let inside = |id| subject(id, Rect::new(0.1, 0.1, 0.2, 0.2));
    let outside = subject(9, Rect::new(0.7, 0.1, 0.2, 0.2));
    let line = |subjects: &[SubjectView]| {
        let here: Vec<&SubjectView> = subjects.iter().collect();
        outcome(&here, &areas)
    };
    assert_eq!(line(&[]), None);
    assert_eq!(line(std::slice::from_ref(&outside)), None);
    assert_eq!(
        line(&[inside(1), outside.clone()]).as_deref(),
        Some("1 subject here lies in these areas and will be given up.")
    );
    assert_eq!(
        line(&[inside(1), inside(2), inside(3)]).as_deref(),
        Some("3 subjects here lie in these areas and will be given up.")
    );
    // One on air or pinned is spared by the engine, and said apart.
    let on_air = SubjectView {
        protected: true,
        ..inside(4)
    };
    let pinned = SubjectView {
        pinned: true,
        ..inside(5)
    };
    assert_eq!(
        line(std::slice::from_ref(&on_air)).as_deref(),
        Some(
            "1 subject on air or pinned stays for now; the detector will not find it there \
             again."
        )
    );
    assert_eq!(
        line(&[inside(1), on_air, pinned, outside]).as_deref(),
        Some(
            "1 subject here lies in these areas and will be given up. 2 subjects on air or \
             pinned stay for now; the detector will not find them there again."
        )
    );
    // The engine asks a subject's own box and the box the detector gave
    // it last, and so does the line: a tracker that has carried the box
    // out of the areas, or into them, does not save the subject.
    let carried_out = SubjectView {
        anchor: Rect::new(0.1, 0.1, 0.2, 0.2),
        ..subject(6, Rect::new(0.45, 0.1, 0.2, 0.2))
    };
    let carried_in = SubjectView {
        anchor: Rect::new(0.45, 0.1, 0.2, 0.2),
        ..inside(7)
    };
    assert!(!areas.ignores(&carried_out.bbox) && !areas.ignores(&carried_in.anchor));
    assert!(taken(&carried_out, &areas) && taken(&carried_in, &areas));
    assert!(!taken(&subject(8, Rect::new(0.45, 0.1, 0.2, 0.2)), &areas));
    assert_eq!(
        line(&[carried_out, carried_in]).as_deref(),
        Some("2 subjects here lie in these areas and will be given up.")
    );
    // Without areas nothing is said, whoever is there.
    let here = [inside(1)];
    let here: Vec<&SubjectView> = here.iter().collect();
    assert_eq!(outcome(&here, &IgnoredAreas::default()), None);
}

#[test]
fn a_drag_on_the_picture_marks_an_area_and_apply_hands_it_over() {
    let mut h = stage(&[]);
    assert!(off(&h, APPLY), "nothing to apply yet");
    assert!(!h.state().form.edited());
    assert!(
        h.query_by_label("No area is marked on this camera.")
            .is_some()
    );
    assert_eq!(picture(&h).size(), vec2(640.0, 360.0));
    drag(&mut h, (0.25, 0.5), (0.75, 1.0));
    let areas = drawn(&h);
    assert_eq!(areas.len(), 1, "{areas:?}");
    assert!(
        near(&areas[0], &Rect::new(0.25, 0.5, 0.5, 0.5), 0.002),
        "{areas:?}"
    );
    assert!(h.state().form.edited());
    assert_eq!(h.state().form.drag, None, "the drag ended with the button");
    assert!(h.query_by_label(&area_line(0, &areas[0])).is_some());
    assert!(
        h.query_by_label("No area is marked on this camera.")
            .is_none()
    );
    assert_eq!(h.state().action, None, "drawing sends nothing");
    assert!(!off(&h, APPLY));
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(Action::Apply(vec![(SourceId("stage".into()), areas)]))
    );
}

#[test]
fn a_drag_the_other_way_or_past_the_edge_marks_what_lies_on_the_picture() {
    let mut h = stage(&[]);
    drag(&mut h, (0.75, 1.0), (0.25, 0.5));
    drag(&mut h, (0.5, 0.25), (1.4, -0.3));
    let areas = drawn(&h);
    assert_eq!(areas.len(), 2, "{areas:?}");
    assert!(
        near(&areas[0], &Rect::new(0.25, 0.5, 0.5, 0.5), 0.002),
        "{areas:?}"
    );
    assert!(
        near(&areas[1], &Rect::new(0.5, 0.0, 0.5, 0.25), 0.002),
        "{areas:?}"
    );
    assert!(IgnoredAreas::new(areas).is_ok());
}

#[test]
fn a_click_or_a_slip_marks_nothing() {
    let mut h = stage(&[]);
    drag(&mut h, (0.5, 0.5), (0.5, 0.5));
    drag(&mut h, (0.5, 0.5), (0.51, 0.9));
    assert_eq!(drawn(&h), []);
    assert_eq!(h.state().form.drag, None, "and no drag is left over");
    assert!(off(&h, APPLY));
    assert!(!h.state().form.edited());
}

#[test]
fn remove_takes_one_area_and_the_rest_move_up() {
    let (a, b, c) = (
        Rect::new(0.0, 0.8, 1.0, 0.2),
        Rect::new(0.6, 0.1, 0.3, 0.3),
        Rect::new(0.0, 0.0, 0.1, 0.1),
    );
    let mut h = stage(&[a, b, c]);
    for (i, area) in [a, b, c].iter().enumerate() {
        assert!(h.query_by_label(&area_line(i, area)).is_some(), "{i}");
    }
    assert!(off(&h, APPLY), "the lists are as the engine has them");
    h.get_by_label(&remove_name(1)).click();
    h.run();
    assert_eq!(drawn(&h), [a, c]);
    assert!(h.query_by_label(&area_line(1, &c)).is_some());
    assert!(h.query_by_label(&remove_name(2)).is_none());
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(Action::Apply(vec![(SourceId("stage".into()), vec![a, c])]))
    );
}

#[test]
fn a_list_put_back_as_it_was_is_nothing_to_apply() {
    let kept = Rect::new(0.0, 0.8, 1.0, 0.2);
    let mut h = stage(&[kept]);
    drag(&mut h, (0.1, 0.1), (0.4, 0.4));
    assert!(!off(&h, APPLY));
    h.get_by_label(&remove_name(1)).click();
    h.run();
    assert_eq!(drawn(&h), [kept]);
    assert!(off(&h, APPLY));
    assert!(!h.state().form.edited());
    // A press on a button that is off answers nothing.
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(h.state().action, None);
    // Clearing the list is a change, and Apply hands over the empty list.
    h.get_by_label(&remove_name(0)).click();
    h.run();
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(Action::Apply(vec![(SourceId("stage".into()), Vec::new())]))
    );
}

#[test]
fn cancel_answers_cancel_whatever_was_drawn() {
    let mut h = stage(&[]);
    drag(&mut h, (0.1, 0.1), (0.4, 0.4));
    h.get_by_label(CANCEL).click();
    h.run();
    assert_eq!(h.state().action, Some(Action::Cancel));
}

#[test]
fn a_camera_takes_eight_areas_and_the_form_says_so() {
    let eight: Vec<Rect> = (0..8)
        .map(|i| Rect::new(0.1 * f64::from(i), 0.0, 0.05, 0.05))
        .collect();
    let mut h = stage(&eight[..7]);
    assert!(h.query_by_label(&full_line()).is_none());
    drag(&mut h, (0.1, 0.5), (0.4, 0.9));
    assert_eq!(drawn(&h).len(), 8);
    assert!(h.query_by_label(&full_line()).is_some());
    // One more drag marks nothing.
    drag(&mut h, (0.5, 0.5), (0.9, 0.9));
    assert_eq!(drawn(&h).len(), 8);
    assert!(IgnoredAreas::new(drawn(&h)).is_ok());
    // Until one is removed.
    h.get_by_label(&remove_name(0)).click();
    h.run();
    assert!(h.query_by_label(&full_line()).is_none());
    drag(&mut h, (0.5, 0.5), (0.9, 0.9));
    assert_eq!(drawn(&h).len(), 8);
}

#[test]
fn the_subjects_an_area_would_take_are_counted_before_apply() {
    let mut snap = snapshot();
    snap.subjects = vec![
        subject(1, Rect::new(0.1, 0.1, 0.1, 0.2)),
        subject(2, Rect::new(0.7, 0.5, 0.1, 0.3)),
        SubjectView {
            protected: true,
            ..subject(3, Rect::new(0.2, 0.2, 0.1, 0.1))
        },
    ];
    // A subject of another camera at the same place is not counted here.
    snap.subjects.push(SubjectView {
        source: SourceId("balcony".into()),
        ..subject(4, Rect::new(0.1, 0.1, 0.1, 0.2))
    });
    let mut h = harness(snap, &on_stage(), Saving::Saved);
    let gone = "1 subject here lies in these areas and will be given up.";
    let spared = "1 subject on air or pinned stays for now; the detector will not find it \
                  there again.";
    assert!(h.query_by_label_contains("given up").is_none());
    drag(&mut h, (0.0, 0.0), (0.5, 0.5));
    assert!(h.query_by_label(&format!("{gone} {spared}")).is_some());
    // An area over nobody says nothing.
    h.get_by_label(&remove_name(0)).click();
    h.run();
    drag(&mut h, (0.4, 0.0), (0.6, 0.2));
    assert!(h.query_by_label_contains("given up").is_none());
    assert!(h.query_by_label_contains("on air or pinned").is_none());
}

#[test]
fn a_form_opened_for_a_subject_has_an_area_around_it() {
    let bbox = Rect::new(0.6, 0.1, 0.2, 0.3);
    let mut snap = snapshot();
    snap.subjects = vec![subject(7, bbox)];
    let ask = Ask {
        around: Some(bbox),
        ..on_stage()
    };
    let mut h = harness(snap.clone(), &ask, Saving::Saved);
    let areas = drawn(&h);
    assert_eq!(areas, [around(&bbox).unwrap()]);
    assert!(h.state().form.edited(), "it is not applied yet");
    assert!(
        h.query_by_label("1 subject here lies in these areas and will be given up.")
            .is_some()
    );
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(Action::Apply(vec![(SourceId("stage".into()), areas)]))
    );
    // A camera that is full gets none, and neither does a box that is
    // no box or a camera the studio does not have.
    let eight: Vec<Rect> = (0..8)
        .map(|i| Rect::new(0.1 * f64::from(i), 0.0, 0.05, 0.05))
        .collect();
    let mut full = snap.clone();
    full.sources[0].ignore = eight.clone();
    assert_eq!(drawn(&harness(full, &ask, Saving::Saved)), eight);
    let no_box = Ask {
        around: Some(Rect::new(0.5, 0.5, 0.0, 0.0)),
        ..on_stage()
    };
    assert_eq!(drawn(&harness(snap.clone(), &no_box, Saving::Saved)), []);
    let elsewhere = Ask {
        source: SourceId("balcony".into()),
        around: Some(bbox),
    };
    let h = harness(snap, &elsewhere, Saving::Saved);
    assert_eq!(drawn(&h), [], "the first camera, with nothing drawn");
    assert!(!h.state().form.edited());
}

#[test]
fn each_camera_has_its_own_list_and_apply_hands_over_those_that_changed() {
    let mut snap = snapshot();
    let kept = Rect::new(0.0, 0.8, 1.0, 0.2);
    snap.sources[0].ignore = vec![kept];
    let mut balcony = snap.sources[0].clone();
    balcony.id = SourceId("balcony".into());
    balcony.name = "Balcony".into();
    balcony.ignore = Vec::new();
    // A camera whose picture is 4 by 3. Under the 16 by 9 program its
    // wide shot is the middle three quarters of that picture.
    (balcony.width, balcony.height) = (640, 480);
    snap.sources.push(balcony);
    let middle = Rect::new(0.0, 0.125, 1.0, 0.75);
    assert!(snap.shots[0].crop == Rect::FULL && snap.shots[0].thumbnail.is_none());
    snap.shots[0].thumbnail = Some(thumbnail(10));
    let mut wide = snap.shots[0].clone();
    wide.source = SourceId("balcony".into());
    wide.crop = middle;
    wide.thumbnail = Some(thumbnail(30));
    snap.shots.push(wide);
    let ask = Ask {
        source: SourceId("balcony".into()),
        around: None,
    };
    let mut h = harness(snap, &ask, Saving::Saved);
    assert_eq!(h.state().form.shown, 1, "opened on the camera asked for");
    // As drawn it is set on whole pixels.
    let size = picture(&h).size();
    assert!(
        (size.x - 533.3).abs() < 0.6 && (size.y - 400.0).abs() < 0.6,
        "{size:?}"
    );
    // The wide shot's picture lies on the middle three quarters of it,
    // and the form says what the dark bands above and below are.
    let (whole_picture, shown) = (picture(&h), painted(&h));
    assert_eq!(shown.len(), 1, "{shown:?}");
    let expected = placed(&middle, whole_picture);
    assert!(
        (shown[0].min - expected.min).length() < 0.6
            && (shown[0].max - expected.max).length() < 0.6,
        "{:?} for {expected:?}",
        shown[0]
    );
    assert!((shown[0].height() - 300.0).abs() < 0.6, "{:?}", shown[0]);
    assert!(h.query_by_label(BANDS).is_some());
    // A drag over the upper right quarter of the picture, band and all,
    // is that quarter of what the camera sees.
    drag(&mut h, (0.5, 0.0), (1.0, 0.5));
    let marked = drawn(&h);
    assert!(
        near(&marked[0], &Rect::new(0.5, 0.0, 0.5, 0.5), 0.003),
        "{marked:?}"
    );
    // The other camera's list is its own, and a rectangle in the making
    // (a drag is not over while a key chooses another camera) is not
    // taken along to it.
    h.state_mut().form.drag = Some(((0.1, 0.1), (0.6, 0.6)));
    let stage_name = h.state().snap.sources[0].name.clone();
    h.get_by_label(&stage_name).click();
    h.run();
    assert_eq!(h.state().form.shown, 0);
    assert_eq!(h.state().form.drag, None);
    assert_eq!(drawn(&h), [kept]);
    // This camera has the program's shape: its wide shot fills the
    // picture, and there are no bands to explain.
    let (whole_picture, shown) = (picture(&h), painted(&h));
    assert_eq!(whole_picture.size(), vec2(640.0, 360.0));
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        (shown[0].min - whole_picture.min).length() < 0.6
            && (shown[0].max - whole_picture.max).length() < 0.6,
        "{:?} for {whole_picture:?}",
        shown[0]
    );
    assert!(h.query_by_label(BANDS).is_none());
    assert!(h.query_by_label(&area_line(0, &kept)).is_some());
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(Action::Apply(vec![(SourceId("balcony".into()), marked)]))
    );
}

/// A thumbnail two pixels wide and one high whose bytes are all `grey`.
fn thumbnail(grey: u8) -> VideoFrame {
    VideoFrame::new(
        SourceId("stage".into()),
        0,
        std::time::Duration::ZERO,
        2,
        1,
        vec![grey; 8].into(),
    )
    .expect("a frame of its size")
}

#[test]
fn the_picture_drawn_is_the_wide_shot_of_the_camera_shown() {
    use crate::ui::fixtures::subject_shot;
    use ac_engine::ShotStatus;
    let mut snap = snapshot();
    let (stage, side) = (SourceId("stage".into()), SourceId("side".into()));
    assert_eq!(snap.shots.len(), 1, "the fixture's one wide shot");
    let grey = |snap: &EngineSnapshot, id: &SourceId| {
        wide_shot(snap, id)?.thumbnail.as_ref().map(|f| f.data[0])
    };
    assert_eq!(grey(&snap, &stage), None, "no picture yet");
    snap.shots[0].thumbnail = Some(thumbnail(10));
    // A subject shot of the second camera stands before its wide shot.
    let mut close = subject_shot("side/1/close", ShotStatus::Tracking, 0.9);
    close.source = side.clone();
    close.thumbnail = Some(thumbnail(20));
    let mut wide = snap.shots[0].clone();
    wide.source = side.clone();
    wide.thumbnail = Some(thumbnail(30));
    snap.shots.extend([close, wide]);
    assert_eq!(grey(&snap, &stage), Some(10));
    assert_eq!(
        grey(&snap, &side),
        Some(30),
        "its wide shot, not its close one"
    );
    assert!(wide_shot(&snap, &SourceId("balcony".into())).is_none());
    // A camera with shots of subjects only has no picture of its whole.
    snap.shots.pop();
    assert!(wide_shot(&snap, &side).is_none());
}

#[test]
fn one_camera_needs_no_choice_of_camera() {
    let h = stage(&[]);
    let name = h.state().snap.sources[0].name.clone();
    assert!(
        h.query_by_label(&name).is_none(),
        "no tab for the one camera"
    );
    assert!(h.query_by_label(TITLE).is_some() || h.query_by_label("AREAS TO IGNORE").is_some());
}

#[test]
fn a_subject_the_areas_would_take_is_outlined_in_their_colour() {
    // Three subjects beside an area over the left half: one in it, one
    // whose tracker has carried its box out of it while the detector
    // last saw it inside, and one that was never in it.
    let mut snap = snapshot();
    snap.sources[0].ignore = vec![Rect::new(0.0, 0.0, 0.5, 1.0)];
    let inside = subject(1, Rect::new(0.1, 0.1, 0.2, 0.2));
    let carried_out = SubjectView {
        anchor: Rect::new(0.1, 0.5, 0.2, 0.2),
        ..subject(2, Rect::new(0.45, 0.5, 0.2, 0.2))
    };
    let outside = subject(3, Rect::new(0.7, 0.1, 0.2, 0.2));
    snap.subjects = vec![inside.clone(), carried_out.clone(), outside.clone()];
    let h = harness(snap, &on_stage(), Saving::Saved);
    let p = picture(&h);
    let at = |s: &SubjectView| placed(&s.bbox, p);
    let among = |found: &[egui::Rect], want: egui::Rect| {
        let close = |a: egui::Pos2, b: egui::Pos2| (a - b).length() < 0.6;
        found
            .iter()
            .any(|r| close(r.min, want.min) && close(r.max, want.max))
    };
    // The two the engine would give up are drawn in the areas' colour,
    // each where its box is now; the third is not.
    let (taken, left) = (outlines(&h, theme::AMBER), outlines(&h, theme::TEXT_STRONG));
    assert!(among(&taken, at(&inside)), "{taken:?}");
    assert!(among(&taken, at(&carried_out)), "{taken:?}");
    assert!(!among(&taken, at(&outside)), "{taken:?}");
    assert!(among(&left, at(&outside)), "{left:?}");
    assert!(!among(&left, at(&inside)) && !among(&left, at(&carried_out)));
    assert_eq!(taken.len(), 2, "{taken:?}");
    // The line under the picture counts the same two.
    assert!(h.query_by_label_contains("2 subjects here lie").is_some());
}

#[test]
fn the_button_leaves_the_count_out_where_the_row_has_no_room() {
    /// A section `width` points wide whose heading row ends in the
    /// button, over a studio with three areas marked.
    fn row(width: f32) -> Harness<'static, Option<Ask>> {
        let mut snap = snapshot();
        snap.sources[0].ignore = vec![Rect::new(0.0, 0.0, 0.2, 0.2); 3];
        let mut h = Harness::builder()
            .with_size(vec2(width, 200.0))
            .build_ui_state(
                move |ui, asked: &mut Option<Ask>| {
                    theme::section_with(
                        ui,
                        "Subjects",
                        |ui| open_button(ui, &snap, asked),
                        |ui| ui.label("person #1"),
                    );
                },
                None,
            );
        h.run();
        h
    }
    // With room, the count stands between the heading and the button.
    let wide = row(360.0);
    let (heading, count, button) = (
        wide.get_by_label("SUBJECTS").rect(),
        wide.get_by_label(&marked_line(3)).rect(),
        wide.get_by_label(OPEN).rect(),
    );
    assert!(
        heading.right() < count.left() && count.right() < button.left(),
        "{heading:?}, {count:?}, {button:?}"
    );
    // In a row a dozen points too short for the three, the button
    // alone: a count laid over the heading would be read by nobody.
    let between = button.left() - count.right();
    let three = heading.width() + count.width() + between + button.width();
    let margins = 360.0 - (button.right() - heading.left());
    let mut narrow = row(three + margins - 12.0);
    assert!(narrow.query_by_label(&marked_line(3)).is_none());
    let (heading, button) = (
        narrow.get_by_label("SUBJECTS").rect(),
        narrow.get_by_label(OPEN).rect(),
    );
    assert!(heading.right() < button.left(), "{heading:?}, {button:?}");
    // And it is the same button.
    narrow.get_by_label(OPEN).click();
    narrow.run();
    assert_eq!(*narrow.state(), Some(on_stage()));
    // The section under the heading starts where it starts without it.
    let under = |h: &Harness<'_, Option<Ask>>| h.get_by_label("person #1").rect().top();
    let plain = {
        let mut h = Harness::builder()
            .with_size(vec2(360.0, 200.0))
            .build_ui(|ui| {
                theme::section(ui, "Subjects", |ui| ui.label("person #1"));
            });
        h.run();
        h.get_by_label("person #1").rect().top()
    };
    assert_eq!(under(&wide), plain);
    assert_eq!(under(&narrow), plain);
}

#[test]
fn what_the_form_says_is_set_as_plain_sentences() {
    // A sentence broken over two lines of the source keeps one space
    // where it was broken, and none says a thing twice over.
    let inside = IgnoredAreas::new(vec![Rect::FULL]).unwrap();
    let (one, on_air) = (
        subject(1, Rect::new(0.1, 0.1, 0.2, 0.2)),
        SubjectView {
            protected: true,
            ..subject(2, Rect::new(0.1, 0.1, 0.2, 0.2))
        },
    );
    let said = [
        TITLE.to_owned(),
        HELP.to_owned(),
        OPEN.to_owned(),
        OPEN_HOVER.to_owned(),
        IGNORE_ITS_AREA.to_owned(),
        SAVED.to_owned(),
        OWED.to_owned(),
        BANDS.to_owned(),
        NO_PICTURE.to_owned(),
        full_line(),
        unsaved_line("This is the demo studio."),
        marked_line(1),
        marked_line(3),
        picture_name("Stage"),
        remove_name(0),
        area_line(0, &Rect::new(0.625, 0.05, 0.3, 0.123)),
        outcome(&[&one, &on_air], &inside).unwrap(),
    ];
    for text in &said {
        assert!(!text.contains("  "), "{text:?}");
        assert!(!text.contains('\n'), "{text:?}");
        assert_eq!(text.trim(), text, "{text:?}");
    }
    assert_eq!(
        OWED,
        "Areas marked earlier are in use but could not be saved then. Apply saves them too."
    );
    assert_eq!(
        BANDS,
        "The dark bands are parts of this camera's picture that its wide shot leaves out. \
         Subjects are found there too."
    );
}

#[test]
fn the_form_says_whether_apply_saves() {
    let h = stage(&[]);
    assert!(h.query_by_label(SAVED).is_some());
    let why = "This is the demo studio, which stays as it is.";
    let h = harness(snapshot(), &on_stage(), Saving::Unsaved(why.into()));
    assert!(h.query_by_label(SAVED).is_none());
    assert_eq!(
        unsaved_line(why),
        "Apply puts the areas to use at once, but they are not saved: they last until Auto \
         Camera is closed. This is the demo studio, which stays as it is."
    );
    assert!(h.query_by_label(&unsaved_line(why)).is_some());
    assert!(off(&h, APPLY), "and nothing is drawn yet");
}

#[test]
fn areas_an_earlier_apply_could_not_save_can_be_saved_with_nothing_drawn() {
    let mut h = harness(snapshot(), &on_stage(), Saving::Owed);
    assert!(h.query_by_label(OWED).is_some());
    assert!(h.query_by_label(SAVED).is_none());
    assert!(!h.state().form.edited(), "nothing is drawn");
    assert!(!off(&h, APPLY), "yet there is something to apply");
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(h.state().action, Some(Action::Apply(Vec::new())));
    // With something drawn, Apply hands that over as ever.
    let mut h = harness(snapshot(), &on_stage(), Saving::Owed);
    drag(&mut h, (0.25, 0.5), (0.75, 1.0));
    let areas = drawn(&h);
    h.get_by_label(APPLY).click();
    h.run();
    assert_eq!(
        h.state().action,
        Some(Action::Apply(vec![(SourceId("stage".into()), areas)]))
    );
}

/// A form that says all it can say: two cameras to choose from, the one
/// shown 4 by 3 under the 16 by 9 program (bands to explain) with a
/// picture, eight areas (the most, and the line that says so), a subject
/// to give up and one on air, and the longest reason for not saving.
fn crowded() -> Harness<'static, Form> {
    let (snap, why) = crowd();
    let h = harness(snap, &on_stage(), Saving::Unsaved(why.into()));
    for label in [BANDS, &full_line(), &unsaved_line(why), "Side"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    assert!(h.query_by_label_contains("given up").is_some());
    assert!(h.query_by_label_contains("on air or pinned").is_some());
    h
}

/// The studio of [`crowded`] and its reason for not saving.
fn crowd() -> (EngineSnapshot, &'static str) {
    let mut snap = snapshot();
    (snap.sources[0].width, snap.sources[0].height) = (640, 480);
    snap.sources[0].ignore = (0..8)
        .map(|i| Rect::new(0.1 * f64::from(i), 0.0, 0.1, 0.5))
        .collect();
    let mut side = snap.sources[0].clone();
    side.id = SourceId("side".into());
    side.name = "Side".into();
    snap.sources.push(side);
    snap.shots[0].crop = Rect::new(0.0, 0.125, 1.0, 0.75);
    snap.shots[0].thumbnail = Some(thumbnail(10));
    snap.subjects = vec![
        subject(1, Rect::new(0.02, 0.1, 0.06, 0.2)),
        SubjectView {
            protected: true,
            ..subject(2, Rect::new(0.12, 0.1, 0.06, 0.2))
        },
    ];
    let why = "The show that is open brings its own cameras, and areas are saved with the \
               cameras of the studio file.";
    (snap, why)
}

/// The height of the form as last drawn: from the top of its title to
/// the bottom of its buttons.
fn height(h: &Harness<'_, Form>) -> f32 {
    let title = h.get_by_label_contains("AREAS TO IGNORE").rect();
    h.get_by_label(APPLY).rect().bottom() - title.top()
}

#[test]
fn the_form_is_no_taller_than_the_window_allows() {
    // The app's smallest window is 600 points high.
    for window in [600.0_f32, 640.0, 700.0, 760.0, 900.0, 1100.0] {
        let mut h = crowded();
        h.set_size(vec2(720.0, window));
        h.run();
        let (form, picture) = (height(&h), picture(&h).height());
        assert!(form <= window - FRAME + 0.5, "{window}: {form}");
        assert!(picture >= SHORTEST - 0.5, "{window}: {picture}");
    }
    // The very first frame fits too, before anything was measured: it
    // is laid out for more than a form can need around its picture.
    let (snap, why) = crowd();
    let first = first_height(&snap, &on_stage(), Saving::Unsaved(why.into()), 600.0);
    assert!(first <= 600.0 - FRAME + 0.5, "the first frame: {first}");
    assert!(
        first > SHORTEST + LIST_LEAST,
        "a form was laid out: {first}"
    );
    // The plainest form in the smallest window has a picture to aim at.
    let mut h = stage(&[]);
    h.set_size(vec2(720.0, 600.0));
    h.run();
    assert!(height(&h) <= 600.0 - FRAME + 0.5);
    assert!(picture(&h).height() > 340.0, "{:?}", picture(&h));
    // And in a window with room, everything is at its full size: the
    // picture, and all eight rows without a scroll.
    let mut h = crowded();
    h.set_size(vec2(720.0, 1100.0));
    h.run();
    let size = picture(&h).size();
    assert!(
        (size.x - 533.3).abs() < 0.6 && (size.y - 400.0).abs() < 0.6,
        "{size:?}"
    );
    let (first, last, apply) = (
        h.get_by_label(&remove_name(0)).rect(),
        h.get_by_label(&remove_name(7)).rect(),
        h.get_by_label(APPLY).rect(),
    );
    assert!(last.bottom() < apply.top(), "{last:?} above {apply:?}");
    assert!(
        last.top() - first.top() > 100.0,
        "eight rows under each other: {first:?} to {last:?}"
    );
    // So it is in a window with just the room for all of that: the
    // rows take their height from the window once, not twice, and the
    // picture gives nothing while they fit.
    let full = height(&h);
    let mut h = crowded();
    h.set_size(vec2(720.0, full + FRAME + 12.0));
    h.run();
    let (high, last, apply) = (
        picture(&h).height(),
        h.get_by_label(&remove_name(7)).rect(),
        h.get_by_label(APPLY).rect(),
    );
    assert!((high - TALLEST).abs() < 0.6, "{high}");
    assert!((height(&h) - full).abs() < 0.6, "{} for {full}", height(&h));
    assert!(last.bottom() < apply.top(), "{last:?} above {apply:?}");
    // In the smallest window the rows scroll in the room of a few: the
    // line under the list stands where the third row would end, and the
    // last row is laid out far below it, out of sight.
    let mut h = crowded();
    h.set_size(vec2(720.0, 600.0));
    h.run();
    let (first, last, under) = (
        h.get_by_label(&remove_name(0)).rect(),
        h.get_by_label(&remove_name(7)).rect(),
        h.get_by_label(&full_line()).rect(),
    );
    assert!(
        under.top() - first.top() < LIST_LEAST + 12.0,
        "{first:?} {under:?}"
    );
    assert!(last.top() > under.bottom(), "{last:?} {under:?}");
}

/// A small generator of numbers in `0.0..1.0`, the same on every run.
struct Numbers(u64);

impl Numbers {
    /// The next number.
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn whatever_is_dragged_the_list_is_one_the_engine_takes() {
    let mut numbers = Numbers(3);
    let mut marked = 0;
    for case in 0..2000 {
        // Places on the picture and well outside it.
        let mut place = || (numbers.next() * 1.6 - 0.3, numbers.next() * 1.6 - 0.3);
        let (a, b) = (place(), place());
        let Some(area) = dragged(a, b) else {
            continue;
        };
        marked += 1;
        assert!(
            IgnoredAreas::new(vec![area]).is_ok(),
            "case {case}: {area:?}"
        );
        assert!(area.x >= 0.0 && area.y >= 0.0, "case {case}: {area:?}");
        assert!(
            area.right() <= 1.0 + 1e-9 && area.bottom() <= 1.0 + 1e-9,
            "{area:?}"
        );
        assert!(
            area.w >= SMALLEST && area.h >= SMALLEST,
            "case {case}: {area:?}"
        );
        // What was dragged over is what is marked, to a thousandth.
        let cut = |v: f64| v.clamp(0.0, 1.0);
        let wanted = Rect::new(
            cut(a.0.min(b.0)),
            cut(a.1.min(b.1)),
            cut(a.0.max(b.0)) - cut(a.0.min(b.0)),
            cut(a.1.max(b.1)) - cut(a.1.min(b.1)),
        );
        assert!(
            near(&area, &wanted, 0.0011),
            "case {case}: {area:?} for {wanted:?}"
        );
        // And an area around any such box is one too.
        if let Some(grown) = around(&area) {
            assert!(
                IgnoredAreas::new(vec![grown]).is_ok(),
                "case {case}: {grown:?}"
            );
            let covered = IgnoredAreas::new(vec![grown]).unwrap().covered(&area);
            assert!(covered > 0.999_999, "case {case}: {covered}");
        }
    }
    assert!(marked > 500, "{marked} of the cases marked an area");
}
