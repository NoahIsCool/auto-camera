//! Snapshots for UI tests, built by a real engine core so they stay in step
//! with the engine's types.

use std::path::PathBuf;
use std::time::Duration;

use ac_core::{Rect, ShotId, SourceId, SubjectId};
use ac_director::CandidateKind;
use ac_engine::{
    EngineCore, EngineSnapshot, OutputView, QuerySettings, ShotStatus, ShotView, StudioConfig,
    Tally, TimingView,
};
use ac_media::SourceInfo;
use ac_output::{EncoderChoice, EncoderStats, Progress};
use ac_sources::SourceConfig;
use eframe::egui;
use egui_kittest::Harness;

use super::theme;

/// A one-source studio ("stage", synthetic) with one query ("speaker upper
/// body", framed by its shot words).
pub fn config() -> StudioConfig {
    let mut config = StudioConfig::with_source(
        "stage",
        SourceConfig::Synthetic {
            width: 320,
            height: 180,
            fps: 30.0,
            subjects: 1,
        },
    );
    config
        .queries
        .push(QuerySettings::new("Speaker", "speaker upper body"));
    config
}

/// A snapshot of a fresh [`config`] studio: the wide shot, nothing on air.
pub fn snapshot() -> EngineSnapshot {
    fresh(false)
}

/// [`snapshot`] with eight subject shots after the wide: nine tiles, one
/// for each number key.
pub fn nine_tiles() -> EngineSnapshot {
    let mut snap = snapshot();
    for i in 1..=8 {
        snap.shots.push(subject_shot(
            &format!("stage/{i}/medium"),
            ShotStatus::Tracking,
            0.9,
        ));
    }
    snap
}

/// [`snapshot`] of a studio whose source has a detector, still preparing.
pub fn preparing_snapshot() -> EngineSnapshot {
    fresh(true)
}

/// A fresh one-source studio's snapshot, with a detector when `detector`.
fn fresh(detector: bool) -> EngineSnapshot {
    let config = config();
    let info = SourceInfo {
        id: SourceId("stage".into()),
        width: 320,
        height: 180,
        fps: 30.0,
        audio: None,
    };
    let core = EngineCore::new(&config, vec![info], &[detector]).expect("core");
    core.snapshot(OutputView::default(), TimingView::default(), true)
}

/// A subject shot view with the given status and quality.
pub fn subject_shot(id: &str, status: ShotStatus, quality: f32) -> ShotView {
    ShotView {
        id: ShotId(id.into()),
        name: format!("Person {id}"),
        source: SourceId("stage".into()),
        kind: CandidateKind::Subject,
        subject: Some(SubjectId(1)),
        preset: Some("medium".into()),
        crop: Rect::new(0.25, 0.25, 0.5, 0.5),
        quality,
        settled: 1.0,
        limited_by_zoom: false,
        same_picture_as: None,
        status,
        available: status != ShotStatus::Unavailable,
        tally: Tally::default(),
        thumbnail: None,
    }
}

/// Encoder statistics of a healthy recording.
pub fn encoder_stats() -> EncoderStats {
    EncoderStats {
        encoder: EncoderChoice::Libx264,
        frames_in: 300,
        frames_dropped: 2,
        frames_repeated: 2,
        frames_written: 300,
        audio_samples_in: 0,
        audio_samples_dropped: 0,
        audio_silence_samples: 0,
        audio_samples_written: 0,
        audio_connected: false,
        ffmpeg_alive: true,
        exit_code: None,
        last_error: None,
        error_burst: Vec::new(),
        recording_end: None,
        errors_final: false,
        progress: Progress {
            frame: 298,
            fps: Some(30.0),
            bitrate_kbps: Some(3999.6),
            total_size: None,
            out_time: Some(Duration::from_secs(9)),
            dup_frames: 0,
            drop_frames: 0,
            speed: Some(1.0),
            ended: false,
        },
        stream: None,
    }
}

/// An output view recording to `path`.
pub fn recording(path: &str) -> OutputView {
    OutputView {
        record_path: Some(PathBuf::from(path)),
        ..OutputView::default()
    }
}

/// The console's side panel as the window opens, in points wide.
pub const SIDE_OPEN: f32 = 360.0;
/// The narrowest the operator can drag the console's side panel.
pub const SIDE_NARROW: f32 = 300.0;

/// What a [`side`] harness draws from and reads of a frame.
pub struct Side<S> {
    /// What the card draws from and writes to.
    pub state: S,
    /// The width of the panel that the card is drawn in, in points. A
    /// test that sets it has the next frame draw the card in a panel that
    /// wide, as if the operator had dragged its edge.
    pub width: f32,
    /// The width that the card took of the newest frame: the panel's,
    /// unless something in it did not wrap and ran past the panel's edge.
    /// An egui panel is from then on as wide as that.
    pub panel: f32,
    /// The left and the right edge of the card's contents on the newest
    /// frame.
    pub inner: egui::Rangef,
    /// The window has the app's theme, so the card is drawn.
    themed: bool,
}

/// A window with one card, drawn by `draw` under the heading `title`, in
/// the room that the console's side panel gives its cards: at the
/// window's right, `width` wide, from top to bottom. The window has the
/// app's theme, so its sizes are a real window's, and it draws nothing
/// before it has: a harness draws one frame as it is built, in egui's own
/// fonts and sizes.
///
/// The room is not an egui panel. A panel takes the width that its
/// contents had on the frame before, so what a card did to it would show
/// a frame late and stay; here every frame says what the card made of
/// the width it was given ([`Side::panel`]), and a test can go through
/// many widths in one window.
pub fn side<S: 'static>(
    state: S,
    title: &'static str,
    width: f32,
    mut draw: impl FnMut(&mut egui::Ui, &mut S) + 'static,
) -> Harness<'static, Side<S>> {
    let state = Side {
        state,
        width,
        panel: 0.0,
        inner: egui::Rangef::NOTHING,
        themed: false,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_ui_state(
            move |ui, side: &mut Side<S>| {
                if !side.themed {
                    return;
                }
                let mut room = ui.max_rect();
                room.min.x = room.max.x - side.width;
                let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(room));
                theme::section(&mut panel, title, |ui| {
                    side.inner = ui.max_rect().x_range();
                    draw(ui, &mut side.state);
                });
                side.panel = panel.min_rect().width();
            },
            state,
        );
    theme::apply(&h.ctx);
    h.state_mut().themed = true;
    h.run();
    h
}

/// The panel widths that a test goes through to see a card at every
/// one: from the narrowest the operator can drag the side panel to
/// `to`, in steps of a quarter of a point. (egui's text layout lets a
/// row of text run up to half a point past the width it wraps at, and
/// rounds that width to a whole point: two steps fall into every such
/// half.)
pub fn widths(to: f32) -> impl Iterator<Item = f32> {
    let steps = ((to - SIDE_NARROW) * 4.0).floor() as u16;
    (0..=steps).map(|step| SIDE_NARROW + f32::from(step) / 4.0)
}

/// Draws the card of `h` in a panel `width` wide and checks that it took
/// no more: that all it says wrapped within the panel.
pub fn draw_at<S>(h: &mut Harness<'_, Side<S>>, width: f32) {
    h.state_mut().width = width;
    h.step();
    assert_eq!(h.state().panel, width, "the card took more than its panel");
}

/// How far text that reads on through a wrapping row ([`theme::flowing`])
/// stays from the right end of the room that the row has, in points: a
/// row without the reserve has text nearer than that, or past the end,
/// at one width in a few.
pub const FLOW_CLEAR: f32 = 0.5;
