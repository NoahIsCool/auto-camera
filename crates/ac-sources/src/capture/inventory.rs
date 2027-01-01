//! Asking the system which cameras are connected: the two listings the
//! resolver matches, behind a trait.
//!
//! # Theory
//!
//! Resolving a unique ID ([`super::devices`]) needs two listings, made by
//! running two tools: `system_profiler SPCameraDataType -json` (names and
//! unique IDs, on stdout) and `ffmpeg -f avfoundation -list_devices true
//! -i ""` (indexes and names, on stderr; ffmpeg then exits with an error,
//! since the empty input is not a device, so its exit status says nothing).
//! [`DeviceInventory`] returns their raw text, so the I/O is this narrow:
//! tests put canned listings behind it, change them between opens (a
//! replug) and count how often they were asked, while every parsing rule
//! runs on the real text either way. [`SystemInventory`] runs the tools.
//!
//! # Invariants
//!
//! * A listing never blocks a source for long: a tool that has not finished
//!   within [`SystemInventory::timeout`] is killed, and its listing is an
//!   error. (It is waited on before the listing returns when it is gone
//!   within a second, as a killed program is; else a thread of its own
//!   waits for it. And before its time began, its start may have waited for
//!   another program's, ten seconds at most: [`ac_proc::TURN`].) The tools
//!   are run by [`ac_proc::run`]: each pipe is read on its own thread, so a
//!   tool that fills one pipe never stalls on the other, at most
//!   [`ac_proc::KEEP`] bytes of each are kept, and a tool that has exited
//!   is not waited for because someone else still holds its pipe.
//! * Nothing is cached: every call runs the tool again, because the answer
//!   is only true until a camera is plugged or unplugged.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::Duration;

use ac_media::MediaError;
use ac_proc::RunError;

use crate::probe::{FFMPEG_ENV, FfmpegTools};

/// Where macOS keeps `system_profiler`; named in full because an app
/// started from Finder may not have `/usr/sbin` on its `PATH`.
pub const SYSTEM_PROFILER: &str = "/usr/sbin/system_profiler";

/// The raw listings a unique ID is resolved from; see the module docs.
pub trait DeviceInventory: Send + Sync {
    /// The output of `system_profiler SPCameraDataType -json` (stdout).
    fn camera_report(&self) -> Result<String, MediaError>;
    /// The output of `ffmpeg -f avfoundation -list_devices true -i ""`
    /// (stderr).
    fn ffmpeg_devices(&self) -> Result<String, MediaError>;
}

/// The real listings, from running the tools on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemInventory {
    /// The ffmpeg whose avfoundation input will open the device (the same
    /// one must list it, since the indexes are its own).
    pub ffmpeg: PathBuf,
    /// The `system_profiler` to run ([`SYSTEM_PROFILER`] by default).
    pub system_profiler: PathBuf,
    /// How long either tool may take (10 s by default).
    pub timeout: Duration,
}

impl SystemInventory {
    /// Default for [`SystemInventory::timeout`].
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

    /// The listings of `tools`' ffmpeg and macOS's `system_profiler`.
    pub fn new(tools: &FfmpegTools) -> Self {
        Self {
            ffmpeg: tools.ffmpeg.clone(),
            system_profiler: SYSTEM_PROFILER.into(),
            timeout: Self::DEFAULT_TIMEOUT,
        }
    }
}

impl DeviceInventory for SystemInventory {
    fn camera_report(&self) -> Result<String, MediaError> {
        let mut cmd = Command::new(&self.system_profiler);
        cmd.args(["SPCameraDataType", "-json"]);
        let listing = run_listing(cmd, self.timeout).map_err(|e| {
            MediaError::Open(not_run(
                "cannot list cameras with",
                &self.system_profiler,
                "capture sources need macOS",
                &e,
            ))
        })?;
        if !listing.status.success() {
            return Err(MediaError::Open(format!(
                "{} failed ({}): {}",
                self.system_profiler.display(),
                listing.status,
                listing.stderr.trim()
            )));
        }
        Ok(listing.stdout)
    }

    fn ffmpeg_devices(&self) -> Result<String, MediaError> {
        let mut cmd = Command::new(&self.ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-f", "avfoundation"])
            .args(["-list_devices", "true", "-i", ""]);
        let listing = run_listing(cmd, self.timeout).map_err(|e| {
            MediaError::Open(not_run(
                "cannot list devices with",
                &self.ffmpeg,
                &format!("install ffmpeg or set {FFMPEG_ENV}"),
                &e,
            ))
        })?;
        Ok(listing.stderr)
    }
}

/// What a listing tool printed, and how it exited.
#[derive(Debug)]
pub(crate) struct Listing {
    /// Its exit status.
    pub(crate) status: ExitStatus,
    /// Its standard output, lossily decoded.
    pub(crate) stdout: String,
    /// Its standard error, lossily decoded.
    pub(crate) stderr: String,
}

/// Runs `cmd` with no input, collecting both outputs, and stops it when it
/// has not exited within `timeout`; see the module docs. The error is the
/// run's own, so that its caller can tell a tool that is not there from
/// one that was stopped at its limit ([`not_run`] has the words).
pub(crate) fn run_listing(mut cmd: Command, timeout: Duration) -> Result<Listing, RunError> {
    let ran = ac_proc::run(&mut cmd, timeout)?;
    Ok(Listing {
        status: ran.status,
        stdout: ran.stdout_text(),
        stderr: ran.stderr_text(),
    })
}

/// Why the tool at `program` gave nothing, as a sentence that begins with
/// `what` (such as "cannot run"). The `advice` on how to come by the tool
/// is given only where the system refused to start it. A tool that was
/// stopped at its limit is there, and so is one whose start had to give
/// way to another program's for too long ([`ac_proc::Busy`]): advice to
/// install it would send the reader the wrong way.
pub(crate) fn not_run(what: &str, program: &Path, advice: &str, e: &RunError) -> String {
    let program = program.display();
    match e {
        RunError::Start(io) if io.kind() != ErrorKind::ResourceBusy => {
            format!("{what} {program} ({advice}): {io}")
        }
        RunError::Start(io) | RunError::Watch(io) => format!("{what} {program}: {io}"),
        RunError::Unfinished { limit } => format!(
            "{what} {program}: it did not finish within {} s and was stopped",
            limit.as_secs_f64()
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// A shell command line.
    #[cfg(unix)]
    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        cmd
    }

    #[cfg(unix)]
    #[test]
    fn a_listing_collects_both_outputs_and_the_status() {
        let got = run_listing(
            sh("echo out; echo err >&2; exit 3"),
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(got.stdout, "out\n");
        assert_eq!(got.stderr, "err\n");
        assert_eq!(got.status.code(), Some(3));
    }

    #[cfg(unix)]
    #[test]
    fn a_listing_that_hangs_is_killed_at_its_deadline() {
        let started = Instant::now();
        let limit = Duration::from_millis(100);
        let e = run_listing(sh("exec sleep 30"), limit).unwrap_err();
        assert!(
            matches!(e, RunError::Unfinished { limit: l } if l == limit),
            "{e:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn the_words_for_a_tool_that_gave_nothing_fit_the_reason() {
        let tool = Path::new("/opt/ff/ffmpeg");
        let say = |e: RunError| not_run("cannot run", tool, "install ffmpeg", &e);
        // Not there, or not to be run: how to come by it.
        let missing = RunError::Start(ErrorKind::NotFound.into());
        assert_eq!(
            say(missing),
            "cannot run /opt/ff/ffmpeg (install ffmpeg): entity not found"
        );
        let refused = RunError::Start(ErrorKind::PermissionDenied.into());
        assert!(say(refused).contains("(install ffmpeg)"));
        // There, but another program's start was in its way: no advice
        // to install what is installed.
        let busy = RunError::Start(
            ac_proc::Busy {
                program: "/usr/bin/caffeinate".into(),
                under_way: Duration::from_secs(10),
            }
            .into(),
        );
        assert_eq!(
            say(busy),
            "cannot run /opt/ff/ffmpeg: the start of another program (\"/usr/bin/caffeinate\") \
             has not finished after 10.0 s, and programs are started one at a time"
        );
        // There, and stopped at its limit.
        let stopped = RunError::Unfinished {
            limit: Duration::from_millis(2500),
        };
        assert_eq!(
            say(stopped),
            "cannot run /opt/ff/ffmpeg: it did not finish within 2.5 s and was stopped"
        );
        let unwatched = RunError::Watch(std::io::Error::other("no thread"));
        assert_eq!(say(unwatched), "cannot run /opt/ff/ffmpeg: no thread");
    }

    #[cfg(unix)]
    #[test]
    fn a_listing_keeps_at_most_its_cap() {
        let script = format!("head -c {} /dev/zero", ac_proc::KEEP + 4096);
        let got = run_listing(sh(&script), Duration::from_secs(10)).unwrap();
        assert_eq!(got.stdout.len(), ac_proc::KEEP);
    }

    #[test]
    fn missing_tools_are_errors_that_say_what_is_needed() {
        let inventory = SystemInventory {
            ffmpeg: "/nonexistent/auto-camera/ffmpeg".into(),
            system_profiler: "/nonexistent/auto-camera/system_profiler".into(),
            timeout: Duration::from_secs(1),
        };
        let e = inventory.camera_report().unwrap_err().to_string();
        assert!(e.contains("capture sources need macOS"), "{e}");
        let e = inventory.ffmpeg_devices().unwrap_err().to_string();
        assert!(e.contains("install ffmpeg or set AC_FFMPEG"), "{e}");
    }

    #[test]
    fn the_system_inventory_uses_the_decoders_ffmpeg() {
        let tools = FfmpegTools {
            ffmpeg: "/opt/ff/ffmpeg".into(),
            ffprobe: "/opt/ff/ffprobe".into(),
        };
        let inventory = SystemInventory::new(&tools);
        assert_eq!(inventory.ffmpeg, PathBuf::from("/opt/ff/ffmpeg"));
        assert_eq!(inventory.system_profiler, PathBuf::from(SYSTEM_PROFILER));
        assert_eq!(inventory.timeout, SystemInventory::DEFAULT_TIMEOUT);
    }

    #[cfg(unix)]
    #[test]
    fn ffmpeg_lists_devices_on_stderr_whatever_its_exit() {
        let tools = FfmpegTools::from_env();
        if !tools.is_available() {
            // Skipped like every test that runs ffmpeg, unless it is required.
            let required =
                std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
            assert!(!required, "ffmpeg/ffprobe are required (AC_REQUIRE_FFMPEG)");
            eprintln!("skipping: ffmpeg/ffprobe not found");
            return;
        }
        // Off macOS the answer is that avfoundation is unknown, or, from
        // an ffmpeg built without any input that lists devices, that the
        // `list_devices` option is: the parser turns either into its
        // error. Whatever ffmpeg answers, the text is stderr's.
        let text = SystemInventory::new(&tools).ffmpeg_devices().unwrap();
        let named = ["avfoundation", "AVFoundation", "list_devices"];
        assert!(named.iter().any(|name| text.contains(name)), "{text}");
    }
}
