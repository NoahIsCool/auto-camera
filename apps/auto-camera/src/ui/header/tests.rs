//! The header's own tests: what the lamps say for a snapshot ([`pills`]),
//! without a window, and how the names share the bar ([`names`]): in any
//! room, down to none, they take no more than they are given, which is
//! what keeps them from under the buttons. That the whole bar fits the
//! narrowest window in every state is the console's test
//! (`console::tests`), drawn with the console's own bar.

use super::*;
use crate::ui::fixtures::{encoder_stats, snapshot};
use ac_output::{EncoderStats, StreamHealth};

/// The pills' texts.
fn texts(snap: &EngineSnapshot) -> Vec<String> {
    pills(snap, 30).into_iter().map(|p| p.text).collect()
}

/// The look of the pill whose text starts with `prefix`.
fn look(snap: &EngineSnapshot, prefix: &str) -> Look {
    pills(snap, 30)
        .into_iter()
        .find(|p| p.text.starts_with(prefix))
        .unwrap_or_else(|| panic!("no {prefix} pill in {:?}", texts(snap)))
        .look
}

/// Statistics with a stream in `state`.
fn streaming(state: StreamState, stalled: bool) -> EncoderStats {
    EncoderStats {
        stream: Some(StreamHealth {
            state,
            stalled,
            outages: 0,
            reconnects: 0,
            bitrate_kbps: None,
        }),
        ..encoder_stats()
    }
}

#[test]
fn an_idle_studio_shows_its_lamps_off() {
    let snap = snapshot();
    assert_eq!(texts(&snap), ["DIRECTOR SUGGEST", "OFF AIR", "REC"]);
    assert_eq!(look(&snap, "OFF AIR"), Look::Idle);
    assert_eq!(look(&snap, "REC"), Look::Idle);
    assert_eq!(look(&snap, "DIRECTOR"), Look::Selected);
}

#[test]
fn a_live_session_counts_its_output_time() {
    let mut snap = snapshot();
    snap.output.state = OutputState::Running;
    snap.output.rtmp_url = Some("rtmp://ingest/app/****".into());
    snap.output.record_path = Some("/tmp/show.mp4".into());
    snap.output.frames_pushed = 30 * 75;
    snap.output.stats = Some(streaming(StreamState::Connected, false));
    assert_eq!(
        texts(&snap),
        ["DIRECTOR SUGGEST", "ON AIR 1:15", "REC 1:15"]
    );
    assert_eq!(look(&snap, "ON AIR"), Look::Live);
    assert_eq!(look(&snap, "REC"), Look::Live);
    // A recording that could not be written does not count on: the
    // stream goes on without it.
    snap.output.recording_failed = Some("No space left on device".into());
    assert_eq!(
        texts(&snap),
        ["DIRECTOR SUGGEST", "ON AIR 1:15", "REC FAILED"]
    );
    assert_eq!(look(&snap, "REC FAILED"), Look::Warning);
    // Nor does one the output had to be started again without: the
    // view then names no file, and the lamp is not just off.
    snap.output.record_path = None;
    assert_eq!(
        texts(&snap),
        ["DIRECTOR SUGGEST", "ON AIR 1:15", "REC FAILED"]
    );
    assert_eq!(look(&snap, "REC FAILED"), Look::Warning);
    // It stays so while that session is being stopped.
    snap.output.state = OutputState::Stopping;
    assert_eq!(look(&snap, "REC FAILED"), Look::Warning);
    // Once the session is over the lamp is off, whatever the view
    // keeps of the loss.
    snap.output.state = OutputState::Finished;
    assert_eq!(texts(&snap), ["DIRECTOR SUGGEST", "OFF AIR", "REC"]);
    assert_eq!(look(&snap, "REC"), Look::Idle);
    snap.output.state = OutputState::Running;
    snap.output.record_path = Some("/tmp/show.mp4".into());
    snap.output.recording_failed = None;
    // A recording alone leaves the stream lamp off.
    snap.output.rtmp_url = None;
    assert_eq!(look(&snap, "OFF AIR"), Look::Idle);
}

#[test]
fn a_troubled_stream_turns_amber() {
    let mut snap = snapshot();
    snap.output.state = OutputState::Running;
    snap.output.rtmp_url = Some("rtmp://ingest/app/****".into());
    assert_eq!(look(&snap, "CONNECTING"), Look::Warning, "no stats yet");
    for (state, stalled, text) in [
        (StreamState::Connecting, false, "CONNECTING"),
        (
            StreamState::Reconnecting { attempt: 2 },
            false,
            "RECONNECTING",
        ),
        (StreamState::Down, false, "STREAM DOWN"),
        (StreamState::Connected, true, "STREAM STALLED"),
    ] {
        snap.output.stats = Some(streaming(state, stalled));
        assert_eq!(look(&snap, text), Look::Warning, "{state:?}");
    }
    snap.output.state = OutputState::Starting;
    assert_eq!(look(&snap, "STREAM STARTING"), Look::Warning);
}

#[test]
fn a_failed_output_and_a_stopped_engine_say_so_first() {
    let mut snap = snapshot();
    snap.output.state = OutputState::Failed("ffmpeg exited".into());
    assert_eq!(texts(&snap), ["DIRECTOR SUGGEST", "OUTPUT FAILED"]);
    // One the engine is starting again says that instead.
    snap.output.restart = Some(ac_engine::OutputRestart {
        attempt: 1,
        error: "ffmpeg exited".into(),
        retry_in: Some(std::time::Duration::from_secs(1)),
    });
    assert_eq!(texts(&snap), ["DIRECTOR SUGGEST", "OUTPUT RESTARTING"]);
    assert_eq!(look(&snap, "OUTPUT RESTARTING"), Look::Warning);
    snap.output.restart = None;
    snap.running = false;
    assert_eq!(texts(&snap)[0], "ENGINE STOPPED");
    assert_eq!(look(&snap, "ENGINE"), Look::Live);
}

#[test]
fn the_director_lamp_follows_its_mode() {
    let mut snap = snapshot();
    snap.director.mode = DirectorMode::Auto;
    assert_eq!(look(&snap, "DIRECTOR AUTO"), Look::Live);
    snap.director.mode = DirectorMode::Off;
    assert_eq!(look(&snap, "DIRECTOR OFF"), Look::Idle);
}

#[test]
fn elapsed_time_needs_a_frame_rate() {
    assert_eq!(elapsed(90, 30), Duration::from_secs(3));
    assert_eq!(elapsed(89, 30), Duration::from_secs(2), "whole seconds");
    assert_eq!(elapsed(1000, 0), Duration::ZERO);
}

#[test]
fn the_header_and_banner_render_headless() {
    let ctx = egui::Context::default();
    let mut snap = snapshot();
    let painted = |snap: &EngineSnapshot| {
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::Panel::top("header").show(ui, |ui| show(ui, snap, "Stage", 30, None));
            stopped_banner(ui, snap);
        });
        out.shapes.iter().any(|c| {
            matches!(&c.shape, egui::Shape::Text(t)
                if t.galley.text().starts_with("Nothing is going out"))
        })
    };
    assert!(!painted(&snap), "a running engine has no banner");
    snap.running = false;
    assert!(painted(&snap));
}

/// A window that draws [`names`] for a studio called `title` into the room
/// its state's first number gives, in the app's fonts, and notes the room
/// they took as the second.
fn names_window(title: &'static str) -> egui_kittest::Harness<'static, (f32, f32)> {
    let mut h = egui_kittest::Harness::builder()
        .with_size(egui::vec2(700.0, 80.0))
        .build_ui_state(
            move |ui, (width, used): &mut (f32, f32)| {
                theme::ensure(ui.ctx());
                let room = egui::Rect::from_min_size(ui.max_rect().min, egui::vec2(*width, 40.0));
                let from_left = egui::Layout::left_to_right(egui::Align::Center);
                let mut child =
                    ui.new_child(egui::UiBuilder::new().max_rect(room).layout(from_left));
                names(&mut child, title);
                *used = child.min_rect().width();
            },
            (0.0, 0.0),
        );
    h.run();
    h
}

/// The room [`names`] takes of `width` points in `h`, and what it wrote
/// there.
fn names_in(h: &mut egui_kittest::Harness<'_, (f32, f32)>, width: f32) -> (f32, Vec<String>) {
    use egui_kittest::kittest::{NodeT, Queryable};
    h.state_mut().0 = width;
    h.step();
    let mut texts: Vec<String> = h
        .query_all_by(|n| n.label().is_some() || n.value().is_some())
        .filter_map(|n| {
            let node = n.accesskit_node();
            node.label().or(node.value())
        })
        .collect();
    texts.dedup();
    (h.state().1, texts)
}

#[test]
fn the_names_take_no_more_room_than_they_are_given() {
    let title = "The Sunday morning service in the big hall";
    let mut h = names_window(title);
    let mut shown = 0;
    let mut app_from = 0.0;
    for width in 0..=560_u16 {
        let width = f32::from(width);
        let (used, texts) = names_in(&mut h, width);
        assert!(used <= width + 0.01, "{used} of {width}: {texts:?}");
        // The mark alone, then the app's name whole, then the studio's
        // behind it, each for good once there is room for it.
        let has = (
            used > 0.0,
            texts.iter().any(|t| t == "Auto Camera"),
            texts
                .iter()
                .any(|t| title.starts_with(t.trim_end_matches('…')) && t.len() > 1),
        );
        let stage = match has {
            (false, false, false) => 0,
            (true, false, false) => 1,
            (true, true, false) => 2,
            (true, true, true) => 3,
            other => panic!("{width}: {other:?} {texts:?}"),
        };
        assert!(stage >= shown, "{width}: {texts:?} after stage {shown}");
        if stage == 2 && shown < 2 {
            app_from = width;
        }
        if stage == 3 {
            // A name cut short has room to say something: the least room
            // behind the app's name, the divider and the spacing.
            assert!(used - app_from >= TITLE_MIN + 9.0, "{used} of {width}");
        }
        shown = stage;
    }
    assert_eq!(shown, 3, "560 points hold the whole of both");
    assert!(app_from > 100.0, "the app's name is whole: from {app_from}");
    // Without room for the mark there is nothing, and a short name is
    // not stretched over room it does not need.
    assert_eq!(names_in(&mut h, MARK - 1.0).0, 0.0);
    let mut h = names_window("Stage");
    let (used, texts) = names_in(&mut h, 560.0);
    assert!(texts.iter().any(|t| t == "Stage"), "{texts:?}");
    assert!(used < 250.0, "{used}");
}
