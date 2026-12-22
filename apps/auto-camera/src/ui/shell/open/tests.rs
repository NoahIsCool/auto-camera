//! Tests of what a launch opens: the studio read with its show target,
//! the operator's saved show laid over it on a launch that named nothing,
//! and the studio file the window may change when nothing could be read.

use std::path::PathBuf;

use ac_engine::MonitorSettings;
use ac_sources::SourceConfig;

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

    /// Writes a small studio file (one test pattern) as `name` and returns
    /// its path.
    fn studio(&self, name: &str) -> PathBuf {
        let mut config = StudioConfig::with_source(
            "stage",
            SourceConfig::Synthetic {
                width: 160,
                height: 90,
                fps: 30.0,
                subjects: 0,
            },
        );
        config.output.width = 160;
        config.output.height = 90;
        config.monitors = MonitorSettings::disabled();
        self.write(name, &toml::to_string(&config).unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A launch that named `config`, as `--config` does.
fn named(config: &Path) -> Launch {
    Launch {
        config: config.to_owned(),
        demo: false,
        plain: false,
    }
}

/// A launch that named nothing, whose own studio is `config`.
fn plain(config: &Path) -> Launch {
    Launch {
        plain: true,
        ..named(config)
    }
}

/// Where the show of the studio file `studio` is saved by default, with
/// shows in `shows`.
fn saved_at(studio: &Path, shows: &Path) -> PathBuf {
    let found = load(&named(studio), None, Ok(shows.to_owned())).unwrap();
    found.show.unwrap().path
}

/// Writes at `path` a show over the studio file `studio`: one prompt, and
/// the director on Auto.
fn write_show(path: &Path, studio: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = format!(
        "show = 1\nstudio = {:?}\n\n[[queries]]\nname = \"Pastor\"\n\
         prompt = \"a pastor\"\n\n[director]\nmode = \"auto\"\n",
        studio.display().to_string()
    );
    std::fs::write(path, text).unwrap();
}

/// The names of the queries `found` opened with.
fn queries(found: &Found) -> Vec<&str> {
    let queries = &found.loaded.config.queries;
    queries.iter().map(|q| q.name.as_str()).collect()
}

#[test]
fn a_launch_that_named_nothing_opens_the_show_saved_for_its_studio() {
    let dir = Folder::new("open-saved");
    let path = dir.studio("hall.toml");
    let shows = dir.0.join("shows");
    // Nothing saved yet: the studio as its file has it, and nothing to say.
    let found = load(&plain(&path), None, Ok(shows.clone())).unwrap();
    assert_eq!(found.path, path);
    assert!(!found.loaded.show && found.notes.is_empty());
    assert!(queries(&found).is_empty());
    let show = found.show.unwrap().path;
    assert_eq!(show, saved_at(&path, &shows));

    // Saved: the show is laid over the studio, as --config on it would
    // open it, the window says so, and Save show writes back to it.
    write_show(&show, &path);
    let found = load(&plain(&path), None, Ok(shows.clone())).unwrap();
    assert_eq!(found.path, show);
    assert!(found.loaded.show);
    assert_eq!(queries(&found), ["Pastor"]);
    assert_eq!(found.notes, [SHOW_REOPENED]);
    let target = found.show.as_ref().unwrap();
    assert_eq!(target.path, show);
    assert!(show::same_file(&target.studio, &path));
    assert_eq!(target.base.queries.len(), 0, "the studio file's own");
    let as_config = load(&named(&show), None, Ok(shows)).unwrap();
    assert_eq!(found.loaded.config, as_config.loaded.config);
    // The file the window changes is the studio under the show.
    let file = Opened::found(found, false).file.unwrap();
    assert!(show::same_file(&file, &path), "{}", file.display());
}

#[test]
fn a_launch_that_named_its_config_or_its_show_file_opens_what_it_named() {
    let dir = Folder::new("open-saved-named");
    let path = dir.studio("hall.toml");
    let shows = dir.0.join("shows");
    write_show(&saved_at(&path, &shows), &path);
    // --config on the studio file: that file alone.
    let found = load(&named(&path), None, Ok(shows.clone())).unwrap();
    assert!(!found.loaded.show && found.notes.is_empty());
    assert!(queries(&found).is_empty());
    // --demo: the demo alone, whatever was saved under its name.
    let demo = Launch {
        demo: true,
        ..named(&path)
    };
    let found = load(&demo, None, Ok(shows.clone())).unwrap();
    assert!(!found.loaded.show && found.notes.is_empty());
    // --save-show names where this run's show goes: nothing else is
    // opened in its place.
    let asked = dir.0.join("sunday.show.toml");
    let found = load(&plain(&path), Some(&asked), Ok(shows)).unwrap();
    assert!(!found.loaded.show && found.notes.is_empty());
    assert_eq!(found.show.unwrap().path, asked);
}

#[test]
fn a_file_that_is_not_this_studios_show_is_left_alone_without_a_word() {
    let dir = Folder::new("open-saved-other");
    let path = dir.studio("hall.toml");
    let other = dir.studio("school.toml");
    let shows = dir.0.join("shows");
    let show = saved_at(&path, &shows);
    // The show of another studio file, under this one's name.
    write_show(&show, &other);
    let found = load(&plain(&path), None, Ok(shows.clone())).unwrap();
    assert_eq!(found.path, path);
    assert!(!found.loaded.show && found.notes.is_empty());
    assert!(queries(&found).is_empty());
    // A show that names no studio, and a file that is no show.
    for text in [
        "show = 1\n",
        "not = \"a show\"\n",
        "neither toml = = nor a show\n",
    ] {
        std::fs::write(&show, text).unwrap();
        let found = load(&plain(&path), None, Ok(shows.clone())).unwrap();
        assert!(!found.loaded.show && found.notes.is_empty(), "{text}");
        assert_eq!(
            std::fs::read_to_string(&show).unwrap(),
            text,
            "left as it is"
        );
    }
    // No folder for shows at all: the studio opens, and nothing is said
    // at the launch (Save show says it when it is pressed).
    let found = load(&plain(&path), None, Err("no home folder".into())).unwrap();
    assert!(found.notes.is_empty() && found.show.is_err());
}

#[test]
fn a_saved_show_that_does_not_open_is_left_out_with_the_reason() {
    let dir = Folder::new("open-saved-broken");
    let path = dir.studio("hall.toml");
    let shows = dir.0.join("shows");
    let show = saved_at(&path, &shows);
    std::fs::create_dir_all(&shows).unwrap();
    let studio = format!("studio = {:?}\n", path.display().to_string());
    // One a newer build wrote, and one whose prompt no longer passes the
    // checks every config meets.
    let newer = format!("show = 99\n{studio}");
    let unfit = format!("show = 1\n{studio}\n[[queries]]\nname = \"Pastor\"\nprompt = \"\"\n");
    for (text, reason) in [(newer, "newer"), (unfit, "prompt")] {
        std::fs::write(&show, &text).unwrap();
        let found = load(&plain(&path), None, Ok(shows.clone())).unwrap();
        // The studio opens as its own file has it, saving where it would.
        assert_eq!(found.path, path, "{text}");
        assert!(!found.loaded.show);
        assert!(queries(&found).is_empty());
        assert_eq!(found.show.as_ref().unwrap().path, show);
        // The window says so in its own plain sentence; the loader's
        // reason, which speaks of schemas and files, is for the log.
        assert_eq!(found.notes, [SHOW_LEFT_OUT]);
        let why = saved(found.show.as_ref().unwrap()).unwrap().unwrap_err();
        assert!(why.contains(reason), "{why}");
        assert_eq!(
            std::fs::read_to_string(&show).unwrap(),
            text,
            "left as it is"
        );
    }
}

#[test]
fn a_studio_file_is_read_with_the_show_it_saves_to() {
    let dir = Folder::new("open-load");
    let path = dir.studio("hall.toml");
    let shows = dir.0.join("shows");
    let found = load(&named(&path), None, Ok(shows.clone())).unwrap();
    assert_eq!(found.path, path);
    assert!(!found.loaded.show);
    assert_eq!(found.loaded.config.sources.len(), 1);
    // By default into the folder of shows, under the studio's name.
    let target = found.show.unwrap();
    assert_eq!(target.path.parent(), Some(shows.as_path()));
    assert!(show::same_file(&target.studio, &path));
    // With --save-show, there.
    let asked = dir.0.join("sunday.show.toml");
    let found = load(&named(&path), Some(&asked), Ok(shows)).unwrap();
    assert_eq!(found.show.unwrap().path, asked);
    // Without a folder for shows the studio opens all the same, and Save
    // show says why it cannot.
    let found = load(&named(&path), None, Err("no home folder".into())).unwrap();
    let why = found.show.unwrap_err();
    assert!(why.contains("no home folder"), "{why}");
    // The opened studio's file is the one the window changes.
    let opened = Opened::found(load(&named(&path), None, Err("-".into())).unwrap(), false);
    assert_eq!(opened.file, Ok(path));
}

#[test]
fn what_does_not_load_gives_the_loaders_error_and_changes_nothing() {
    let dir = Folder::new("open-load-fails");
    let missing = dir.0.join("gone.toml");
    let error = load(&named(&missing), None, Err("-".into())).unwrap_err();
    assert!(matches!(error, ConfigError::Io { .. }), "{error}");
    let spoilt = dir.write("spoilt.toml", "this is = = not a studio\n");
    let error = load(&named(&spoilt), None, Err("-".into())).unwrap_err();
    assert!(matches!(error, ConfigError::Parse { .. }), "{error}");
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn the_file_the_window_may_change_is_worked_out_from_the_launch_alone() {
    let dir = Folder::new("open-editable");
    // A studio file that does not load, or is not there, is itself the
    // file to repair or to make.
    let spoilt = dir.write("spoilt.toml", "this is = = not a studio\n");
    assert_eq!(editable(&named(&spoilt)), Ok(spoilt.clone()));
    let missing = dir.0.join("gone.toml");
    assert_eq!(editable(&named(&missing)), Ok(missing));
    // The demo is never changed, whatever its file is.
    let demo = Launch {
        demo: true,
        ..named(&spoilt)
    };
    assert_eq!(editable(&demo), Err(DEMO_LOCKED.to_owned()));
    // Nor is a JSON studio.
    let json = dir.write("hall.json", "{ not json");
    assert_eq!(editable(&named(&json)), Err(JSON_LOCKED.to_owned()));
}

#[test]
fn under_a_show_it_is_the_studio_file_the_show_names_never_the_show() {
    let dir = Folder::new("open-editable-show");
    // A show whose studio file is the one at fault: that file, taken from
    // the show's folder.
    let show = dir.write(
        "sunday.show.toml",
        "show = 1\nstudio = \"hall.toml\"\n\n[director]\nmode = \"auto\"\n",
    );
    assert_eq!(editable(&named(&show)), Ok(dir.0.join("hall.toml")));
    // A show over a JSON studio is as locked as that studio.
    let over_json = dir.write("json.show.toml", "show = 1\nstudio = \"hall.json\"\n");
    assert_eq!(editable(&named(&over_json)), Err(JSON_LOCKED.to_owned()));
    // A show that names no studio, or one this build cannot read (a newer
    // layout), gives the window nothing to change: it is never written
    // over as if it were a studio.
    let nameless = dir.write("nameless.show.toml", "show = 1\n");
    assert_eq!(editable(&named(&nameless)), Err(SHOW_LOCKED.to_owned()));
    let newer = dir.write("newer.show.toml", "show = 99\nstudio = \"hall.toml\"\n");
    assert_eq!(editable(&named(&newer)), Err(SHOW_LOCKED.to_owned()));
}
