//! The form that marks areas to ignore as the shell holds it: opened from
//! the console, drawn over it, and on Apply put to use and kept.
//!
//! # Theory
//!
//! Unlike the two forms that change a studio ([`super::forms`]), this one
//! restarts nothing: the engine takes a camera's areas by command while
//! it runs. So the form opens and applies while the output is live too,
//! which is when a screen behind the speaker is noticed. Apply does two
//! things. It sends the lists to the engine, for the effect now
//! ([`ac_engine::EngineCommand::SetIgnored`]). And it writes them into
//! the studio file, beside their cameras, where the next launch and every
//! restart read them ([`crate::setup::save_areas`]).
//!
//! The second is not always possible, and the form says so before the
//! operator draws ([`Shell::unsaved`]): the demo and a studio written as
//! JSON are not changed from the window, and under a show that brings
//! its own cameras the studio file's cameras are not the ones on screen,
//! so that file has no table to write the areas into. And a write can
//! fail. Either way the areas are in use and the file does not hold
//! them, and the shell remembers that ([`Unkept`]): the camera, as its
//! table of the config read when the areas were marked, and its list.
//!
//! What is remembered is used twice. An engine that starts later (after
//! Sources or Settings, or by any way off the trouble card when a change
//! and the way back both failed) is sent the lists of the cameras it
//! still has unchanged ([`hand_on`], [`carried`]), as it is muted again
//! when the one before it was: the form promised that unsaved areas last
//! until the app is closed. And the next Apply that can write the file
//! writes them with its own lists ([`to_save`]), so "saved" in the
//! status bar means that the file holds every list in use; the form
//! offers that Apply even with nothing drawn ([`Saving::Owed`]).
//!
//! Only what the window itself could not save is sent to a new engine.
//! Every other list is the studio file's to give: a restart reads the
//! file, so a list saved there, or written into it by hand while the app
//! ran, is what the new engine starts with.
//!
//! A show never carries the areas: the engine's export names its cameras
//! as the config gave them. That is why they are sent by command after a
//! restart and not laid over the config, and why the studio file's
//! config as this studio read it ([`super::Parts::base`]) is left as it
//! was read: the export is compared with it to tell a show's own cameras
//! from the studio file's, and both are without the areas marked since.
//! So a studio that is started again because a change did not start
//! reads a config that knows none of the areas marked since its launch,
//! saved or not, and is sent every list its engine had
//! ([`super::restart`]).
//!
//! # Invariants
//!
//! * The form opens only over a running studio and while no other form
//!   is open.
//! * Apply sends the engine exactly the lists the form gave, whether or
//!   not they can be saved; a list that should have been saved and was
//!   not is said in the status bar as a failure.
//! * The status bar says "saved" only when the studio file holds every
//!   list the window has put to use: after a write that took the lists
//!   of this Apply and all that were remembered as unsaved.
//! * The studio file is written only where Sources and Settings would
//!   write it, and only while the cameras on screen are that file's.
//! * A new engine is sent remembered areas only for a camera that is the
//!   same as when they were marked (its table of the config, its areas
//!   aside), and only when the config it starts with does not say so
//!   already; what is not sent is forgotten.

use ac_core::{Rect, SourceId};
use ac_engine::{SourceEntry, StudioConfig};
use eframe::egui;

use super::{Shell, Studio};
use crate::setup;
use crate::ui::areas::{AreasForm, Ask, Saving};

/// Why areas marked under a show that brings its own cameras are not
/// saved.
pub(super) const OWN_CAMERAS: &str = "The show that is open brings its own cameras, and areas \
                                      are saved with the cameras of the studio file.";

/// What the status bar says once areas are in use and written into the
/// studio file.
pub(super) const KEPT: &str = "The areas are in use and saved with the studio.";

/// What the status bar says once areas are in use that are not saved, as
/// the form said they would not be.
pub(super) const NOT_KEPT: &str = "The areas are in use until Auto Camera is closed.";

/// What the status bar says when areas are in use and writing them into
/// the studio file failed for the reason `why`.
pub(super) fn not_saved(why: &str) -> String {
    format!("The areas are in use, but they were not saved: {why}")
}

/// Areas that are in use and that the studio file does not hold, as far
/// as the window knows: it put them to use and did not write them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Unkept {
    /// The camera: its table of the config the studio ran on when the
    /// areas were marked, that table's own areas aside. A later studio's
    /// camera is the same camera when its table equals this one.
    pub(super) camera: SourceEntry,
    /// The areas it ignores.
    pub(super) areas: Vec<Rect>,
}

impl Shell {
    /// Why Apply in the form will not save the areas, as a sentence for
    /// the operator; `None` where it writes them into the studio file
    /// (module docs).
    pub(super) fn unsaved(&self) -> Option<String> {
        let parts = &self.studio.as_ref()?.parts;
        match &self.file {
            Err(why) => Some(why.clone()),
            Ok(_) if parts.config.sources != parts.base.sources => Some(OWN_CAMERAS.to_owned()),
            Ok(_) => None,
        }
    }

    /// What Apply in the form does about keeping the areas, for the form
    /// to say and to offer.
    pub(super) fn saving(&self) -> Saving {
        match self.unsaved() {
            Some(why) => Saving::Unsaved(why),
            None if self.unkept.is_empty() => Saving::Saved,
            None => Saving::Owed,
        }
    }

    /// Opens the form the console was asked for, on the engine's newest
    /// snapshot, unless a form is open, in which case the press was not
    /// for the console.
    pub(super) fn asked(&mut self, ask: Option<Ask>) {
        let form = self.picker.is_some() || self.settings.is_some() || self.areas.is_some();
        let (Some(ask), Some(studio), false) = (ask, &self.studio, form) else {
            return;
        };
        let snap = studio.app.snapshot();
        self.areas = Some(AreasForm::new(&snap, &ask, self.saving()));
    }

    /// Puts to use the `lists` the form gave (each camera whose areas
    /// changed, with its new list whole), keeps them where they can be
    /// kept, with those an earlier call could not keep, closes the form
    /// and says in the status bar what was done (module docs).
    pub(super) fn mark(&mut self, lists: Vec<(SourceId, Vec<Rect>)>, ctx: &egui::Context) {
        self.areas = None;
        let unsaved = self.unsaved();
        let Some(studio) = &mut self.studio else {
            return;
        };
        studio.app.mark(lists.clone());
        let written = match (&self.file, unsaved) {
            (Ok(path), None) => {
                let all = to_save(&lists, &self.unkept);
                setup::save_areas(path, &all).map(|()| Some(all.len()))
            }
            _ => Ok(None),
        };
        match written {
            Ok(Some(_)) => self.unkept.clear(),
            Ok(None) | Err(_) => note(&mut self.unkept, &studio.parts.config, &lists),
        }
        match written {
            Ok(written) => {
                tracing::info!(
                    "areas to ignore changed for {} sources, {} lists given to the studio file",
                    lists.len(),
                    written.unwrap_or_default()
                );
                let said = if written.is_some() { KEPT } else { NOT_KEPT };
                studio
                    .app
                    .raise(said.to_owned(), false, ctx.input(|i| i.time));
            }
            Err(why) => self.report(&not_saved(&why), ctx),
        }
    }
}

/// Remembers in `unkept` that the `lists` just put to use on cameras of
/// `config`, the running studio's, are not in the studio file; each
/// replaces what was remembered for its camera.
pub(super) fn note(
    unkept: &mut Vec<Unkept>,
    config: &StudioConfig,
    lists: &[(SourceId, Vec<Rect>)],
) {
    for (id, areas) in lists {
        unkept.retain(|u| u.camera.id != id.0);
        if let Some(camera) = config.sources.iter().find(|s| s.id == id.0) {
            let mut camera = camera.clone();
            camera.ignore.clear();
            unkept.push(Unkept {
                camera,
                areas: areas.clone(),
            });
        }
    }
}

/// What an Apply that gave `lists` has the studio file hold: those, and
/// for every other camera the list remembered in `unkept`.
pub(super) fn to_save(
    lists: &[(SourceId, Vec<Rect>)],
    unkept: &[Unkept],
) -> Vec<(SourceId, Vec<Rect>)> {
    let owed = self::lists(unkept)
        .into_iter()
        .filter(|(id, _)| !lists.iter().any(|(changed, _)| changed == id));
    lists.iter().cloned().chain(owed).collect()
}

/// What of `unkept` still holds in a studio that starts with `config`:
/// the areas of each camera that `config` has unchanged (the same table,
/// its areas aside), unless `config` gives it that very list (module
/// docs). The studio's engine is sent these ([`lists`]).
pub(super) fn carried(unkept: &[Unkept], config: &StudioConfig) -> Vec<Unkept> {
    let same = |u: &Unkept, table: &SourceEntry| {
        let mut table = table.clone();
        let gives = std::mem::take(&mut table.ignore);
        table == u.camera && gives != u.areas
    };
    unkept
        .iter()
        .filter(|u| config.sources.iter().any(|table| same(u, table)))
        .cloned()
        .collect()
}

/// Has `studio`, which has just started, ignore what of `unkept` still
/// holds for it ([`carried`]), and forgets the rest.
pub(super) fn hand_on(unkept: &mut Vec<Unkept>, studio: &mut Studio) {
    *unkept = carried(unkept, &studio.parts.config);
    studio.app.mark(lists(unkept));
}

/// `unkept` as the lists to send an engine.
pub(super) fn lists(unkept: &[Unkept]) -> Vec<(SourceId, Vec<Rect>)> {
    unkept
        .iter()
        .map(|u| (SourceId(u.camera.id.clone()), u.areas.clone()))
        .collect()
}

#[cfg(test)]
mod tests;
