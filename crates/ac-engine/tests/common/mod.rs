//! Shared helpers for the engine's integration tests, and the harness of
//! the one-test binaries that are also the fake sidecar ([`one_test`]).

#![allow(dead_code)]

#[cfg(unix)]
pub mod one_test;

use std::sync::Arc;
use std::time::{Duration, Instant};

use ac_core::ShotSize;
use ac_director::DirectorMode;
use ac_engine::{
    DetectorSettings, EncoderSetting, Engine, EngineOptions, MonitorSettings, PresetSpec,
    QuerySettings, StudioConfig,
};
use ac_sources::{Clock, SourceConfig};

/// Generous real-time bound for conditions in virtual-clock runs.
pub const WAIT: Duration = Duration::from_secs(60);

/// A small synthetic studio with ground-truth discovery and no director.
pub fn studio(subjects: u32) -> StudioConfig {
    let mut c = StudioConfig::with_source(
        "stage",
        SourceConfig::Synthetic {
            width: 320,
            height: 180,
            fps: 30.0,
            subjects,
        },
    );
    c.detector = DetectorSettings::Synthetic { score: 0.9 };
    c.discovery.rate_hz = 10.0;
    c.queries.push(QuerySettings {
        id: None,
        name: "Person".into(),
        prompt: "person".into(),
        presets: Some(vec![
            PresetSpec::Size(ShotSize::Medium),
            PresetSpec::Size(ShotSize::Close),
        ]),
        literal: false,
        priority: None,
    });
    c.output.width = 320;
    c.output.height = 180;
    // These tests are not about the encoder: libx264 behaves the same on
    // every machine, where VideoToolbox depends on the Mac it runs on.
    c.output.encoder = EncoderSetting::Libx264;
    c.director.mode = DirectorMode::Off;
    c.monitors = MonitorSettings {
        width: 160,
        height: 90,
        rate_hz: 30.0,
        thumb_width: 64,
        thumb_height: 36,
        thumb_rate_hz: 10.0,
    };
    c
}

/// How much faster than real time the clock of [`fast_time`] runs.
pub const SPEED: u32 = 4;

/// Set to a number of milliseconds to give every [`FastClock`] a timer
/// that coarse; see there.
pub const COARSE_TIMER: &str = "AC_TEST_COARSE_TIMER_MS";

/// Real time sped up by a whole factor ([`SPEED`] for most tests, 1 for
/// those that say why they need real time).
///
/// A fully virtual clock would let the engine run unpaced while the discovery
/// workers still run in real time, so every detection would arrive "seconds"
/// late in media time and be dropped as too old. Scaling real time keeps the
/// workers fast relative to the media clock while the tests stay quick.
///
/// # A coarse timer
///
/// A sleep ends when the machine's timer next looks, and how often that is
/// differs: a machine at a desk usually ends a sleep within a millisecond
/// of its time, a virtual one may look only every ten or twenty. GitHub's
/// macOS runners seem to look about every 17 ms: an engine run there
/// passed over 5 frames of a fast source for 150 shown, and a grid of
/// that width gives 1 for 150 where a fine timer gives 149. Sped up four
/// times, every wait of the engine is a quarter of what it is in a show,
/// so a test that needs the engine awake between two ticks asks for a
/// timer four times finer than the engine itself does, and fails on such
/// a machine for no fault of the engine's.
///
/// With [`COARSE_TIMER`] set, every sleep of this clock ends on the next
/// point of a grid that many milliseconds apart, the same grid for every
/// thread of an engine, as a timer's interrupts are. That reproduces such
/// a machine anywhere (the sources sleep on the engine's clock too), so a
/// failure seen only there can be had at a desk, and a test can be held
/// against a coarse timer before it meets one (docs/testing.md).
#[derive(Debug)]
pub struct FastClock {
    /// The instant that reads as zero.
    origin: Instant,
    /// How much faster than real time the clock runs.
    speed: u32,
    /// How far apart a coarse timer's looks are, when one is asked for.
    grid: Option<Duration>,
}

impl FastClock {
    /// A clock reading zero now that runs `speed` times real time, with
    /// the timer [`COARSE_TIMER`] asks for.
    fn at(speed: u32) -> Self {
        let grid = std::env::var(COARSE_TIMER)
            .ok()
            .and_then(|ms| ms.trim().parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .map(Duration::from_millis);
        Self {
            origin: Instant::now(),
            speed,
            grid,
        }
    }
}

impl Clock for FastClock {
    fn now(&self) -> Duration {
        self.origin.elapsed() * self.speed
    }

    fn sleep(&self, duration: Duration) {
        let real = duration / self.speed;
        let Some(grid) = self.grid else {
            return std::thread::sleep(real);
        };
        // The first look of the timer at or after the time the sleep ends.
        let due = self.origin.elapsed() + real;
        let looks = due.as_nanos().div_ceil(grid.as_nanos());
        let wake = Duration::from_nanos((looks * grid.as_nanos()) as u64);
        std::thread::sleep(wake.saturating_sub(self.origin.elapsed()));
    }
}

/// Options with a fresh [`FastClock`] at [`SPEED`].
pub fn fast_time() -> EngineOptions {
    EngineOptions {
        clock: Arc::new(FastClock::at(SPEED)),
        ..EngineOptions::default()
    }
}

/// Options with a fresh [`FastClock`] that keeps real time.
pub fn real_time() -> EngineOptions {
    EngineOptions {
        clock: Arc::new(FastClock::at(1)),
        ..EngineOptions::default()
    }
}

/// Starts `config` on a [`FastClock`] at [`SPEED`].
pub fn start(config: StudioConfig) -> Engine {
    Engine::start_with(config, fast_time()).expect("engine starts")
}

/// Starts `config` in real time, for a test that says why it cannot be
/// sped up.
pub fn start_real_time(config: StudioConfig) -> Engine {
    Engine::start_with(config, real_time()).expect("engine starts")
}

/// Set (to anything but `0`) to make tests that need ffmpeg fail when it is
/// missing instead of skipping; CI sets it.
pub const REQUIRE_FFMPEG: &str = "AC_REQUIRE_FFMPEG";

/// True when `tool` (ffmpeg or ffprobe) answers `-version`. When it does
/// not and [`REQUIRE_FFMPEG`] is set, panics instead of letting the caller
/// skip.
pub fn have(tool: &str) -> bool {
    let found = std::process::Command::new(tool)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let required = std::env::var_os(REQUIRE_FFMPEG).is_some_and(|v| !v.is_empty() && v != "0");
    assert!(
        found || !required,
        "{tool} is not installed, and {REQUIRE_FFMPEG} says it must be"
    );
    found
}

/// A fresh, unique path in the temp directory (not created).
pub fn temp_path(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("ac-engine-{}-{nanos}-{name}", std::process::id()))
}
