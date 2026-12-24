//! Tests of the trouble card: the ways out each state of the studio file
//! gets, what the card says, and a studio file moved aside and back.

use std::path::{Path, PathBuf};

use ac_engine::StudioConfig;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::testing::temp_path;

/// A folder of its own for one test, removed when dropped.
struct Folder(PathBuf);

impl Folder {
    /// A new folder named after `name`.
    fn new(name: &str) -> Self {
        let dir = temp_path(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// Writes `text` to the file `name` in the folder and returns its
    /// path.
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The error of loading the studio file at `path`.
fn load_error(path: &Path) -> ConfigError {
    StudioConfig::load_with_warnings(path).expect_err("the file does not load")
}

/// The labels of the ways out the card of `trouble` draws, in the order
/// of [`ALL`].
fn buttons(trouble: &Trouble) -> Vec<&'static str> {
    let trouble = trouble.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_ui(move |ui| {
            trouble.show(ui);
        });
    h.run_steps(2);
    ALL.into_iter()
        .filter(|label| h.query_by_label(label).is_some())
        .collect()
}

/// Every way out's label.
const ALL: [&str; 4] = [header::SOURCES, header::SETTINGS, FRESH, TRY_AGAIN];

#[test]
fn the_ways_out_fit_the_studio_file() {
    let dir = Folder::new("trouble-ways");
    // A file that is a TOML document, whatever it says: both forms can
    // rewrite their parts, and it can be moved aside.
    let document = dir.write("document.toml", "[output]\nfps = 0\n");
    assert_eq!(
        Ways::of(&Ok(document)),
        Ways {
            sources: true,
            settings: true,
            fresh: true
        }
    );
    // Text that is no TOML: no form can open on it, a fresh studio can
    // take its place.
    let broken = dir.write("broken.toml", "this is = = not a studio\n");
    assert_eq!(
        Ways::of(&Ok(broken)),
        Ways {
            fresh: true,
            ..Ways::default()
        }
    );
    // Bytes that are no text at all are moved aside the same way.
    let binary = dir.0.join("binary.toml");
    std::fs::write(&binary, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    assert_eq!(
        Ways::of(&Ok(binary)),
        Ways {
            fresh: true,
            ..Ways::default()
        }
    );
    // No file: the picker makes one, and there is nothing to keep.
    assert_eq!(
        Ways::of(&Ok(dir.0.join("missing.toml"))),
        Ways {
            sources: true,
            ..Ways::default()
        }
    );
    // A studio the window may not change gets none of them.
    assert_eq!(Ways::of(&Err("locked".into())), Ways::default());
}

#[test]
fn a_file_that_is_not_a_studio_is_named_in_plain_words_with_the_loaders_reason() {
    let dir = Folder::new("trouble-parse");
    let path = dir.write("hall.toml", "this is = = not a studio\n");
    let file = Ok(path.clone());
    let trouble = Trouble::load(&load_error(&path), &file);
    assert_eq!(trouble.kind(), Kind::Config);
    assert_eq!(trouble.title(), NOT_OPENED);
    assert!(trouble.text.contains("cannot read"), "{}", trouble.text);
    assert!(trouble.text.contains("hall.toml"), "{}", trouble.text);
    assert!(trouble.detail().contains("cannot parse"), "{trouble:?}");
    assert_eq!(buttons(&trouble), [FRESH, TRY_AGAIN]);
    // No sentence of the card's own sends the operator to an editor or a
    // terminal.
    for line in trouble.advice().iter().chain([&trouble.text]) {
        for word in ["edit", "terminal", "command", "cp "] {
            assert!(!line.to_lowercase().contains(word), "{line}");
        }
    }
}

#[test]
fn the_reason_never_shows_a_stream_key_the_file_holds() {
    // The line that does not parse is the one with the stream address: a
    // parser quotes the line it stops on, and the loader takes the address
    // out of what it says before the card, or anything else, gets it.
    let dir = Folder::new("trouble-secret");
    let path = dir.write(
        "hall.toml",
        "[output]\nrtmp_url = \"rtmp://live.example/app/sk-secret-key\n",
    );
    let trouble = Trouble::load(&load_error(&path), &Ok(path));
    assert!(trouble.detail().contains("cannot parse"), "{trouble:?}");
    let shown = format!("{trouble:?} {:?}", trouble.advice());
    for secret in ["sk-secret-key", "live.example"] {
        assert!(!shown.contains(secret), "{secret} in {shown}");
    }
}

#[test]
fn a_missing_file_and_a_value_that_does_not_fit_get_their_own_words() {
    let dir = Folder::new("trouble-kinds");
    let missing = dir.0.join("gone.toml");
    let trouble = Trouble::load(&load_error(&missing), &Ok(missing.clone()));
    assert!(
        trouble.text.starts_with("There is no studio file at"),
        "{}",
        trouble.text
    );
    assert_eq!(buttons(&trouble), [header::SOURCES, TRY_AGAIN]);

    // A studio that parses but asks for an output no encoder makes.
    let unfit = dir.write(
        "unfit.toml",
        "schema = 1\n\n[[sources]]\nid = \"stage\"\nkind = \"synthetic\"\nwidth = 640\n\
         height = 360\nfps = 30\n\n[output]\nkeyframe_seconds = 30\n",
    );
    let error = load_error(&unfit);
    assert!(matches!(error, ConfigError::Invalid(_)), "{error}");
    let trouble = Trouble::load(&error, &Ok(unfit));
    assert!(
        trouble.text.contains("does not fit together"),
        "{}",
        trouble.text
    );
    assert!(trouble.detail().contains("keyframe_seconds"), "{trouble:?}");
    assert_eq!(buttons(&trouble), ALL);
}

#[test]
fn an_engine_that_did_not_start_keeps_every_way_out_and_a_locked_studio_only_another_try() {
    let dir = Folder::new("trouble-engine");
    let path = dir.write("hall.toml", "schema = 1\n");
    let trouble = Trouble::start("sidecar: program not found", &Ok(path));
    assert_eq!(trouble.kind(), Kind::Engine);
    assert_eq!(trouble.title(), NOT_STARTED);
    assert_eq!(trouble.detail(), "sidecar: program not found");
    assert_eq!(buttons(&trouble), ALL);

    let locked = Trouble::start("sidecar: program not found", &Err("It is the demo.".into()));
    assert_eq!(locked.ways(), Ways::default());
    assert_eq!(buttons(&locked), [TRY_AGAIN]);
    assert_eq!(locked.advice()[0], "It is the demo.");
}

#[test]
fn a_change_that_left_no_studio_running_names_both_reasons_and_keeps_every_way_out() {
    let dir = Folder::new("trouble-stopped");
    let file = Ok(dir.write("hall.toml", "[output]\nfps = 30\n"));
    let card = Trouble::stopped("the new one", "the old one", true, &file);
    assert_eq!(card.kind(), Kind::Engine);
    assert_eq!(card.title(), NOT_STARTED);
    assert_eq!(
        card.text,
        format!("{STOPPED} {FILE_AS_BEFORE} {SHOW_NOT_KEPT}")
    );
    assert_eq!(
        card.detail(),
        format!("{WITH_CHANGE}the new one\n{AS_BEFORE}the old one")
    );
    assert_eq!(buttons(&card), ALL);
    // A file that could not be put back is not said to be as it was: the
    // reason given for the change says what became of it.
    let unrestored = Trouble::stopped("the new one; and no", "the old one", false, &file);
    assert_eq!(unrestored.text, format!("{STOPPED} {SHOW_NOT_KEPT}"));
    assert!(unrestored.detail().contains("the new one; and no"));
    // The card's own words send nobody to a file or a command line.
    for word in ["edit", "command", "terminal", "toml"] {
        assert!(!card.text.to_lowercase().contains(word), "{word}");
    }
    // A studio the window cannot change still gets the reasons and Try
    // again.
    let locked = Trouble::stopped("a", "b", true, &Err("It is the demo.".into()));
    assert_eq!(buttons(&locked), [TRY_AGAIN]);
}

#[test]
fn another_try_that_changes_nothing_says_so_and_one_that_changes_something_does_not() {
    let file = Err("locked".to_owned());
    let before = Trouble::start("the detector did not start", &file);
    let mut same = Trouble::start("the detector did not start", &file);
    same.again(&before);
    assert_eq!(same.said.as_deref(), Some(STILL));
    // What a way out said the time before is not part of the comparison.
    let mut told = before.clone();
    told.say("Settings cannot open".into());
    let mut same = Trouble::start("the detector did not start", &file);
    same.again(&told);
    assert_eq!(same.said.as_deref(), Some(STILL));
    // A different reason is news, and reads as such.
    let mut other = Trouble::start("the sound did not start", &file);
    other.again(&before);
    assert_eq!(other.said, None);
}

#[test]
fn a_studio_file_is_moved_aside_to_a_free_name_and_back() {
    let dir = Folder::new("trouble-aside");
    let path = dir.write("show.toml", "first\n");
    let kept = set_aside(&path).unwrap().expect("a file was there");
    assert_eq!(kept, dir.0.join("show.kept.toml"));
    assert!(!path.exists());
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "first\n");
    // The next one does not write over the first.
    std::fs::write(&path, "second\n").unwrap();
    let again = set_aside(&path).unwrap().expect("a file was there");
    assert_eq!(again, dir.0.join("show.kept-2.toml"));
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "first\n");
    assert_eq!(std::fs::read_to_string(&again).unwrap(), "second\n");
    // Nothing there: nothing to keep, and no error.
    assert_eq!(set_aside(&path), Ok(None));
    // Back in its place, byte for byte.
    put_back(&again, &path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second\n");
    assert!(!again.exists());
    // A file in the way is never written over: the kept one stays, and
    // the error says where.
    let why = put_back(&kept, &path).unwrap_err();
    assert!(why.contains("is in the way"), "{why}");
    assert!(why.contains("show.kept.toml"), "{why}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second\n");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "first\n");
}

#[test]
fn a_file_without_an_extension_and_a_full_folder_are_handled() {
    let dir = Folder::new("trouble-aside-edge");
    let bare = dir.write("studio", "bare\n");
    let kept = set_aside(&bare).unwrap().unwrap();
    assert_eq!(kept, dir.0.join("studio.kept"));
    // Every name taken: the file stays where it is, and the error says
    // why.
    let path = dir.write("full.toml", "keep me\n");
    dir.write("full.kept.toml", "");
    for n in 2..=MAX_KEPT {
        dir.write(&format!("full.kept-{n}.toml"), "");
    }
    let why = set_aside(&path).unwrap_err();
    assert!(why.contains("already 99 kept copies"), "{why}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep me\n");
}
