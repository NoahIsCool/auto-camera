//! The look's own claims: that text reads on every surface it can stand
//! on, that the fonts and the type scale are installed once, and that the
//! layout helpers keep what they promise to the fraction of a point (a
//! line's height, a flowing row that stays within its room).

use super::*;

/// Every surface text can sit on.
const SURFACES: [Color32; 6] = [
    BACKGROUND,
    PANEL,
    SURFACE,
    SURFACE_HOVER,
    SURFACE_ACTIVE,
    WELL,
];

#[test]
fn contrast_follows_wcag() {
    assert!((contrast(Color32::WHITE, Color32::BLACK) - 21.0).abs() < 0.01);
    assert!((contrast(TEXT, TEXT) - 1.0).abs() < 1e-6);
    assert_eq!(contrast(TEXT, PANEL), contrast(PANEL, TEXT), "symmetric");
}

#[test]
fn text_reads_on_every_surface() {
    for surface in SURFACES {
        assert!(contrast(TEXT, surface) >= 7.0, "{surface:?}");
        assert!(contrast(TEXT_STRONG, surface) >= 7.0, "{surface:?}");
        assert!(contrast(TEXT_WEAK, surface) >= 4.5, "{surface:?}");
        // Warnings and alarms are text too.
        assert!(contrast(AMBER, surface) >= 4.5, "{surface:?}");
        assert!(contrast(RED_TEXT, surface) >= 4.5, "{surface:?}");
    }
}

#[test]
fn text_reads_on_every_signal_colour() {
    for fill in [PROGRAM_RED, PREVIEW_GREEN, AMBER, ACCENT] {
        let ratio = contrast(text_on(fill), fill);
        assert!(ratio >= 4.5, "{fill:?}: {ratio}");
    }
    assert_eq!(text_on(PREVIEW_GREEN), ON_LIGHT);
    assert_eq!(text_on(PROGRAM_RED), ON_DARK);
}

#[test]
fn the_tallies_stand_out_from_the_background() {
    // Tally borders are thin lines: WCAG's 3:1 for graphics.
    for tally in [PROGRAM_RED, PREVIEW_GREEN, AMBER] {
        assert!(contrast(tally, BACKGROUND) >= 3.0, "{tally:?}");
    }
}

#[test]
fn inter_is_the_face_and_falls_back_to_egui_fonts() {
    let fonts = fonts();
    let body = &fonts.families[&FontFamily::Proportional];
    assert_eq!(body[0], "inter");
    assert!(body.len() > 1, "egui's fonts cover what Inter lacks");
    let semibold = &fonts.families[&FontFamily::Name(SEMIBOLD.into())];
    assert_eq!(semibold[0], "inter-semibold");
    assert_eq!(&semibold[1..], &body[1..]);
}

#[test]
fn ensure_installs_the_look_once_and_semibold_waits_for_it() {
    let ctx = egui::Context::default();
    let mut live = Vec::new();
    for _ in 0..3 {
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            live.push(ensure(ui.ctx()));
            // Never panics, whether the face is live yet or not.
            ui.label(semibold(ui, "AUTO", KEY));
        });
    }
    assert_eq!(live, [false, true, true]);
    assert_eq!(ctx.theme(), Theme::Dark);
}

#[test]
fn a_line_is_as_high_as_a_label_lays_it_out() {
    for scale in [1.0, 1.5, 2.0] {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        apply(&ctx);
        let mut off = 0;
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            for style in [TextStyle::Small, TextStyle::Body] {
                let said = ui.label(RichText::new("Hq").text_style(style.clone()));
                assert_eq!(line_height(ui, &style), said.rect.height(), "{style:?}");
                off += usize::from(ui.text_style_height(&style) != said.rect.height());
            }
        });
        // The font's own height is not that, or this test would not
        // tell the two apart.
        assert!(off > 0, "at {scale}");
    }
}

/// A way to lay a row out: it draws, in the `Ui` given, a row with the
/// pieces that the closure adds.
type Row = fn(&mut egui::Ui, &mut dyn FnMut(&mut egui::Ui));

/// The most that a row of three labels is drawn past its room, in
/// points, over rooms from 150 to 400 points wide in steps of a 16th:
/// with `row` as the row, in the app's look.
fn most_past_the_room(row: Row) -> f32 {
    let ctx = egui::Context::default();
    apply(&ctx);
    let mut worst = f32::NEG_INFINITY;
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        let origin = ui.max_rect().min;
        for step in 0..=4000_u16 {
            let width = 150.0 + f32::from(step) / 16.0;
            let room = egui::Rect::from_min_size(origin, egui::vec2(width, 400.0));
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(step).max_rect(room));
            row(&mut child, &mut |ui| {
                ui.label(RichText::new("Speaker").strong());
                ui.label("the second guitarist from the left, who steps forward");
                ui.label(RichText::new("Balcony left: 3 matches · best 0.80").size(SMALL));
            });
            worst = worst.max(child.min_rect().right() - room.right());
        }
    });
    worst
}

#[test]
fn a_flowing_row_is_never_drawn_past_its_room() {
    let kept = most_past_the_room(|ui, add| flowing(ui, |ui| add(ui)));
    assert!(kept <= 0.0, "{kept}");
    // egui's own wrapping row is, by less than the reserve: or this
    // test would not tell the two apart, and the reserve were not
    // enough.
    let plain = most_past_the_room(|ui, add| {
        ui.horizontal_wrapped(|ui| add(ui));
    });
    assert!(plain > 0.25 && plain < FLOW_RESERVE / 2.0, "{plain}");
    // Nor is it three times that: the room that a row keeps free is
    // room that its text does not get.
    assert!(FLOW_RESERVE < 3.0 * plain, "{plain}");
    // The reserve is all that the row gives up.
    assert!(kept > -FLOW_RESERVE - 0.01, "{kept}");
}

#[test]
fn what_stands_in_a_flowing_row_is_on_the_middle_of_its_line() {
    let ctx = egui::Context::default();
    apply(&ctx);
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        let (said, button) = flowing(ui, |ui| {
            let said = ui.label("Preview held: Speaker 1 Medium").rect;
            (said, ui.small_button("Release").rect)
        });
        // A piece that is lower than the line, here a small button
        // after a label, has as much of the line over it as under.
        let line = ui.spacing().interact_size.y;
        assert!(button.height() < line - 4.0, "{button:?}");
        assert!(
            (button.center().y - said.center().y).abs() <= 0.5,
            "{button:?} {said:?}"
        );
    });
}

#[test]
fn apply_pins_the_dark_theme_and_the_type_scale() {
    let ctx = egui::Context::default();
    ctx.set_theme(Theme::Light);
    apply(&ctx);
    assert_eq!(ctx.theme(), Theme::Dark);
    let style = ctx.style_of(Theme::Dark);
    assert_eq!(style.text_styles[&TextStyle::Body].size, BODY);
    assert_eq!(style.visuals.panel_fill, PANEL);
    assert_eq!(style.visuals.selection.bg_fill, ACCENT);
    assert!(style.visuals.dark_mode);
    // The fonts load: a frame lays text out in them.
    let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
        ui.label(semibold(ui, "CUT", KEY));
        ui.label(caps(ui, "Director"));
    });
}
