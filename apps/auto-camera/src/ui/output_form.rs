//! The output panel's form: where the program goes when Start is pressed.
//!
//! # Theory
//!
//! The form holds the two destinations the operator sees in the Output
//! panel, the stream address and the recording file, prefilled with the
//! studio's. The engine keeps the studio's destinations as defaults for a
//! `StartOutput` that names none: `None` means "the configured one", which
//! suits a script but not a form. The operator sees the field, so the field
//! is the truth: a cleared Stream field means "do not stream" (a
//! record-only rehearsal), and sending `None` for it would put the
//! rehearsal on air with the configured stream key. So
//! [`OutputForm::command`] always sends what the form shows; an empty text
//! is what the engine reads as "no such destination".
//!
//! # Invariants
//!
//! * The command's destinations are exactly the trimmed fields: `Some("")`
//!   for an empty one, never `None`.
//! * A form with both fields empty, or with a stream address that is not
//!   `rtmp://` or `rtmps://`, gives no command but the reason.
//! * The form's `Debug` never shows the stream address, which ends in the
//!   stream key.

use std::path::{Path, PathBuf};

use ac_engine::EngineCommand;

#[cfg(test)]
mod tests;

/// The output form.
#[derive(Clone, Default, PartialEq)]
pub struct OutputForm {
    /// RTMP URL with stream key.
    pub rtmp_url: String,
    /// Recording path.
    pub record_path: String,
}

impl std::fmt::Debug for OutputForm {
    /// Like a derived `Debug`, but without the stream address, which ends
    /// in the stream key ([`crate::setup::hidden`]).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputForm")
            .field("rtmp_url", &crate::setup::hidden(&self.rtmp_url))
            .field("record_path", &self.record_path)
            .finish()
    }
}

impl OutputForm {
    /// A form prefilled with the config's destinations.
    pub fn new(rtmp_url: Option<&str>, record_path: Option<&Path>) -> Self {
        Self {
            rtmp_url: rtmp_url.unwrap_or_default().to_owned(),
            record_path: record_path
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        }
    }

    /// The `StartOutput` command for exactly what the form shows (see the
    /// module docs), or why the form is incomplete.
    pub fn command(&self) -> Result<EngineCommand, &'static str> {
        let rtmp = self.rtmp_url.trim();
        let record = self.record_path.trim();
        if rtmp.is_empty() && record.is_empty() {
            return Err("give an RTMP URL or a recording path");
        }
        if !rtmp.is_empty() && !(rtmp.starts_with("rtmp://") || rtmp.starts_with("rtmps://")) {
            return Err("the stream URL must start with rtmp:// or rtmps://");
        }
        Ok(EngineCommand::StartOutput {
            rtmp_url: Some(rtmp.to_owned()),
            record_path: Some(PathBuf::from(record)),
        })
    }
}
