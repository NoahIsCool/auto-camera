//! The Sound tab's delay: how much later than the picture the program's
//! sound is put (spec M12, the manual offset).
//!
//! # Theory
//!
//! A camera's picture takes longer to reach the program than a
//! soundboard's sound: a capture chain holds two to four frames, an audio
//! interface a few milliseconds. Left alone, a clap is heard in the stream
//! before it is seen. The operator fixes that with one number, found once
//! for a venue by clapping in front of a camera and watching the
//! recording: the engine holds the sound back by that many milliseconds.
//! The other way round, sound that arrives after its picture (a long
//! audio chain into a fast camera), is a number below zero, and the engine
//! holds the picture back instead (`ac_engine::output::delay`).
//!
//! The field is a drag value held to the range the engine takes
//! ([`SOUND_DELAYS`]), so the form cannot hold a number the studio would
//! refuse, and it is greyed while the studio has no sound to move. The
//! field itself holds only a typed or a dragged number to its range: one
//! stepped past an end with the arrow keys, or set by an assistive tool,
//! it lets through as long as it may not touch the number it opened on.
//! So the form holds every number that is not the one it opened on to the
//! range itself ([`Form::value`]).
//!
//! # Invariants
//!
//! * An untouched form gives back the delay it opened on, even one outside
//!   the range (a studio file written by hand): showing the form does not
//!   change it, and it is the engine's to refuse. Putting the cursor in
//!   the field is touching it: the field reads its text again when the
//!   cursor leaves and holds that number to the range, in plain sight.
//! * A delay the operator set is within [`SOUND_DELAYS`].
//! * No label tells the operator to edit a file.

use eframe::egui::{self, RichText, Ui};

use super::hint;
use crate::setup::SOUND_DELAYS;

/// The field's label.
pub const LABEL: &str = "Sound delay";

/// What the field means, under it.
pub const HINT: &str = "Puts the sound later than the picture, for a soundboard that is heard \
                        before the cameras show the same moment: clap in front of a camera, \
                        and raise this until the clap is heard as it is seen. Below zero the \
                        picture is put later instead. It takes effect when the output starts.";

/// What the hint says while the studio has no sound.
pub const NO_SOUND: &str = "This studio has no sound to move.";

/// The delay's form; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    /// The delay in milliseconds, as set.
    pub ms: i32,
    /// The delay the form opened on, which it leaves as it is until the
    /// operator sets another.
    opened: i32,
}

impl Form {
    /// A form opened on `now`, the studio's sound delay in milliseconds.
    pub fn new(now: i32) -> Self {
        Self {
            ms: now,
            opened: now,
        }
    }

    /// The delay the form holds, in milliseconds: the one it opened on,
    /// or one the operator set, which is within [`SOUND_DELAYS`] however
    /// it got into the field.
    pub fn value(&self) -> i32 {
        if self.ms == self.opened {
            return self.ms;
        }
        self.ms.clamp(*SOUND_DELAYS.start(), *SOUND_DELAYS.end())
    }

    /// Draws the field into `ui`; greyed unless the studio has `sound`.
    pub fn show(&mut self, ui: &mut Ui, sound: bool) {
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(LABEL).weak());
            ui.add_enabled(
                sound,
                egui::DragValue::new(&mut self.ms)
                    .range(SOUND_DELAYS)
                    .clamp_existing_to_range(false)
                    .speed(1.0)
                    .suffix(" ms"),
            )
            .on_hover_text(format!(
                "From {} to {} milliseconds",
                SOUND_DELAYS.start(),
                SOUND_DELAYS.end()
            ));
        });
        // What the field let through beyond its range (module docs).
        self.ms = self.value();
        ui.add_space(2.0);
        hint(ui, if sound { HINT } else { NO_SOUND });
    }
}
