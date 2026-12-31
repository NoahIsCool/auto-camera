//! The recording's name and reservation against a scratch folder: names
//! of the series, folders made on the way, existing files of every kind
//! left alone, and the errors an operator can meet, in their words.

use super::*;

/// A fresh, empty folder for one test, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// The folder for the test called `name`.
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ac-output-record-path-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The path of `name` in the folder.
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    /// Removes the folder and everything in it.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The message of a refused reservation.
fn refusal(result: Result<PathBuf, OutputError>) -> String {
    match result {
        Err(OutputError::Recording(message)) => message,
        other => panic!("not refused as a recording problem: {other:?}"),
    }
}

#[test]
fn the_series_numbers_before_the_extension() {
    let name = |path: &str, n| numbered(Path::new(path), n);
    assert_eq!(name("show.mp4", 1), Path::new("show.mp4"));
    assert_eq!(name("show.mp4", 2), Path::new("show-2.mp4"));
    assert_eq!(name("/rec/show.mp4", 10), Path::new("/rec/show-10.mp4"));
    assert_eq!(
        name("rec/a.b c.final.mp4", 3),
        Path::new("rec/a.b c.final-3.mp4")
    );
    // Without an extension, and for a dot file, the number comes last.
    assert_eq!(name("notes", 3), Path::new("notes-3"));
    assert_eq!(name(".hidden", 2), Path::new(".hidden-2"));
    // A number already in the name is part of the name.
    assert_eq!(name("show-2.mp4", 2), Path::new("show-2-2.mp4"));
    // No number below 2, and nothing to number without a file name.
    assert_eq!(name("show.mp4", 0), Path::new("show.mp4"));
    assert_eq!(name("/", 2), Path::new("/"));
    assert_eq!(name("", 2), Path::new(""));
}

#[test]
fn a_bare_file_name_has_no_folder_to_create() {
    assert_eq!(folder_of(Path::new("show.mp4")), None);
    assert_eq!(folder_of(Path::new("rec/show.mp4")), Some(Path::new("rec")));
    assert_eq!(folder_of(Path::new("/show.mp4")), Some(Path::new("/")));
}

#[test]
fn a_free_name_is_taken_as_an_empty_file_and_its_folders_are_made() {
    let scratch = Scratch::new("free");
    let wanted = scratch.path("shows/2026/show.mp4");
    assert_eq!(reserve(&wanted).unwrap(), wanted);
    assert_eq!(std::fs::read(&wanted).unwrap(), b"");
    assert!(scratch.path("shows/2026").is_dir());
}

#[test]
fn a_taken_name_is_never_written_and_the_next_free_one_is_used() {
    let scratch = Scratch::new("taken");
    let wanted = scratch.path("show.mp4");
    std::fs::write(&wanted, b"yesterday's service").unwrap();
    let second = reserve(&wanted).unwrap();
    assert_eq!(second, scratch.path("show-2.mp4"));
    // A reservation is taken too, recorded into or not.
    let third = reserve(&wanted).unwrap();
    assert_eq!(third, scratch.path("show-3.mp4"));
    assert_eq!(std::fs::read(&wanted).unwrap(), b"yesterday's service");
    assert_eq!(std::fs::read(&second).unwrap(), b"");
    // A name given back is the first free one again.
    std::fs::write(&third, b"today").unwrap();
    discard_if_empty(&second);
    discard_if_empty(&third);
    assert!(!second.exists() && third.exists());
    assert_eq!(reserve(&wanted).unwrap(), second);
    assert_eq!(std::fs::read(&third).unwrap(), b"today");
}

#[test]
fn a_folder_is_not_a_recording() {
    let scratch = Scratch::new("folder");
    let message = refusal(reserve(&scratch.0));
    assert!(message.contains("is a folder"), "{message}");
    assert!(message.contains("show.mp4"), "{message}");
    // Written as a folder, it is one, and nothing is made of it.
    let written = PathBuf::from(format!("{}/new/", scratch.0.display()));
    let message = refusal(reserve(&written));
    assert!(message.contains("is a folder"), "{message}");
    assert!(!scratch.path("new").exists());
    assert!(!scratch.path("new-2").exists());
}

#[test]
fn a_folder_or_file_that_cannot_be_made_is_an_error_in_plain_words() {
    let scratch = Scratch::new("unusable");
    // A file where a folder would have to be.
    let blocker = scratch.path("blocker");
    std::fs::write(&blocker, b"in the way").unwrap();
    let message = refusal(reserve(&blocker.join("rec/show.mp4")));
    assert!(
        message.starts_with("cannot create the folder ") && message.contains("for the recording: "),
        "{message}"
    );
    assert!(!message.contains("os error"), "{message}");
    assert_eq!(std::fs::read(&blocker).unwrap(), b"in the way");
    // A name the file system does not take.
    let long = scratch.path(&format!("{}.mp4", "x".repeat(300)));
    let message = refusal(reserve(&long));
    assert!(
        message.starts_with("cannot create the recording "),
        "{message}"
    );
    assert!(!message.contains("os error"), "{message}");
}

#[test]
fn a_series_that_is_all_taken_is_an_error() {
    let scratch = Scratch::new("full");
    let wanted = scratch.path("show.mp4");
    for n in 1..=3 {
        std::fs::write(numbered(&wanted, n), b"kept").unwrap();
    }
    let message = refusal(reserve_within(&wanted, 3));
    assert!(message.contains("all exist already"), "{message}");
    assert_eq!(reserve_within(&wanted, 4).unwrap(), numbered(&wanted, 4));
    for n in 1..=3 {
        assert_eq!(std::fs::read(numbered(&wanted, n)).unwrap(), b"kept");
    }
}

#[cfg(unix)]
#[test]
fn a_link_to_nowhere_is_taken_too() {
    let scratch = Scratch::new("link");
    let wanted = scratch.path("show.mp4");
    let target = scratch.path("elsewhere.mp4");
    std::os::unix::fs::symlink(&target, &wanted).unwrap();
    assert_eq!(reserve(&wanted).unwrap(), scratch.path("show-2.mp4"));
    assert!(!target.exists(), "written through the link");
    // Nor is a link ever discarded.
    assert!(!discard_if_empty(&wanted));
    assert!(wanted.symlink_metadata().is_ok());
}

#[test]
fn only_an_empty_file_is_discarded() {
    let scratch = Scratch::new("discard");
    let empty = scratch.path("empty.mp4");
    let full = scratch.path("full.mp4");
    std::fs::write(&empty, b"").unwrap();
    std::fs::write(&full, b"a recording").unwrap();
    std::fs::create_dir(scratch.path("folder")).unwrap();
    // It says what it found: only the empty file held nothing.
    assert!(discard_if_empty(&empty));
    assert!(!discard_if_empty(&full));
    assert!(!discard_if_empty(&scratch.path("folder")));
    assert!(!discard_if_empty(&scratch.path("never-there.mp4")));
    assert!(!empty.exists());
    assert_eq!(std::fs::read(&full).unwrap(), b"a recording");
    assert!(scratch.path("folder").is_dir());
}

#[test]
fn io_errors_lose_their_number_and_read_plainly() {
    // ENOSPC is 28 on Linux and macOS alike.
    #[cfg(unix)]
    assert_eq!(
        io_reason(&io::Error::from_raw_os_error(28)),
        "the disk is full"
    );
    assert_eq!(io_reason(&io::Error::other("odd (os error 5) text")), "odd");
    assert_eq!(io_reason(&io::Error::other("no number")), "no number");
}
