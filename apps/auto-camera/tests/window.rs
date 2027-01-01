//! The window mode of the built binary where no window can open (CI, a
//! container): what the app says about a studio it could not open, and its
//! exit status.
//!
//! A studio file that does not load no longer keeps the window from
//! opening: the window shows a card with the reason and the ways to put it
//! right, and stays open for the operator. That cannot be run to its end
//! by a test where a window can open, so these tests run only where none
//! can ([`no_display`]) and are skipped elsewhere; what the window shows is
//! tested on its shell, without a display (`ui::shell`'s tests). Here the
//! app must still say the config's own error on stderr, give no advice to
//! copy or edit a file, fail to open its window, and exit with the status
//! of a configuration error, leaving the file as it was.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ac_proc::Guarded;

/// The app built with these tests.
const APP: &str = env!("CARGO_BIN_EXE_auto-camera");

/// The repository's file-source example, which makes a folder the app's
/// home.
const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../config/file-source.example.toml"
);

/// Longest a run may take before it is killed as hung.
const LIMIT: Duration = Duration::from_secs(60);

/// Text that is no studio file, nor TOML at all.
const SPOILT: &str = "this is = = not a studio\n";

/// Whether the app cannot open a window here: no display server is named
/// in the environment (a Mac always has one).
fn no_display() -> bool {
    let unset = |name| std::env::var_os(name).is_none_or(|v| v.is_empty());
    !cfg!(target_os = "macos") && unset("DISPLAY") && unset("WAYLAND_DISPLAY")
}

/// A scratch tree standing for the app's folder, removed when dropped.
struct Tree(PathBuf);

impl Tree {
    /// A tree named after `name`, with the example that makes it the
    /// app's home and `studio` as its `config/show.toml`.
    fn new(name: &str, studio: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ac-window-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::copy(EXAMPLE, root.join("config/file-source.example.toml")).unwrap();
        std::fs::write(root.join("config/show.toml"), studio).unwrap();
        Self(root)
    }

    /// The tree's studio file.
    fn studio(&self) -> PathBuf {
        self.0.join("config/show.toml")
    }

    /// Runs the app in the tree with `args`, its log in the tree, and
    /// returns its exit status and stderr; a run longer than [`LIMIT`] is
    /// killed and fails the test.
    fn run(&self, args: &[&str]) -> (Option<i32>, String) {
        let mut child = Command::new(APP)
            .args(args)
            .arg("--log-dir")
            .arg(self.0.join("logs"))
            .current_dir(&self.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .start()
            .expect("the app starts");
        let mut pipe = child.stderr.take().unwrap();
        let stderr = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        });
        let deadline = Instant::now() + LIMIT;
        let status = loop {
            if let Some(status) = child.try_wait().expect("try_wait") {
                break status;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the app did not exit within {LIMIT:?}");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        (status.code(), stderr.join().unwrap())
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Asserts that `stderr` gives the config's error and sends nobody to
/// copy or edit a file.
fn says_the_error_and_no_more(stderr: &str, file: &Path) {
    assert!(stderr.contains("cannot parse"), "{stderr}");
    assert!(
        stderr.contains(file.file_name().unwrap().to_str().unwrap()),
        "{stderr}"
    );
    for advice in ["cp config", "edit it", "edit the"] {
        assert!(!stderr.contains(advice), "{advice:?} in {stderr}");
    }
    assert!(
        stderr.contains("cannot open the operator window"),
        "{stderr}"
    );
}

#[test]
fn a_studio_that_does_not_load_is_the_windows_to_show_not_a_file_to_edit() {
    if !no_display() {
        eprintln!("skipped: a window could open here, and would stay open");
        return;
    }
    // The operator's own studio, on a bare launch.
    let tree = Tree::new("own", SPOILT);
    let (code, stderr) = tree.run(&[]);
    assert_eq!(code, Some(2), "{stderr}");
    says_the_error_and_no_more(&stderr, &tree.studio());
    assert_eq!(std::fs::read_to_string(tree.studio()).unwrap(), SPOILT);
    assert_eq!(
        std::fs::read_dir(tree.0.join("config")).unwrap().count(),
        2,
        "nothing was written beside the studio and the example"
    );

    // A studio named with --config.
    let named = tree.0.join("hall.toml");
    std::fs::write(&named, SPOILT).unwrap();
    let (code, stderr) = tree.run(&["--config", named.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stderr}");
    says_the_error_and_no_more(&stderr, &named);
    assert_eq!(std::fs::read_to_string(&named).unwrap(), SPOILT);
}

#[test]
fn a_headless_run_of_a_studio_that_does_not_load_points_at_the_window() {
    // Headless there is no window to put the studio right in: the run
    // ends as before, and its hint sends the operator to the window, not
    // to an editor. (No display is needed for this one.)
    let tree = Tree::new("headless", SPOILT);
    let (code, stderr) = tree.run(&["--headless", "--seconds", "1"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("cannot parse config/show.toml"), "{stderr}");
    assert!(stderr.contains("without --check or --headless"), "{stderr}");
    assert!(stderr.contains("--demo opens the demo"), "{stderr}");
    for advice in ["cp config", "edit it"] {
        assert!(!stderr.contains(advice), "{advice:?} in {stderr}");
    }
    assert_eq!(std::fs::read_to_string(tree.studio()).unwrap(), SPOILT);
}
