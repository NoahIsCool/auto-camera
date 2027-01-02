//! The native operator window (eframe/egui).
//!
//! The UI is immediate-mode and stateless with respect to the studio: every
//! frame is drawn from the newest [`ac_engine::EngineSnapshot`], and every
//! operator action becomes an [`ac_engine::EngineCommand`]. The engine
//! thread owns all studio state, so the window can never disagree with
//! what is on air; at worst it is one snapshot behind. When no snapshot
//! follows at all (an engine that hangs), the window says so itself: the
//! app times the snapshots it draws and puts a red banner across the top
//! once the newest has stayed the same for two seconds ([`app`]).
//!
//! The code is split so that everything but the drawing is testable
//! without a window: [`layout`] (tile grid and monitor geometry), [`keys`]
//! (shortcut mapping), [`text`] (labels), [`caption`] (the preview
//! monitor's notes on a waiting take and a lost subject), [`textures`]
//! (upload decisions),
//! [`close_guard`] (asking before a live output is closed or stopped),
//! [`notices`] (what the status bar's notice says, and for how long),
//! [`alarms`] (its persistent list of what is wrong on air), the forms
//! ([`query_form`], which reads prompts the way the engine will, and
//! [`output_form`], which starts exactly what it shows) and Save show's
//! saver ([`save`], which
//! writes off the window's thread). [`console`] draws a whole frame from
//! a snapshot and returns commands, apart from the engine that
//! [`app`] owns, so the window itself is tested headless: egui's test
//! harness (`egui_kittest`, without a renderer) presses keys and clicks
//! widgets found through the AccessKit tree, with no GPU or display.
//!
//! The window's look (palette, type scale, spacing) is one module,
//! [`theme`], installed as the window opens; the header bar ([`header`])
//! carries the tally lamps (ON AIR, REC, the director's mode) and the
//! studio clock, and [`controls`] the switcher's transition block. The
//! program's sound is [`sound`]: the header's Mute button, and in the
//! output's statistics the sound offset in words above the loudness
//! meter ([`meter`]). The output's controls ([`output`]) stay at the foot
//! of the side panel, and also list the files of a show whose output
//! stopped by itself, with how each ended, and say when a part of the
//! show is in no file ([`recordings`]). A window that is closed
//! in mid-show says how the output ended, and stays up to say it when
//! that needs a look ([`farewell`]).
//!
//! The window opens on [`shell`], which shows the source picker
//! ([`picker`]) when there is no studio file yet and over a running studio
//! when the operator presses Sources, shows the Settings panel
//! ([`settings`]: sound, detector, output) when they press Settings, and
//! restarts the engine on what either changed, with what the operator had
//! built in the window carried over (and with a notice painted a frame
//! ahead, since the window does not answer while the engines change
//! over). How the output ended before such a restart is carried over as
//! well, until the next Start ([`recall`]). The shell also opens the form
//! that marks the areas of a camera's picture to ignore ([`areas`]), from
//! a button and the tiles' menus of the console; that one restarts
//! nothing, so it works while the output is live too. So nothing an
//! operator has to choose needs the studio file opened in an editor. A
//! studio that does
//! not load or does not start opens the window all the same, on a card
//! that says why and offers those two forms, a fresh studio, or another
//! try, so a broken studio is repaired where a working one is changed.
//!
//! eframe runs with the OpenGL (glow) renderer and, on Linux, X11 (Wayland
//! sessions use XWayland); both load their system libraries at run time.
//!
//! # Quitting on the Mac
//!
//! winit's default application menu has a Quit item (Cmd-Q) whose action
//! is AppKit's `terminate:`, and winit has no say in that (it implements
//! no `applicationShouldTerminate:`): the app ends from inside the event
//! loop, the window is never asked to close, so the close guard never
//! asks, and [`run`] never returns to its caller. So the Mac's event loop
//! is built without that menu ([`event_loop_hook`]), which leaves Cmd-Q an
//! ordinary key press: egui turns it, and Cmd-W, into the close request
//! the close button makes ([`close_guard::CLOSE_SHORTCUTS`]), which the
//! guard asks about while the output is live and which otherwise ends the
//! window the usual way, with [`run`] returning. The menu's other
//! items go with it, on purpose: Hide and Hide Others (a hidden window is
//! throttled like a minimized one, which a show must not be), Show All,
//! Services and About.
//!
//! What still ends the app without a question is what the system itself
//! sends `terminate:` for: Quit in the Dock's menu, logging out, shutting
//! down. eframe then calls the app's `on_exit` on its way out, which shuts
//! the engine down in order (the stream ended, the recording finished) and
//! waits for a show being saved, but [`run`] does not return. No frame is
//! drawn on that way out, so the window cannot say that it is closing, as
//! it does when it is closed itself ([`shell`]).

mod alarms;
mod app;
mod areas;
mod caption;
mod close_guard;
mod console;
mod controls;
mod farewell;
#[cfg(test)]
mod fixtures;
mod header;
mod keys;
mod layout;
mod meter;
mod multiview;
mod notices;
mod output;
mod output_form;
mod panels;
mod picker;
mod places;
mod query_form;
mod recall;
mod recordings;
mod save;
mod settings;
mod shell;
mod sound;
mod subjects;
mod switching;
mod text;
mod textures;
mod theme;

use eframe::egui;

use crate::signals::QuitSignal;
pub use shell::{Ended, Kind, Launch, Opened, Setup, Start, load};

/// The camera lister the window's source picker uses.
pub const LIST_CAMERAS: picker::Lister = crate::setup::list_cameras;

/// The audio input lister the window's Settings panel uses.
pub const LIST_AUDIO: settings::Lister = crate::setup::list_audio_devices;

/// The smallest the window can be made, in points. Its width is what the
/// header's controls take at their widest, 1,065 points and the bar's
/// margins: every lamp a snapshot can light, each with its longest text,
/// the Mute button of a studio with program sound and a clock of over a
/// hundred hours. The engine publishes no such snapshot today (it lights
/// ENGINE STOPPED only beside an output that is over, which takes about
/// 1,015 points with the margins), so the bar holds whatever it may come
/// to say; the console's tests draw it in every state at this width.
///
/// The figure is in the window's own points, at egui's zoom of 1. Zoomed
/// in (Cmd-+), the same window is fewer points wide, and one at its
/// narrowest then loses its leftmost buttons off its edge, Sources first:
/// from a zoom of 1.1 once the engine has stopped, from 1.2 in a live
/// show. Widening the window or zooming out (Cmd-0) brings them back.
pub const MIN_SIZE: [f32; 2] = [1100.0, 600.0];

/// Runs the window on `start` until it is closed, or until `quit` is
/// requested (a termination signal), which closes it: a studio (its
/// engine started here, opening with the config's warnings in its status
/// bar), the source picker, or the trouble card of a config that did not
/// load, with `setup` saying what the launch asked for and how studios
/// opened in the window start ([`shell`]). Returns how the window ended;
/// the error is why it did not open. No engine runs when this returns,
/// whether the window opened or not.
pub fn run(start: Start, setup: Setup, quit: QuitSignal) -> Result<Ended, String> {
    let (ended, how) = std::sync::mpsc::channel();
    let shell = shell::Shell::new(start, setup, quit.clone()).reporting(ended);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(shell.title())
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size(MIN_SIZE)
            .with_drag_and_drop(true),
        event_loop_builder: event_loop_hook(),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "auto-camera",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            theme::apply(&ctx);
            quit.wake_with(move || {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
            });
            Ok(Box::new(shell))
        }),
    )
    .map_err(|e| format!("cannot open the operator window: {e}"))?;
    // The shell said how it ended as the window went.
    Ok(how.try_recv().unwrap_or_default())
}

/// How the Mac's event loop is built: without winit's default menu, so
/// that Cmd-Q reaches the window as a key instead of ending the app behind
/// its back (see the module docs).
#[cfg(target_os = "macos")]
fn event_loop_hook() -> Option<eframe::EventLoopBuilderHook> {
    use winit::platform::macos::EventLoopBuilderExtMacOS as _;
    Some(Box::new(|builder| {
        builder.with_default_menu(false);
    }))
}

/// How the event loop is built where there is no application menu to
/// leave out: as eframe builds it.
#[cfg(not(target_os = "macos"))]
fn event_loop_hook() -> Option<eframe::EventLoopBuilderHook> {
    None
}
