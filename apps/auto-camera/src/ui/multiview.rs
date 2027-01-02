//! The multiview: every shot as a tile with tally, status and quality.
//!
//! Tiles follow broadcast multiview conventions: a **red** border marks a
//! shot visible on program (both shots during a mix), **green** the shot
//! staged on preview, and an unavailable shot is dimmed with "no signal".
//! The caption under the picture is one line: the tile's shortcut number
//! (1–9) on a key lit in the tally colour, the shot name, and its tracking
//! status on the right, with the shot's quality (how much of its subject
//! the picture shows, 0 while the tracker is unsure of the subject) as a
//! hairline across its top (green, amber, red). A shot that its preset's
//! zoom ceiling
//! keeps looser than its size carries an amber-outlined [`LIMITED_BADGE`]
//! (amber text on a dark scrim, so it informs without outshining the
//! picture) in the top
//! right corner of its picture, never in the caption: a caption is clipped
//! to its tile, and on a narrow tile a long name would push a trailing
//! "(limited)" out of sight. The badge's width does not depend on the name
//! and fits the narrowest tile ([`MIN_TILE_WIDTH`]). The hover text says why
//! the shot is limited and, when it looks the same as another of its
//! subject's shots, which one.
//!
//! Interaction: a click stages the shot on preview; a double click cuts it
//! to program at once ("Cut now", [`EngineCommand::CutTo`]). During a
//! transition a click stages the shot for its end, and a double click still
//! cuts it to program at once, ending the transition in the same command,
//! so the transition's incoming shot never shows alone in between. The one
//! exception is a transition the T-bar holds: the switcher refuses Cut now
//! then, as it refuses Cut
//! ([`SwitchError::TBarHeld`](ac_switcher::SwitchError::TBarHeld)), and
//! the window shows the refusal as a notice, so the double click only
//! stages the shot (its first click) for the end of the transition, which
//! the lever finishes or abandons. The right-click menu of a subject shot pins, hides or re-acquires its
//! subject, or opens the form that marks areas to ignore with one drawn
//! around that subject; a wide shot's menu opens that form on its camera
//! ([`super::areas`]). Clicks become [`EngineCommand`]s that the caller
//! sends, and a wish for that form an [`Ask`] it passes on; this module
//! never talks to the engine itself.
//!
//! A tile is painted, not built from widgets, so it tells the
//! accessibility tree (AccessKit) what it is itself: a button named by
//! [`tile_name`] with everything its picture shows in words (number, name,
//! the LIMITED badge, tally, status). Screen readers read that name, and
//! the window tests find tiles by it.

use ac_core::ShotId;
use ac_director::CandidateKind;
use ac_engine::{EngineCommand, EngineSnapshot, ShotView, SubjectView, Tally};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Painter, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};

use super::areas::{self, Ask};
use super::keys::tile_label;
#[cfg(doc)]
use super::layout::MIN_TILE_WIDTH;
use super::layout::{CAPTION, grid};
use super::text::{LIMITED_BADGE, shot_hover, shot_status, shot_title};
use super::textures::Textures;
use super::theme;

/// Program tally colour.
pub const PROGRAM_RED: Color32 = theme::PROGRAM_RED;
/// Preview tally colour.
pub const PREVIEW_GREEN: Color32 = theme::PREVIEW_GREEN;
/// Border of a tile with no tally.
const IDLE_BORDER: Color32 = theme::BORDER;
/// Width of a tally border.
const TALLY_WIDTH: f32 = 3.0;
/// Colour of the zoom-limit badge.
const BADGE_AMBER: Color32 = theme::AMBER;
/// Font size of the zoom-limit badge, in points.
const BADGE_FONT: f32 = 10.0;
/// Padding around the badge's text, in points.
const BADGE_PAD: f32 = 3.0;
/// Gap between the badge and the picture's edges, in points.
const BADGE_MARGIN: f32 = 4.0;

/// Where a badge whose text is `text_size` sits on `picture`: its top
/// right corner, inset by the margin.
pub fn badge_rect(picture: Rect, text_size: Vec2) -> Rect {
    let size = text_size + Vec2::splat(2.0 * BADGE_PAD);
    let min = pos2(
        picture.right() - BADGE_MARGIN - size.x,
        picture.top() + BADGE_MARGIN,
    );
    Rect::from_min_size(min, size)
}

/// Paints the zoom-limit badge on `picture`.
fn draw_badge(ui: &Ui, painter: &Painter, picture: Rect) {
    let galley = painter.layout_no_wrap(
        LIMITED_BADGE.into(),
        theme::semibold_font(ui, BADGE_FONT),
        BADGE_AMBER,
    );
    let rect = badge_rect(picture, galley.size());
    // Amber text on a dark scrim: it tells without outshining the picture.
    painter.rect_filled(rect, CornerRadius::same(2), theme::SCRIM);
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.0, BADGE_AMBER),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + Vec2::splat(BADGE_PAD), galley, BADGE_AMBER);
}

/// The tally colour of a tile, program taking precedence.
pub fn tally_color(tally: Tally) -> Option<Color32> {
    if tally.program {
        Some(PROGRAM_RED)
    } else if tally.preview {
        Some(PREVIEW_GREEN)
    } else {
        None
    }
}

/// Commands for a click (`clicked`) or double click on the tile of `shot`.
///
/// egui reports the first click of a double click as a click too, so a
/// double click arrives as a preview on one frame and a cut on the next.
/// The cut names its shot, so it is correct even if the first click was
/// missed, and it is one command: the engine may tick between two commands
/// of one frame.
pub fn click_commands(shot: &ShotId, clicked: bool, double_clicked: bool) -> Vec<EngineCommand> {
    if double_clicked {
        vec![EngineCommand::CutTo { shot: shot.clone() }]
    } else if clicked {
        vec![EngineCommand::SetPreview { shot: shot.clone() }]
    } else {
        Vec::new()
    }
}

/// The accessible name of the tile of `shot` at `index`: its shortcut
/// number, its title (with "(limited)" where the picture has the badge),
/// its tally and its status, as in "2 Speaker 1 Medium · on preview ·
/// tracking · 81%".
pub fn tile_name(index: usize, shot: &ShotView) -> String {
    let title = shot_title(shot);
    let mut parts = vec![match tile_label(index) {
        Some(n) => format!("{n} {title}"),
        None => title,
    }];
    if shot.tally.program {
        parts.push("on program".into());
    }
    if shot.tally.preview {
        parts.push("on preview".into());
    }
    parts.push(shot_status(shot));
    parts.join(" · ")
}

/// The subject a shot frames, if it is a subject shot.
fn subject_of<'a>(snap: &'a EngineSnapshot, shot: &ShotView) -> Option<&'a SubjectView> {
    let id = shot.subject?;
    snap.subjects
        .iter()
        .find(|s| s.source == shot.source && s.id == id)
}

/// Draws the multiview filling the space left in `ui`; returns the commands
/// the operator's clicks asked for, and notes in `asked` a menu's wish
/// for the form that marks areas to ignore.
pub fn show(
    ui: &mut Ui,
    snap: &EngineSnapshot,
    textures: &mut Textures,
    aspect: f32,
    asked: &mut Option<Ask>,
) -> Vec<EngineCommand> {
    let mut commands = Vec::new();
    if snap.shots.is_empty() {
        ui.label("No shots yet: waiting for sources.");
        return commands;
    }
    let scrollbar = ui.spacing().scroll.bar_width + 4.0;
    let area = ui.available_size() - vec2(scrollbar, 2.0 * TALLY_WIDTH);
    let g = grid(snap.shots.len(), area, aspect);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Room for the tally borders, drawn outside the tiles, so the
            // scroll area does not clip them.
            ui.add_space(TALLY_WIDTH);
            let (rect, _) = ui.allocate_exact_size(g.size(), Sense::hover());
            for (i, shot) in snap.shots.iter().enumerate() {
                let tile = g.tile_rect(rect.min, i);
                let picture = g.picture_rect(tile);
                let response =
                    ui.interact(tile, ui.id().with(("tile", &shot.id.0)), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tile_name(i, shot))
                });
                draw_tile(ui, shot, i, tile, picture, textures, response.hovered());
                commands.extend(click_commands(
                    &shot.id,
                    response.clicked(),
                    response.double_clicked(),
                ));
                response.context_menu(|ui| match shot.kind {
                    CandidateKind::Subject => subject_menu(ui, snap, shot, &mut commands, asked),
                    CandidateKind::Wide => wide_menu(ui, shot, asked),
                });
                response.on_hover_text(shot_hover(snap, shot));
            }
        });
    commands
}

/// Paints one tile: the picture, and under it a one-line caption with the
/// shortcut number in a key of the tally colour, the name, and the status
/// on the right; a hairline between them shows the shot's quality, how
/// much of its subject the picture shows.
fn draw_tile(
    ui: &Ui,
    shot: &ShotView,
    index: usize,
    tile: Rect,
    picture: Rect,
    textures: &mut Textures,
    hovered: bool,
) {
    let painter = ui.painter_at(tile.expand(TALLY_WIDTH));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    match textures.show(
        ui.ctx(),
        &format!("tile/{}", shot.id.0),
        shot.thumbnail.as_ref(),
    ) {
        Some((id, _)) => {
            painter.image(id, picture, uv, Color32::WHITE);
        }
        None => {
            painter.rect_filled(picture, CornerRadius::ZERO, theme::WELL);
        }
    }
    if shot.limited_by_zoom {
        draw_badge(ui, &painter, picture);
    }
    if !shot.available {
        painter.rect_filled(picture, CornerRadius::ZERO, theme::SCRIM);
        painter.text(
            picture.center(),
            Align2::CENTER_CENTER,
            "NO SIGNAL",
            theme::semibold_font(ui, theme::SMALL),
            theme::TEXT_WEAK,
        );
    }
    let caption = Rect::from_min_size(picture.left_bottom(), vec2(picture.width(), CAPTION));
    painter.rect_filled(caption, CornerRadius::ZERO, theme::SURFACE);
    // Quality (how much of its subject the shot shows): a hairline across
    // the top of the caption.
    let q = shot.quality.clamp(0.0, 1.0);
    let color = if q >= 0.6 {
        PREVIEW_GREEN
    } else if q >= 0.3 {
        theme::AMBER
    } else {
        PROGRAM_RED
    };
    let line = Rect::from_min_size(caption.min, vec2(caption.width() * q, 2.0));
    painter.rect_filled(line, CornerRadius::ZERO, color);
    let tally = tally_color(shot.tally);
    let mut x = caption.left() + 6.0;
    if let Some(n) = tile_label(index) {
        let key = Rect::from_min_size(pos2(x, caption.center().y - 9.0), vec2(18.0, 18.0));
        let fill = tally.unwrap_or(theme::SURFACE_ACTIVE);
        painter.rect_filled(key, CornerRadius::same(3), fill);
        painter.text(
            key.center(),
            Align2::CENTER_CENTER,
            n,
            theme::semibold_font(ui, theme::SMALL),
            theme::text_on(fill),
        );
        x = key.right() + 7.0;
    }
    let status = painter.layout_no_wrap(
        shot_status(shot),
        FontId::proportional(theme::SMALL),
        theme::TEXT_WEAK,
    );
    let status_x = caption.right() - 6.0 - status.size().x;
    // The name gets what the status leaves, and is clipped to it.
    let name_clip = Rect::from_x_y_ranges(x..=(status_x - 6.0).max(x), caption.y_range());
    ui.painter()
        .with_clip_rect(name_clip.intersect(painter.clip_rect()))
        .text(
            pos2(x, caption.center().y),
            Align2::LEFT_CENTER,
            &shot.name,
            theme::semibold_font(ui, 12.5),
            theme::TEXT_STRONG,
        );
    if status_x > x + 40.0 {
        painter.galley(
            pos2(status_x, caption.center().y - status.size().y / 2.0),
            status,
            theme::TEXT_WEAK,
        );
    }
    let (width, border) = match tally {
        Some(c) => (TALLY_WIDTH, c),
        None if hovered => (1.5, Color32::from_rgb(120, 130, 146)),
        None => (1.0, IDLE_BORDER),
    };
    painter.rect_stroke(
        tile,
        CornerRadius::same(3),
        Stroke::new(width, border),
        StrokeKind::Outside,
    );
}

/// The right-click menu of a wide shot: the form that marks areas to
/// ignore, on the shot's camera.
fn wide_menu(ui: &mut Ui, shot: &ShotView, asked: &mut Option<Ask>) {
    if ui.button(areas::OPEN).clicked() {
        *asked = Some(Ask {
            source: shot.source.clone(),
            around: None,
        });
        ui.close();
    }
}

/// The right-click menu of a subject shot.
fn subject_menu(
    ui: &mut Ui,
    snap: &EngineSnapshot,
    shot: &ShotView,
    commands: &mut Vec<EngineCommand>,
    asked: &mut Option<Ask>,
) {
    let Some(subject) = subject_of(snap, shot) else {
        ui.label("subject gone");
        return;
    };
    ui.label(format!("Subject {} ({})", subject.id.0, subject.query.0));
    let pin = if subject.pinned {
        "Unpin"
    } else {
        "Pin (never retire)"
    };
    if ui.button(pin).clicked() {
        commands.push(EngineCommand::Pin {
            source: subject.source.clone(),
            subject: subject.id,
            pinned: !subject.pinned,
        });
        ui.close();
    }
    if ui.button("Hide its shots").clicked() {
        commands.push(EngineCommand::Hide {
            source: subject.source.clone(),
            subject: subject.id,
            hidden: true,
        });
        ui.close();
    }
    if ui
        .button("Re-acquire at last box")
        .on_hover_text("Restart the tracker on the subject's last known box")
        .clicked()
    {
        commands.push(EngineCommand::Reacquire {
            source: subject.source.clone(),
            subject: subject.id,
            bbox: subject.bbox,
        });
        ui.close();
    }
    if ui
        .button(areas::IGNORE_ITS_AREA)
        .on_hover_text("Mark the part of the picture it is in as an area to ignore")
        .clicked()
    {
        *asked = Some(Ask {
            source: subject.source.clone(),
            around: Some(subject.bbox),
        });
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fixtures::snapshot;
    use crate::ui::layout::MIN_TILE_WIDTH;

    #[test]
    fn program_tally_wins_over_preview() {
        let both = Tally {
            program: true,
            preview: true,
        };
        assert_eq!(tally_color(both), Some(PROGRAM_RED));
        let pvw = Tally {
            program: false,
            preview: true,
        };
        assert_eq!(tally_color(pvw), Some(PREVIEW_GREEN));
        assert_eq!(tally_color(Tally::default()), None);
    }

    #[test]
    fn clicks_preview_and_double_clicks_cut() {
        let s = ShotId("cam/wide".into());
        assert!(click_commands(&s, false, false).is_empty());
        assert_eq!(
            click_commands(&s, true, false),
            [EngineCommand::SetPreview { shot: s.clone() }]
        );
        assert_eq!(
            click_commands(&s, true, true),
            [EngineCommand::CutTo { shot: s.clone() }]
        );
        assert_eq!(
            click_commands(&s, false, true),
            [EngineCommand::CutTo { shot: s.clone() }],
            "the first click was missed"
        );
    }

    #[test]
    fn tile_names_say_what_the_picture_shows() {
        let mut shot = crate::ui::fixtures::subject_shot(
            "stage/1/medium",
            ac_engine::ShotStatus::Tracking,
            0.81,
        );
        assert_eq!(
            tile_name(1, &shot),
            "2 Person stage/1/medium · tracking · 81%"
        );
        shot.limited_by_zoom = true;
        shot.tally = Tally {
            program: true,
            preview: true,
        };
        assert_eq!(
            tile_name(8, &shot),
            "9 Person stage/1/medium (limited) · on program · on preview · tracking · 81%"
        );
        shot.tally.program = false;
        shot.status = ac_engine::ShotStatus::Unavailable;
        assert_eq!(
            tile_name(9, &shot),
            "Person stage/1/medium (limited) · on preview · no signal",
            "no shortcut past the ninth tile"
        );
    }

    #[test]
    fn wides_have_no_subject() {
        let snap = snapshot();
        assert!(subject_of(&snap, &snap.shots[0]).is_none());
    }

    #[test]
    fn the_multiview_renders_headless() {
        // A full egui frame without a window: layout, painting and the
        // texture upload path all run.
        let ctx = egui::Context::default();
        let mut snap = snapshot();
        snap.shots[0].thumbnail = Some(
            ac_media::VideoFrame::new(
                snap.sources[0].id.clone(),
                0,
                std::time::Duration::ZERO,
                4,
                2,
                vec![0; 32].into(),
            )
            .unwrap(),
        );
        let mut textures = Textures::default();
        let mut commands = Vec::new();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            commands = show(ui, &snap, &mut textures, 16.0 / 9.0, &mut None);
        });
        assert!(commands.is_empty());
        assert_eq!(textures.len(), 1);
    }

    /// Every text the frame painted, with its on-screen rectangle and the
    /// clip rectangle it was painted under.
    fn painted_texts(out: &egui::FullOutput) -> Vec<(String, Rect, Rect)> {
        out.shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some((
                    t.galley.text().to_string(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                    c.clip_rect,
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_limited_badge_is_whole_on_the_narrowest_tile() {
        // Many shots with long names in a narrow window: tiles at their
        // minimum width, captions clipped, the badge whole.
        let mut snap = snapshot();
        for i in 0..12 {
            let mut s = crate::ui::fixtures::subject_shot(
                &format!("stage/{i}/medium_close"),
                ac_engine::ShotStatus::Tracking,
                0.9,
            );
            s.name = format!("Speaker {i} Medium close with a long name");
            s.limited_by_zoom = true;
            snap.shots.push(s);
        }
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 900.0))),
            ..Default::default()
        };
        let mut textures = Textures::default();
        let out = ctx.run_ui(input, |ui| {
            show(ui, &snap, &mut textures, 16.0 / 9.0, &mut None);
        });
        let texts = painted_texts(&out);
        // Tiles scrolled out of view are clipped away entirely, and the
        // window's bottom edge may cut the last visible row: only badges
        // above that edge count.
        let badges: Vec<&(String, Rect, Rect)> = texts
            .iter()
            .filter(|(t, rect, clip)| {
                t == LIMITED_BADGE && clip.is_positive() && rect.max.y <= 900.0
            })
            .collect();
        assert!(!badges.is_empty());
        for (_, rect, clip) in &badges {
            assert!(clip.contains_rect(*rect), "{rect:?} clipped by {clip:?}");
        }
        assert!(
            texts.iter().all(|(t, _, _)| !t.contains("(limited)")),
            "the caption carries no mark that could be clipped"
        );
        // Whatever the name, the badge takes the same room, well inside the
        // narrowest tile.
        let size = badges[0].1.size() + Vec2::splat(2.0 * BADGE_PAD);
        let picture = Rect::from_min_size(pos2(0.0, 0.0), vec2(MIN_TILE_WIDTH, 68.0));
        let badge = badge_rect(picture, badges[0].1.size());
        assert!(picture.contains_rect(badge), "{badge:?}");
        assert!(
            size.x + 2.0 * BADGE_MARGIN <= MIN_TILE_WIDTH / 2.0,
            "{size:?}"
        );
    }
}
