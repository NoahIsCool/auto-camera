//! The multiview's own tests: what a tile says of itself, what a click
//! on it asks for, and where its badge stands.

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
    assert!(click_commands(&s, Click::Nothing).is_empty());
    assert_eq!(
        click_commands(&s, Click::Stage),
        [EngineCommand::SetPreview { shot: s.clone() }]
    );
    assert_eq!(
        click_commands(&s, Click::Cut),
        [EngineCommand::CutTo { shot: s.clone() }]
    );
}

#[test]
fn tile_names_say_what_the_picture_shows() {
    let mut shot =
        crate::ui::fixtures::subject_shot("stage/1/medium", ac_engine::ShotStatus::Tracking, 0.81);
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
        let places = &mut Places::default();
        commands = show(ui, &snap, &mut textures, 16.0 / 9.0, &mut None, places);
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
        let places = &mut Places::default();
        show(ui, &snap, &mut textures, 16.0 / 9.0, &mut None, places);
    });
    let texts = painted_texts(&out);
    // Tiles scrolled out of view are clipped away entirely, and the
    // window's bottom edge may cut the last visible row: only badges
    // above that edge count.
    let badges: Vec<&(String, Rect, Rect)> = texts
        .iter()
        .filter(|(t, rect, clip)| t == LIMITED_BADGE && clip.is_positive() && rect.max.y <= 900.0)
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
