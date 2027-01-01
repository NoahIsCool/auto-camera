//! The real window on a real display server: the built app on the demo
//! studio in an X server of its own (Xvfb, with Mesa's software OpenGL),
//! driven with real key events from `xdotool`. The window's other tests
//! drive egui's AccessKit tree with no display; these are the only ones
//! that go through winit, the X11 event loop and the GL renderer, so they
//! confirm that the keyboard shortcuts of docs/window.md reach the
//! switcher on a desktop:
//!
//! * `2` stages tile 2 (the first subject's medium) on preview, `Enter`
//!   takes it with a transition, `3` stages the close, `Space` cuts it and
//!   the wide goes back to preview;
//! * with Ctrl held, a digit does nothing;
//! * Ctrl-Q with no show running quits at once, with status 0.
//!
//! What the switcher did is read from the app's `--trace` (one JSON line
//! per tick), never from the picture.
//!
//! Linux only, and skipped unless Xvfb and xdotool are found: on the
//! `PATH`, or under `AC_XVFB_ROOT` (an unpacked `usr` folder with `bin/`
//! and `lib/x86_64-linux-gnu/`, as on the server). `AC_REQUIRE_X11=1`
//! makes their absence a failure.

#![cfg(target_os = "linux")]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use ac_proc::Guarded;

/// The app built with these tests.
const APP: &str = env!("CARGO_BIN_EXE_auto-camera");

/// The demo studio, from the repository root.
const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/demo.toml");

/// Writes the demo studio with the director off into `dir`: in Suggest
/// mode it stages its own picks on preview, which would race the keys.
fn studio(dir: &Path) -> PathBuf {
    let text = std::fs::read_to_string(DEMO).expect("the demo studio");
    let text = text.replace("mode = \"suggest\"", "mode = \"off\"");
    assert!(
        text.contains("mode = \"off\""),
        "the demo's director mode moved"
    );
    let path = dir.join("studio.toml");
    std::fs::write(&path, text).unwrap();
    path
}

/// One window at a time: two software-rendered windows at once would
/// measure the machine.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Longest wait for anything the window should do.
const WAIT: Duration = Duration::from_secs(30);

/// The file, in a test's folder, that takes the app's standard error.
const SAID: &str = "stderr.txt";

/// How many of the app's last lines a failure shows.
const SAID_LINES: usize = 20;

/// Where Xvfb and xdotool are, and what they need to run.
struct Tools {
    /// The Xvfb binary.
    xvfb: PathBuf,
    /// The xdotool binary.
    xdotool: PathBuf,
    /// Extra library folder (for an unpacked xdotool), if any.
    lib: Option<PathBuf>,
}

/// Finds the tools, or `None` (panicking when `AC_REQUIRE_X11` is set).
fn tools() -> Option<Tools> {
    let found = match std::env::var_os("AC_XVFB_ROOT") {
        Some(root) => {
            let root = PathBuf::from(root);
            Some(Tools {
                xvfb: root.join("bin/Xvfb"),
                xdotool: root.join("bin/xdotool"),
                lib: Some(root.join("lib/x86_64-linux-gnu")),
            })
        }
        None => Some(Tools {
            xvfb: "Xvfb".into(),
            xdotool: "xdotool".into(),
            lib: None,
        }),
    }
    .filter(|t| {
        let runs = |p: &Path, arg: &str| {
            let mut c = Command::new(p);
            if let Some(lib) = &t.lib {
                c.env("LD_LIBRARY_PATH", lib);
            }
            c.arg(arg)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .finish()
                .is_ok()
        };
        runs(&t.xvfb, "-help") && runs(&t.xdotool, "version")
    });
    let required = std::env::var_os("AC_REQUIRE_X11").is_some_and(|v| !v.is_empty() && v != "0");
    assert!(
        found.is_some() || !required,
        "Xvfb and xdotool are required (AC_REQUIRE_X11)"
    );
    if found.is_none() {
        eprintln!("skipped: Xvfb or xdotool not found");
    }
    found
}

/// An X server of the test's own, stopped when dropped.
struct Display {
    /// The server.
    server: Child,
    /// Its name, such as `:57`.
    name: String,
    /// The server's standard output, held open for as long as it runs: a
    /// server that wrote to a closed pipe would be stopped by the signal.
    _out: BufReader<ChildStdout>,
}

impl Display {
    /// Starts Xvfb on a display number of its own choosing.
    ///
    /// With `-displayfd` the server takes the first number nobody holds
    /// (it locks the number, so two test runs on one machine never share a
    /// display, which a "look for a free number, then start" would allow)
    /// and writes it to the given descriptor, its standard output here,
    /// once it accepts connections: the line is both the name and the
    /// sign that the server is ready.
    fn start(tools: &Tools) -> Self {
        let mut server = Command::new(&tools.xvfb)
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "1920x1080x24",
                "-nolisten",
                "tcp",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .start()
            .expect("Xvfb starts");
        let mut out = BufReader::new(server.stdout.take().expect("a piped output"));
        // Read on a thread, so that a server that neither names a display
        // nor exits fails the test instead of holding it.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = out.read_line(&mut line);
            let _ = tx.send((line, out));
        });
        let named = rx.recv_timeout(Duration::from_secs(20)).ok();
        let number = named
            .as_ref()
            .and_then(|(line, _)| line.trim().parse::<u32>().ok());
        match (number, named) {
            (Some(n), Some((_, out))) => Self {
                server,
                name: format!(":{n}"),
                _out: out,
            },
            (_, named) => {
                let _ = server.kill();
                let _ = server.wait();
                panic!(
                    "Xvfb named no display within 20 s: {:?}",
                    named.map(|(line, _)| line)
                );
            }
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

/// The app's window on a display, with its trace.
struct Window {
    /// The app.
    app: Child,
    /// xdotool and its environment.
    tools: Tools,
    /// The display.
    display: Display,
    /// The X window id.
    id: String,
    /// The trace file.
    trace: PathBuf,
    /// The test's folder.
    dir: PathBuf,
}

impl Window {
    /// Opens the demo studio's window and waits until it is mapped and
    /// the engine has traced its first tick.
    fn open(tools: Tools, name: &str) -> Self {
        let display = Display::start(&tools);
        let dir = std::env::temp_dir().join(format!(
            "auto-camera-x11-{}-{name}-{}",
            std::process::id(),
            display.name.trim_start_matches(':')
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let trace = dir.join("trace.jsonl");
        let app = Command::new(APP)
            .arg("--config")
            .arg(studio(&dir))
            .arg("--trace")
            .arg(&trace)
            .arg("--log-dir")
            .arg(dir.join("logs"))
            .env("DISPLAY", &display.name)
            .env_remove("WAYLAND_DISPLAY")
            // Mesa's software renderer: no GPU, and not the NVIDIA GLX a
            // desktop may have, which Xvfb cannot serve.
            .env("__GLX_VENDOR_LIBRARY_NAME", "mesa")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(dir.join(SAID)).expect("a file for the app's words"))
            .start()
            .expect("the app starts");
        let mut w = Self {
            app,
            tools,
            display,
            id: String::new(),
            trace,
            dir,
        };
        let deadline = Instant::now() + WAIT;
        while w.id.is_empty() {
            assert!(Instant::now() < deadline, "no window appeared{}", w.said());
            let exited = w.app.try_wait().unwrap();
            assert!(exited.is_none(), "the app exited: {exited:?}{}", w.said());
            std::thread::sleep(Duration::from_millis(200));
            w.id = w
                .xdotool(&["search", "--onlyvisible", "--name", "^Auto Camera"])
                .lines()
                .next()
                .unwrap_or("")
                .to_owned();
        }
        // Ticking, so the window has its first frame and takes keys.
        w.until("the first tick traced", |_, _| true);
        w
    }

    /// The end of what the app wrote to its standard error, for a failure's
    /// message: it is the only word on why a window never came or stopped
    /// answering, and the test's folder is gone once the test has failed.
    fn said(&self) -> String {
        let text = std::fs::read_to_string(self.dir.join(SAID)).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let from = lines.len().saturating_sub(SAID_LINES);
        format!("\nthe app's last lines:\n{}", lines[from..].join("\n"))
    }

    /// Runs xdotool on the window's display and returns its output.
    fn xdotool(&self, args: &[&str]) -> String {
        let mut c = Command::new(&self.tools.xdotool);
        if let Some(lib) = &self.tools.lib {
            c.env("LD_LIBRARY_PATH", lib);
        }
        let out = c
            .args(args)
            .env("DISPLAY", &self.display.name)
            .answer()
            .expect("xdotool runs");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Sends one key (xdotool's names, such as `2`, `Return`, `ctrl+q`) to
    /// the window, as a press and a release.
    fn key(&self, key: &str) {
        self.xdotool(&["windowfocus", "--sync", &self.id]);
        self.xdotool(&["key", "--clearmodifiers", "--window", &self.id, key]);
    }

    /// Presses `key` once a second until `done(program, preview)` holds;
    /// panics after [`WAIT`].
    fn press_until(&self, key: &str, what: &str, done: impl Fn(&str, &str) -> bool) {
        let deadline = Instant::now() + WAIT;
        loop {
            self.key(key);
            let pressed = Instant::now();
            while pressed.elapsed() < Duration::from_secs(1) {
                if self.switcher().is_some_and(|(p, v)| done(&p, &v)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            assert!(
                Instant::now() < deadline,
                "never {what}: last {:?}{}",
                self.switcher(),
                self.said()
            );
        }
    }

    /// The newest (program, preview) in the trace.
    fn switcher(&self) -> Option<(String, String)> {
        let file = std::fs::File::open(&self.trace).ok()?;
        let last = BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter(|l| l.ends_with('}'))
            .last()?;
        let record: serde_json::Value = serde_json::from_str(&last).ok()?;
        let sw = &record["switcher"];
        let name = |v: &serde_json::Value| v.as_str().unwrap_or("").to_owned();
        Some((name(&sw["program"]), name(&sw["preview"])))
    }

    /// Waits until `done(program, preview)` holds; panics after [`WAIT`].
    fn until(&self, what: &str, done: impl Fn(&str, &str) -> bool) -> (String, String) {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some((program, preview)) = self.switcher()
                && done(&program, &preview)
            {
                return (program, preview);
            }
            assert!(
                Instant::now() < deadline,
                "never {what}: last {:?}{}",
                self.switcher(),
                self.said()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits up to `limit` for the app to exit.
    fn exit_within(&mut self, limit: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if let Some(status) = self.app.try_wait().unwrap() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if self.app.try_wait().ok().flatten().is_none() {
            let _ = Command::new("kill")
                .args(["-TERM", &self.app.id().to_string()])
                .finish();
            if self.exit_within(Duration::from_secs(15)).is_none() {
                let _ = self.app.kill();
                let _ = self.app.wait();
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_keyboard_shortcuts_switch_shots_on_a_real_display() {
    let Some(tools) = tools() else { return };
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = Window::open(tools, "keys");
    // The window takes keys once it has drawn and has the focus, and the
    // demo's subjects need a moment to be found and given tiles, so the
    // first two keys are pressed until they take.
    w.press_until("1", "the wide staged", |_, preview| preview == "stage/wide");
    w.press_until("2", "a subject on tile 2", |_, preview| {
        preview == "stage/1/medium"
    });
    w.key("Return");
    w.until("the medium taken to program", |program, _| {
        program == "stage/1/medium"
    });
    w.key("3");
    w.until("the close staged", |_, preview| preview == "stage/1/close");
    w.key("space");
    let before = w.until("the close cut to program", |program, _| {
        program == "stage/1/close"
    });
    // With Ctrl held the digits are reserved: nothing is staged.
    w.key("ctrl+2");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(w.switcher().unwrap(), before, "Ctrl-2 changed the switcher");
}

#[test]
fn ctrl_q_with_no_show_running_quits_at_once() {
    let Some(tools) = tools() else { return };
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut w = Window::open(tools, "quit");
    // Pressed until the window has drawn and takes keys (as in the test
    // above); with no show running nothing asks, so any press quits.
    let deadline = Instant::now() + WAIT;
    let mut status = None;
    while status.is_none() && Instant::now() < deadline {
        w.key("ctrl+q");
        status = w.exit_within(Duration::from_secs(2));
    }
    assert!(
        status.is_some_and(|s| s.success()),
        "Ctrl-Q did not quit cleanly: {status:?}"
    );
}
