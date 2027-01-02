//! One change of the running studio: the steps behind Apply in the source
//! picker and in the Settings panel.
//!
//! # Theory
//!
//! Applying a change restarts the engine, and a restart must cost the
//! operator nothing they did in the window. The engine holds part of that
//! (the prompts added or removed, the director's mode and profile, the
//! transition), which it exports as a show; the console holds the rest
//! (what is typed in the Output panel and in the prompt form). [`apply`]
//! takes both before anything changes, writes the studio file
//! ([`crate::setup::save`], which checks the result with the show laid over
//! it), reads the file as a launch reads it, lays the show over it
//! ([`crate::setup::lay_over`]) and only then stops the old engine and
//! starts the new one.
//!
//! The new engine may still not start: a detector whose files are there
//! but will not load is only found out by starting it. Then the studio file
//! is put back as it was and the old studio is started again from its own
//! config with the same show laid over it, so the operator is where they
//! were, with the form still open and the reason in it.
//!
//! The old studio may not start again either (what it ran on has gone
//! since it started: a detector's program, a model file). Then nothing
//! runs, which is another outcome than a change refused, and [`apply`]
//! says it as one ([`Refused::Stopped`]) with both reasons apart, so that
//! the window can go to its trouble card and say what happened in plain
//! words ([`super::recover`]) instead of leaving a form open over nothing.
//!
//! The engine also holds the mute of the program's sound, which no show
//! holds (a show saved while muted would open silent on another day,
//! which nobody asked for). The window reads it from the engine's newest
//! snapshot, once the engine has answered for its show and so for every
//! command before it, and mutes the engine it starts in its place, or the
//! old one started again: a restart must not put a microphone back on the
//! stream that the operator took off it. A studio whose change left it
//! without program sound has nothing to mute. When neither the changed
//! studio nor the old one starts, no engine is left to mute: the mute
//! goes with the rest of what the window held, and the studio opened from
//! the trouble card starts unmuted, as one does after a relaunch, with a
//! button that says so.
//!
//! And the engine alone knew how its output had ended: the note of the
//! finish, the show's recording files, the last statistics. An operator
//! who stops a show and then changes a prompt for the next one has not
//! asked for the Output card to forget where the recording is. So the
//! app of the stopped studio hands that end to the app of the one that
//! starts, changed or old, with what its frames had shown of it
//! ([`crate::ui::recall`]); it shows there until the operator's next
//! Start, as it would have in an engine that was never restarted. When
//! neither studio starts it goes with the rest of what the window held:
//! the stopped app has said it on stderr if the operator had not read it
//! ([`crate::ui::farewell`]).
//!
//! The areas of a camera's picture to ignore are the third thing no show
//! holds ([`super::marking`]). A studio that starts after a change reads
//! them from its studio file, and is sent those the window could not
//! save there for the cameras it still has ([`super::marking::hand_on`]).
//! The old studio started again is sent all that its engine ignored:
//! the config it starts from is the one it read at its own start, before
//! any of them was marked.
//!
//! What the change itself rewrote wins over what was carried: a stream
//! address or a recording file just stored in Settings shows in the Output
//! panel instead of what had been typed there, since the operator has just
//! said what they want it to be.
//!
//! The show may not come, and why decides what happens
//! ([`crate::ui::app::Exported`]). An engine that has stopped has no show
//! left: the change is applied all the same (it may be how the operator
//! gets a stopped studio going again), and the restarted studio says once
//! that what was built in the window was not kept ([`NOT_CARRIED`]). An
//! engine that runs and does not answer in time still holds the show, and
//! restarting it would throw that away without a word, so nothing is
//! changed: the studio runs on, the file is not written, and the form says
//! why ([`SILENT`]). The wait is a few seconds, behind the notice the frame
//! before painted, so an engine that is only busy is waited for.
//!
//! In a window without a studio (the first run's picker, or a form opened
//! from the trouble card) there is nothing to carry, and what opens over
//! the file just written is what the launch asked for ([`first`]): the
//! show `--config` named, or the operator's saved show on a plain launch,
//! laid over its studio file as repaired, and not
//! that file alone. Only when the launch's config still does not load (a
//! show that is itself at fault) does the studio file open alone, since a
//! studio that runs is worth more than the card.
//!
//! Nothing is changed while the output is live, since the restart would
//! end the stream and the recording: [`apply`] asks before it troubles the
//! engine and again once the engine has answered ([`super::forms`]), and
//! the form says why ([`LIVE`]).
//!
//! # Invariants
//!
//! * The old engine is stopped only once the new config has been validated
//!   with the show laid over it, and never while its output is live.
//! * An engine that runs is never stopped without its show in hand: a
//!   restart goes ahead without one only when the engine has stopped.
//! * When [`apply`] fails, the studio file is as it was before the call, or
//!   the error says that it could not be put back.
//! * When [`apply`] fails, a studio that ran before the call runs after
//!   it, or the error is [`Refused::Stopped`].
//! * A restarted studio saves its show where the previous one did, over the
//!   file's config as it reads now.
//! * A studio whose program sound was muted is muted after [`apply`],
//!   changed or not, for as long as it has program sound.
//! * A studio whose output had ended shows that end after [`apply`],
//!   changed or not, until its output is started.
//! * A studio started again after a change that did not start ignores
//!   the areas it ignored before; a changed studio ignores what its file
//!   gives and, for the cameras that stayed, what the window had put to
//!   use and could not save.

use std::path::Path;

use ac_core::{Rect, SourceId};
use ac_engine::{Engine, EngineOptions, LoadedConfig, Show, StudioConfig};

use super::{Parts, Shell, Studio, marking, open, studio};
use crate::setup::{self, Carry, Change, Saved};
use crate::show::{self, ShowTarget};
use crate::signals::QuitSignal;
use crate::ui::app::Exported;
use crate::ui::console::Typed;
use crate::ui::farewell::Witness;
use crate::ui::notices::warnings_notice;
use crate::ui::recall::Recalled;

/// What a restarted studio says when the engine it replaces had stopped
/// and so gave no show: what the operator had built in the window could not
/// be carried over.
pub(super) const NOT_CARRIED: &str = "The studio had stopped, so the prompts and choices made in \
                                      the window were not kept.";

/// Why a change is not applied while the output is live: applying it
/// restarts the engine, which would end the stream and the recording
/// ([`super::forms`]).
pub(super) const LIVE: &str = "Nothing was changed, because the output is live and applying \
                               this would restart the studio.";

/// Why a change is not applied while the engine runs and does not give its
/// show in time; see the module docs.
pub(super) const SILENT: &str = "Nothing was changed, because the studio did not answer in time \
                                 and restarting it now would lose the prompts and choices made \
                                 in the window. Try again in a moment. If it still does not \
                                 answer, close Auto Camera and open it again.";

/// Why [`apply`] did not change the studio, by what the window is left
/// with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Refused {
    /// The window is where it was: a studio that ran still runs (the same
    /// engine, or the old studio started again), and a window without one
    /// is still without. The reason, for the form that asked.
    Kept(String),
    /// The studio that ran was stopped for the change, the changed studio
    /// did not start, and the old one did not start again: nothing runs.
    Stopped {
        /// Why the changed studio did not start.
        change: String,
        /// Why the studio as it was before did not start again.
        before: String,
        /// Whether the studio file is as it was before the change; when
        /// it is not, `change` ends with why it could not be put back.
        restored: bool,
    },
}

impl From<String> for Refused {
    /// A reason found before the running studio was touched.
    fn from(why: String) -> Self {
        Self::Kept(why)
    }
}

/// Applies `change` to the studio file at `path` and restarts the studio
/// of `shell` on it, at egui time `now`; see the module docs. The studio it
/// starts opens saying `said`, then what the change itself has to say. The
/// error says why the studio did not change, and whether one still runs.
pub(super) fn apply(
    shell: &mut Shell,
    path: &Path,
    change: &Change,
    said: Vec<String>,
    now: f64,
) -> Result<(), Refused> {
    if shell.live() {
        return Err(LIVE.to_owned().into());
    }
    let carried = match shell.studio.as_ref().map(|s| s.app.export()) {
        Some(Exported::Show(show)) => Some(*show),
        // It still holds the show: left running, with nothing written.
        Some(Exported::Silent) => return Err(SILENT.to_owned().into()),
        Some(Exported::Stopped) | None => None,
    };
    // Asked again: the engine answered after every command sent before the
    // question, so an output whose start was on its way shows by now.
    if shell.live() {
        return Err(LIVE.to_owned().into());
    }
    let lost = shell.studio.is_some() && carried.is_none();
    let typed = shell.studio.as_ref().map(|s| s.app.typed());
    let muted = shell.studio.as_ref().is_some_and(|s| s.app.muted());
    let ignored = shell.studio.as_ref().map(|s| s.app.ignored());
    let ignored = ignored.unwrap_or_default();
    let carry = match (&shell.studio, &carried) {
        (Some(studio), Some(show)) => Some(Carry {
            show,
            base: &studio.parts.base,
        }),
        _ => None,
    };
    let saved = setup::save(path, change, carry)?;
    let read = match &shell.studio {
        Some(_) => read(path, carry),
        None => first(shell, path),
    };
    let Read {
        loaded,
        config,
        show,
        notes,
    } = match read {
        Ok(read) => read,
        Err(e) => return Err(put_back(path, &saved, e).0.into()),
    };
    for warning in &loaded.warnings {
        eprintln!("auto-camera: warning: {warning}");
        tracing::warn!("{warning}");
    }
    let previous = shell.studio.take().map(|mut old| {
        old.app.shutdown();
        tracing::info!(
            "{} changed: restarting the studio from {}",
            match change {
                Change::Sources(_) => "sources",
                Change::Settings(_) => "settings",
            },
            path.display()
        );
        (old.parts, old.app.recall())
    });
    let (previous, recall) = previous.unzip();
    let show = match (show, &previous) {
        (Some(show), _) => show,
        (None, Some(old)) => old.show.clone().map(|target| ShowTarget {
            base: loaded.base.clone(),
            ..target
        }),
        (None, None) => ShowTarget::for_run(
            &loaded,
            path,
            shell.setup.save_show.as_deref(),
            shell.setup.shows.clone(),
        ),
    };
    let parts = Parts {
        config,
        base: loaded.base,
        show,
    };
    let sources = parts.config.sources.len();
    match shell.run(parts) {
        Ok(mut new) => {
            tracing::info!("studio opened from {}: {sources} sources", path.display());
            if let (Some(typed), Some(old)) = (typed, &previous) {
                let (was, is) = (&old.config.output, &new.parts.config.output);
                let stream = was.rtmp_url == is.rtmp_url;
                let recording = was.record_path == is.record_path;
                new.app.retype(typed, stream, recording);
            }
            if muted && new.parts.config.output.audio_source.is_some() {
                new.app.mute();
            }
            // Areas the window could not save go on with the cameras
            // that are still there; the rest the file has given.
            marking::hand_on(&mut shell.unkept, &mut new);
            if let Some(recall) = recall {
                new.app.recalling(recall);
            }
            let lost = lost.then(|| NOT_CARRIED.to_owned());
            let said = said.into_iter().chain(saved.note).chain(lost);
            let said = said.chain(notes).collect();
            if let Some(text) = opening_notice(said, &loaded.warnings) {
                new.app.raise(text, false, now);
            }
            shell.studio = Some(new);
            Ok(())
        }
        Err(e) => {
            let (change, restored) = put_back(path, &saved, e);
            let resumed = previous.zip(recall).map(|(old, recall)| {
                let had = Had {
                    typed,
                    muted,
                    ignored,
                    recall,
                };
                resume(old, carried.as_ref(), had, &shell.quit)
            });
            Err(match resumed {
                None => Refused::Kept(format!("the studio did not start: {change}")),
                Some(Ok(studio)) => {
                    shell.studio = Some(studio);
                    Refused::Kept(resumed_notice(&change, restored))
                }
                Some(Err(before)) => Refused::Stopped {
                    change,
                    before,
                    restored,
                },
            })
        }
    }
}

/// What the form says when the changed studio did not start and the
/// studio as it was before runs again: why the change did not start
/// (`change`, which ends with why the file could not be put back when it
/// could not), and what the operator is left with. With the file
/// `restored` that is nothing to do. With a file that still holds the
/// change, the studio on screen is fine, but the next launch would read
/// the change that does not start, so the form says what to do before the
/// window is closed.
fn resumed_notice(change: &str, restored: bool) -> String {
    if restored {
        format!(
            "the studio did not start: {change}. Nothing was changed, and the studio runs \
             as it was."
        )
    } else {
        format!(
            "the studio did not start: {change}. The studio runs as it was, but its file \
             still holds the change. Apply settings that work before you close the window, \
             or the studio will not open next time."
        )
    }
}

/// What a restart starts.
struct Read {
    /// The studio file as the loader read it.
    loaded: LoadedConfig,
    /// The config the studio starts with.
    config: StudioConfig,
    /// Where it saves shows, when what was read decides that (a launch's
    /// own show); `None` to keep saving where the studio it replaces did.
    show: Option<Result<ShowTarget, String>>,
    /// What the window says once about how it was read (the operator's
    /// saved show laid over it).
    notes: Vec<String>,
}

/// The studio file at `path` read as a launch reads it, and the config a
/// studio starts with: the file's with `carry` laid over it, validated.
fn read(path: &Path, carry: Option<Carry<'_>>) -> Result<Read, String> {
    let loaded = StudioConfig::read_file(path).map_err(|e| e.to_string())?;
    let config = setup::lay_over(&loaded.config, carry);
    config.validate().map_err(|e| e.to_string())?;
    Ok(Read {
        loaded,
        config,
        show: None,
        notes: Vec::new(),
    })
}

/// What a window without a studio opens over the studio file just written
/// at `path`: what the launch asked for, when that lies over this file and
/// loads, else the file alone; see the module docs.
fn first(shell: &Shell, path: &Path) -> Result<Read, String> {
    let setup = &shell.setup;
    let found = open::load(
        &setup.launch,
        setup.save_show.as_deref(),
        setup.shows.clone(),
    );
    match found {
        Ok(found) if show::same_file(&found.loaded.studio, path) => Ok(Read {
            config: found.loaded.config.clone(),
            loaded: found.loaded,
            show: Some(found.show),
            notes: found.notes,
        }),
        _ => read(path, None),
    }
}

/// Puts the studio file at `path` back as it was before `saved`, and
/// returns `why`, the failure being reported, followed by the reason the
/// file could not be put back when it could not, and whether it was put
/// back.
fn put_back(path: &Path, saved: &Saved, why: String) -> (String, bool) {
    match setup::restore(path, saved.before.as_deref()) {
        Ok(()) => (why, true),
        Err(e) => {
            let path = path.display();
            let why = format!("{why}; and {path} could not be put back as it was: {e}");
            (why, false)
        }
    }
}

/// What the window held of a studio that no show holds, for the old
/// studio started again ([`resume`]).
struct Had {
    /// What the operator had typed into the console's forms.
    typed: Option<Typed>,
    /// Whether the program's sound was muted.
    muted: bool,
    /// The areas each camera ignored, as the engine's last snapshot
    /// said.
    ignored: Vec<(SourceId, Vec<Rect>)>,
    /// How its output had ended, as its app gave it.
    recall: (Recalled, Witness),
}

/// Starts the studio of `old` again as the operator had it: its config
/// with the show the engine `carried` laid over it, and what the window
/// `had` of it: its console with what they had typed, its program sound
/// muted if it was, its cameras ignoring the areas they ignored, and how
/// its output had ended. The error says why it did not start.
fn resume(
    mut old: Parts,
    carried: Option<&Show>,
    had: Had,
    quit: &QuitSignal,
) -> Result<Studio, String> {
    if let Some(show) = carried {
        show.apply_to(&mut old.config);
    }
    let engine = Engine::start_with(old.config.clone(), EngineOptions::default())
        .map_err(|e| e.to_string())?;
    let mut studio = studio(engine, old, None, quit);
    if let Some(typed) = had.typed {
        studio.app.retype(typed, true, true);
    }
    if had.muted {
        studio.app.mute();
    }
    // Every list, also those its config gives: that changes nothing.
    studio.app.mark(had.ignored);
    studio.app.recalling(had.recall);
    Ok(studio)
}

/// What a newly opened studio's status bar opens with: what there is to
/// be `said` about how it was opened (a fresh studio's old file kept, a
/// detector left off, [`NOT_CARRIED`]), then the file's load `warnings`;
/// `None` when there is nothing to say.
pub(super) fn opening_notice(said: Vec<String>, warnings: &[String]) -> Option<String> {
    let warned = warnings_notice(warnings).map(|(text, _)| text);
    let said: Vec<String> = said.into_iter().chain(warned).collect();
    (!said.is_empty()).then(|| said.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_that_did_not_start_says_nothing_was_changed_only_when_that_is_true() {
        let restored = resumed_notice("the detector did not load", true);
        assert_eq!(
            restored,
            "the studio did not start: the detector did not load. Nothing was changed, and \
             the studio runs as it was."
        );
        // The file could not be put back: the reason says so already, and
        // the form must not contradict it.
        let change = "the detector did not load; and show.toml could not be put back as it \
                      was: the disk is full";
        let kept = resumed_notice(change, false);
        assert!(kept.starts_with(&format!("the studio did not start: {change}. ")));
        assert!(!kept.contains("Nothing was changed"), "{kept}");
        assert!(kept.contains("The studio runs as it was"), "{kept}");
        assert!(kept.contains("its file still holds the change"), "{kept}");
        assert!(kept.contains("before you close the window"), "{kept}");
    }
}
