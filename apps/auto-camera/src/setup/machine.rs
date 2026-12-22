//! What this machine has for a studio: its cameras, its audio input
//! devices, and which detectors can run on it.
//!
//! # Theory
//!
//! The panels offer only what will work, and say in plain words why the
//! rest is greyed, so the operator learns that the model files are missing
//! from the Settings panel and not from a studio that does not start.
//!
//! The cameras come from macOS's `system_profiler`, the same listing a
//! capture source resolves its unique ID against when it opens
//! ([`ac_sources::capture::devices`]), so a camera picked in the window is
//! named the way the engine will look for it ([`list_cameras`]). The audio
//! input devices come from CoreAudio, through the listing the engine opens
//! a device from ([`ac_sources::SystemDevices`]), which only a Mac build
//! with audio device support has ([`list_audio_devices`]).
//!
//! Whether a detector can run is asked of the table the Settings panel
//! would write for it ([`detectors`]): the studio's text is given each
//! detector in turn, read as the engine reads it, and the files it names
//! are looked for. So the answer is about exactly what Apply would write,
//! and a studio that already has the detector is judged by its own paths.
//!
//! # Invariants
//!
//! * Every call here may block (a subprocess, the audio system, the disk);
//!   the window calls them off its thread or once as a panel opens, never
//!   every frame.
//! * A reason is a sentence for the operator: what is missing and that the
//!   installer provides it. It never tells them to edit a file.

use std::path::{Path, PathBuf};

use ac_engine::DetectorSettings;
use ac_media::MediaError;
use ac_sources::audio_input::device::{SUPPORTED, inputs};
use ac_sources::capture::devices::parse_camera_report;
use ac_sources::probe::FfmpegTools;
use ac_sources::{DeviceBackend, DeviceInventory, SystemDevices, SystemInventory};

use super::{
    AudioDevices, Camera, Detector, Detectors, Unlisted, absolute, check, current_settings,
    examples_dir, folder, settings_text, tidy,
};

/// The cameras connected now, from macOS's `system_profiler` (see the
/// module docs); a camera without a unique ID is left out, since a source
/// cannot name it. Blocks for up to ten seconds; the window calls it off
/// its thread. Elsewhere than on macOS the error says that capture needs
/// it.
pub fn list_cameras() -> Result<Vec<Camera>, String> {
    let inventory = SystemInventory::new(&FfmpegTools::from_env());
    let report = inventory.camera_report().map_err(|e| e.to_string())?;
    let cameras = parse_camera_report(&report).map_err(|e| e.to_string())?;
    Ok(cameras
        .into_iter()
        .filter_map(|c| {
            let unique_id = c.unique_id?.trim().to_owned();
            (!unique_id.is_empty()).then_some(Camera {
                name: c.name.trim().to_owned(),
                unique_id,
            })
        })
        .collect())
}

/// The audio input devices connected now, in macOS's order, or why there
/// is no list: this copy of the app cannot open audio devices, or macOS
/// did not answer. It opens no device. The window calls it off its thread.
pub fn list_audio_devices() -> AudioDevices {
    if !SUPPORTED {
        return Err(Unlisted::Unsupported);
    }
    SystemDevices.devices().map(inputs).map_err(|e| {
        Unlisted::Failed(match e {
            MediaError::Open(why) => why,
            other => other.to_string(),
        })
    })
}

/// Whether OWLv2 and SAM 3.1 could run if the studio `text`, the file at
/// `path`, were given them in the Settings panel; see the module docs.
pub fn detectors(text: &str, path: &Path) -> Detectors {
    let dir = absolute(&folder(path));
    let with = |detector| {
        let mut wanted = current_settings(text, &dir);
        wanted.detector = detector;
        let candidate = settings_text(text, &wanted, &dir, &examples_dir())?;
        detector_problem(&candidate, path)
    };
    Detectors {
        owl: with(Detector::Owl),
        sam: with(Detector::Sam),
    }
}

/// Whether the detector of the studio `text`, the file at `path`, can run
/// here: `Err` with the reason when its build support or one of its files
/// is missing, or the studio would not load with it.
pub fn detector_problem(text: &str, path: &Path) -> Result<(), String> {
    let config = check(text, path, None)?;
    match &config.detector {
        DetectorSettings::Owl {
            model,
            text_encoder,
            tokenizer,
            ..
        } => {
            let files = [Some(model), text_encoder.as_ref(), Some(tokenizer)];
            let missing = files.into_iter().flatten().find(|f| !f.is_file());
            owl_problem(cfg!(feature = "onnx"), missing.map(|f| shown(f)).as_deref())
        }
        DetectorSettings::Sidecar(sidecar) => {
            let missing = sidecar
                .path_args()
                .map(|(_, arg)| Path::new(arg))
                .find(|p| !p.exists());
            sam_problem(missing.map(shown).as_deref())
        }
        DetectorSettings::None | DetectorSettings::Synthetic { .. } => Ok(()),
    }
}

/// `path` as a reason names it: whole and without `..`, so the example's
/// `config/../models/x` reads as the `models/x` the installer fills.
fn shown(path: &Path) -> PathBuf {
    tidy(&absolute(path))
}

/// Why OWLv2 cannot run, if it cannot: this copy was `built` without it,
/// or the model file `missing` is not there.
fn owl_problem(built: bool, missing: Option<&Path>) -> Result<(), String> {
    if !built {
        return Err(
            "This copy of Auto Camera was built without OWLv2. Run the installer again to get \
             one that has it."
                .into(),
        );
    }
    match missing {
        None => Ok(()),
        Some(file) => Err(format!(
            "The OWLv2 model files are not installed ({} is missing). The installer puts them \
             there; run it again.",
            file.display()
        )),
    }
}

/// Why SAM 3.1 cannot run, if it cannot: the file or folder `missing` of
/// its command is not there.
fn sam_problem(missing: Option<&Path>) -> Result<(), String> {
    match missing {
        None => Ok(()),
        Some(file) => Err(format!(
            "The SAM 3.1 files are not installed ({} is missing). The installer puts them \
             there; run it again.",
            file.display()
        )),
    }
}

#[cfg(test)]
mod tests;
