//! Tests of the app's home: found in temporary trees, with the working
//! folder and the executable's path passed in, never the real ones.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use clap::Parser;

use super::*;
use crate::cli::{DEFAULT_CONFIG, DEMO_CONFIG};
use crate::testing::temp_path;

/// A scratch folder for one test, removed when dropped.
struct Tree(PathBuf);

impl Tree {
    /// A new, empty folder named after `name`.
    fn new(name: &str) -> Self {
        let root = temp_path(name);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    /// Writes an empty file at `rel`, making its folders; its path.
    fn touch(&self, rel: &str) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "").unwrap();
        path
    }

    /// Makes the folder `rel`; its path.
    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A checkout as the installer leaves it, under `tree`: the examples and
/// a built executable. Returns the checkout and the executable.
fn checkout(tree: &Tree) -> (PathBuf, PathBuf) {
    tree.touch("app/config/file-source.example.toml");
    let exe = tree.touch("app/target/release/auto-camera");
    (tree.0.join("app"), exe)
}

/// The command line `args` (after the program name).
fn cli(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("auto-camera").chain(args.iter().copied())).unwrap()
}

/// The operator's studio, as a launch without `--config` asks for it.
fn studio() -> &'static Path {
    Path::new(DEFAULT_CONFIG)
}

#[test]
fn a_working_folder_with_the_studio_or_the_examples_is_home() {
    let tree = Tree::new("home-here");
    let (app, exe) = checkout(&tree);
    // Started in the checkout: the examples are there.
    assert_eq!(find(Some(&app), Some(&exe), studio()), Home::Here);
    // A folder with a studio of its own, and no examples, stays the home
    // even when the executable belongs to a checkout elsewhere.
    tree.touch("church/config/show.toml");
    let church = tree.0.join("church");
    assert_eq!(find(Some(&church), Some(&exe), studio()), Home::Here);
    // The demo asks for its own file.
    let demo = Path::new(DEMO_CONFIG);
    assert_eq!(find(Some(&church), None, demo), Home::Unknown);
    tree.touch("church/config/demo.toml");
    assert_eq!(find(Some(&church), None, demo), Home::Here);
}

#[test]
fn elsewhere_the_nearest_folder_above_the_executable_with_the_examples_is_home() {
    let tree = Tree::new("home-above");
    let (app, exe) = checkout(&tree);
    let elsewhere = tree.dir("desktop");
    assert_eq!(
        find(Some(&elsewhere), Some(&exe), studio()),
        Home::Install(app.clone())
    );
    // A working folder that cannot be read is no home either.
    assert_eq!(find(None, Some(&exe), studio()), Home::Install(app.clone()));
    // The nearest wins: a checkout inside another folder that has examples
    // too is its own home.
    tree.touch("config/file-source.example.toml");
    assert_eq!(
        find(Some(&elsewhere), Some(&exe), studio()),
        Home::Install(app)
    );
    // An executable directly in a folder with the examples: that folder.
    let flat = tree.touch("flat/auto-camera");
    tree.touch("flat/config/file-source.example.toml");
    assert_eq!(
        find(Some(&elsewhere), Some(&flat), studio()),
        Home::Install(tree.0.join("flat"))
    );
}

#[test]
fn without_examples_anywhere_there_is_no_home() {
    let tree = Tree::new("home-none");
    let exe = tree.touch("bin/auto-camera");
    let elsewhere = tree.dir("desktop");
    assert_eq!(find(Some(&elsewhere), Some(&exe), studio()), Home::Unknown);
    assert_eq!(find(Some(&elsewhere), None, studio()), Home::Unknown);
    assert_eq!(find(None, None, studio()), Home::Unknown);
    // A folder named like the marker is not the marker, and the studio
    // beside the executable alone does not make a home: a studio is only
    // looked for in the working folder.
    tree.dir("bin/config/file-source.example.toml");
    tree.touch("config/show.toml");
    assert_eq!(find(Some(&elsewhere), Some(&exe), studio()), Home::Unknown);
}

/// A `go` that records where it was asked to move and succeeds.
fn recorder(moves: &RefCell<Vec<PathBuf>>) -> impl Fn(&Path) -> io::Result<()> + '_ {
    |dir| {
        moves.borrow_mut().push(dir.to_path_buf());
        Ok(())
    }
}

#[test]
fn a_launch_from_elsewhere_moves_home_and_keeps_its_paths_where_they_were_meant() {
    let tree = Tree::new("home-move");
    let (app, exe) = checkout(&tree);
    let elsewhere = tree.dir("desktop");
    let moves = RefCell::new(Vec::new());
    let absolute = tree.0.join("logs");
    let mut asked = cli(&[
        "--trace",
        "t.jsonl",
        "--record-detections",
        "passes/d.jsonl",
        "--save-show",
        "sunday.show.toml",
        "--log-dir",
        absolute.to_str().unwrap(),
    ]);
    let settled = settle_in(&mut asked, Some(&elsewhere), Some(&exe), &recorder(&moves));
    assert_eq!(*moves.borrow(), std::slice::from_ref(&app));
    assert_eq!(settled.lost, None);
    let note = settled.note.expect("the move is told");
    assert!(note.contains(&app.display().to_string()), "{note}");
    // What was relative to the folder the launch came from still names
    // the same files; what was absolute is as it was.
    assert_eq!(asked.trace, Some(elsewhere.join("t.jsonl")));
    assert_eq!(
        asked.record_detections,
        Some(elsewhere.join("passes/d.jsonl"))
    );
    assert_eq!(asked.save_show, Some(elsewhere.join("sunday.show.toml")));
    assert_eq!(asked.log_dir, Some(absolute));
    // The studio itself stays the relative default, read in the new
    // working folder.
    assert_eq!(asked.config_path(), PathBuf::from(DEFAULT_CONFIG));

    // A headless demo run moves the same way.
    let mut demo = cli(&["--demo", "--headless", "--record", "out.mp4"]);
    let settled = settle_in(&mut demo, Some(&elsewhere), Some(&exe), &recorder(&moves));
    assert_eq!(moves.borrow().len(), 2);
    assert!(settled.note.is_some() && settled.lost.is_none());
    assert_eq!(demo.record, Some(elsewhere.join("out.mp4")));
}

#[test]
fn a_launch_at_home_or_with_a_config_of_its_own_never_moves() {
    let tree = Tree::new("home-stay");
    let (app, exe) = checkout(&tree);
    let elsewhere = tree.dir("desktop");
    let moves = RefCell::new(Vec::new());
    // In the checkout.
    let mut plain = cli(&["--trace", "t.jsonl"]);
    let before = plain.clone();
    let settled = settle_in(&mut plain, Some(&app), Some(&exe), &recorder(&moves));
    assert_eq!(settled, Settled::default());
    assert_eq!(plain, before, "nothing on the command line changed");
    // With `--config`, wherever it is started: the file named is the
    // studio.
    let mut named = cli(&["--config", "mine.toml", "--trace", "t.jsonl"]);
    let before = named.clone();
    let settled = settle_in(&mut named, Some(&elsewhere), Some(&exe), &recorder(&moves));
    assert_eq!(settled, Settled::default());
    assert_eq!(named, before);
    // Listing the audio devices reads no studio at all.
    let mut list = cli(&["--list-audio-devices"]);
    let settled = settle_in(&mut list, Some(&elsewhere), Some(&exe), &recorder(&moves));
    assert_eq!(settled, Settled::default());
    assert!(moves.borrow().is_empty());
}

#[test]
fn without_a_home_the_launch_stays_and_the_window_is_told_what_is_missing() {
    let tree = Tree::new("home-lost");
    let exe = tree.touch("bin/auto-camera");
    let elsewhere = tree.dir("desktop");
    let moves = RefCell::new(Vec::new());
    let mut plain = cli(&["--trace", "t.jsonl"]);
    let before = plain.clone();
    let settled = settle_in(&mut plain, Some(&elsewhere), Some(&exe), &recorder(&moves));
    assert!(moves.borrow().is_empty());
    assert_eq!(plain, before);
    assert_eq!(settled.note, None);
    let lost = settled.lost.expect("the window is told");
    assert!(lost.starts_with(NOT_FOUND), "{lost}");
    let kept = elsewhere.join("config").display().to_string();
    assert!(lost.contains(&kept), "where a new studio goes: {lost}");
    assert!(lost.contains("launcher"), "the way back: {lost}");
    // Words for an operator: no file to edit, no command to run.
    let words = lost.replace(&kept, "");
    for word in ["toml", "--", "cd ", "edit"] {
        assert!(!words.contains(word), "{word:?} in {lost}");
    }
    // Without a readable working folder it still reads as a sentence.
    let settled = settle_in(&mut plain, None, None, &recorder(&moves));
    let lost = settled.lost.unwrap();
    assert!(
        lost.contains("the folder Auto Camera was started from"),
        "{lost}"
    );
}

#[test]
fn a_home_that_cannot_be_entered_is_said_and_the_launch_stays() {
    let tree = Tree::new("home-denied");
    let (app, exe) = checkout(&tree);
    let elsewhere = tree.dir("desktop");
    let denied = |_: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
    let mut plain = cli(&["--trace", "t.jsonl"]);
    let before = plain.clone();
    let settled = settle_in(&mut plain, Some(&elsewhere), Some(&exe), &denied);
    assert_eq!(plain, before, "its paths are still read where it is");
    let app = app.display().to_string();
    let note = settled.note.unwrap();
    assert!(
        note.starts_with("cannot work in") && note.contains(&app),
        "{note}"
    );
    let lost = settled.lost.unwrap();
    assert!(
        lost.starts_with("Auto Camera cannot open its own folder"),
        "{lost}"
    );
    assert!(lost.contains(&app), "{lost}");
}
