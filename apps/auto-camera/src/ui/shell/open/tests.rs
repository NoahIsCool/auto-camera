//! Tests of what a launch opens: the studio read with its show target, and
//! the studio file the window may change when nothing could be read.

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
