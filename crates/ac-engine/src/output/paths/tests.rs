//! Tests for the `~` expansion: which paths it changes, what a missing
//! home folder yields, and which environment values count as a home.

use super::*;

/// The home folder the tests expand to.
const HOME: &str = "/Users/ann";

/// `path` expanded with [`HOME`].
fn expanded(path: &str) -> PathBuf {
    expand_home(Path::new(path), Some(Path::new(HOME))).unwrap()
}

#[test]
fn a_leading_tilde_is_the_home_folder() {
    assert_eq!(
        expanded("~/Movies/show.mp4"),
        Path::new("/Users/ann/Movies/show.mp4")
    );
    assert_eq!(expanded("~/show.mp4"), Path::new("/Users/ann/show.mp4"));
    // A doubled separator is still one step.
    assert_eq!(
        expanded("~//Movies/show.mp4"),
        Path::new("/Users/ann/Movies/show.mp4")
    );
    // The bare sign is the home folder itself (which a recording then
    // refuses as a folder).
    assert_eq!(expanded("~"), Path::new(HOME));
    assert_eq!(expanded("~/"), Path::new(HOME));
}

#[test]
fn other_paths_are_left_as_they_are() {
    for path in [
        "/Volumes/Shows/show.mp4",
        "recordings/show.mp4",
        "show.mp4",
        "~ann/show.mp4",
        "~backup.mp4",
        "./~/show.mp4",
        "shows/~/show.mp4",
        "/~/show.mp4",
        "",
    ] {
        assert_eq!(expanded(path), Path::new(path), "{path}");
        // They need no home folder either.
        assert_eq!(expand_home(Path::new(path), None).unwrap(), Path::new(path));
    }
}

#[test]
fn a_tilde_without_a_known_home_is_an_error_in_plain_words() {
    for path in ["~", "~/show.mp4"] {
        let why = expand_home(Path::new(path), None).unwrap_err();
        assert!(why.contains("home folder is not known"), "{why}");
        assert!(why.contains("type the full path"), "{why}");
    }
}

#[test]
fn the_home_folder_is_an_absolute_home_or_userprofile() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        }
    };
    assert_eq!(
        home_from(env(&[("HOME", "/Users/ann")])),
        Some("/Users/ann".into())
    );
    assert_eq!(
        home_from(env(&[("HOME", "/Users/ann"), ("USERPROFILE", "/other")])),
        Some("/Users/ann".into()),
        "HOME first"
    );
    assert_eq!(
        home_from(env(&[("USERPROFILE", "/Users/ann")])),
        Some("/Users/ann".into())
    );
    // Empty or relative values are not a home folder.
    assert_eq!(home_from(env(&[("HOME", "")])), None);
    assert_eq!(home_from(env(&[("HOME", "ann")])), None);
    assert_eq!(
        home_from(env(&[("HOME", "ann"), ("USERPROFILE", "/Users/ann")])),
        Some("/Users/ann".into()),
        "a relative HOME is passed over"
    );
    assert_eq!(home_from(env(&[])), None);
}
