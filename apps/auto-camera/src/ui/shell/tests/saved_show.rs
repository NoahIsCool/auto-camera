//! Tests of the saved show coming back: what Save show wrote is open again
//! on the next launch that names nothing, said once, and saved back to the
//! same file.

use std::time::Instant;

use super::*;
use crate::ui::save::SAVE_SHOW;
use crate::ui::shell::open::SHOW_REOPENED;

/// The setup of a launch that named nothing, whose own studio is `path`,
/// in `dir`.
fn own(dir: &Path, path: &Path) -> Setup {
    Setup {
        launch: Launch {
            plain: true,
            ..named(dir, path).launch
        },
        ..setup(dir)
    }
}

/// A window on what `setup`'s launch opens, as the app opens it.
fn launch(setup: Setup) -> Harness<'static, Shell> {
    let found = load(&setup.launch, None, setup.shows.clone()).unwrap();
    let start = Start::Studio(Box::new(Opened::found(found, false)));
    let mut h = harness(Shell::new(start, setup, QuitSignal::new()));
    h.run_steps(2);
    h
}

/// Presses Save show and draws frames until the window says where the
/// show went; returns that file.
fn save_show(h: &mut Harness<'_, Shell>) -> PathBuf {
    let target = h.state().studio.as_ref().unwrap().parts.show.clone();
    let path = target.expect("a place to save shows").path;
    h.get_by_label(SAVE_SHOW).click();
    let saved = format!("show saved to {}", path.display());
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.query_by_label_contains(&saved).is_none() {
        assert!(
            Instant::now() < deadline,
            "no notice that the show was saved"
        );
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(5));
    }
    path
}

/// The names of the running studio's queries, its director's mode and its
/// transition.
fn built(h: &mut Harness<'_, Shell>) -> (Vec<String>, DirectorMode, TransitionKind) {
    let snap = app(h).handle().snapshot();
    (
        snap.queries.iter().map(|q| q.name.clone()).collect(),
        snap.director.mode,
        snap.switcher.transition.kind,
    )
}

#[test]
fn what_save_show_saved_is_back_on_the_next_launch_and_said_once() {
    let dir = Folder::new("shell-saved-show");
    let path = studio_file(&dir.0);
    // The first launch: nothing was saved, nothing is said.
    let mut h = launch(own(&dir.0, &path));
    assert!(h.query_by_label_contains(SHOW_REOPENED).is_none());
    operate(&mut h);
    operated(&mut h);
    let show = save_show(&mut h);
    assert!(show.starts_with(dir.0.join("shows")), "{}", show.display());
    h.state_mut().shutdown();
    drop(h);
    let studio_text = std::fs::read_to_string(&path).unwrap();
    assert!(
        !studio_text.contains("Drummer"),
        "the studio file is its own"
    );

    // The next day: the same launch opens what was saved, and says so.
    let mut h = launch(own(&dir.0, &path));
    h.get_by_label_contains(SHOW_REOPENED);
    assert_eq!(
        built(&mut h),
        (
            vec!["Speaker".to_owned(), "Drummer".to_owned()],
            DirectorMode::Auto,
            TransitionKind::Dip
        )
    );
    assert_eq!(h.state().title(), "Auto Camera · stage");
    // Sources and Settings still write the studio file, not the show.
    let file = h.state().file.clone().unwrap();
    assert!(crate::show::same_file(&file, &path), "{}", file.display());
    // Said once: the notice goes like any other, and no frame raises it
    // again.
    let steps = (crate::ui::notices::NOTICE_FOR.as_secs_f64() / 0.25) as usize;
    h.run_steps(steps + 2);
    assert!(h.query_by_label_contains(SHOW_REOPENED).is_none());
    // Save show writes back to the file that was opened.
    assert_eq!(save_show(&mut h), show);

    // A change of settings restarts the studio with what was built, as
    // ever, and still saves to that file.
    let mut wanted = setup::current_settings(&studio_text, &dir.0);
    wanted.output.fps = 25;
    let ctx = h.ctx.clone();
    h.state_mut().open(&Change::Settings(wanted), &ctx).unwrap();
    h.run_steps(2);
    assert_eq!(built(&mut h).0, ["Speaker", "Drummer"]);
    let target = h.state().studio.as_ref().unwrap().parts.show.clone();
    assert_eq!(target.unwrap().path, show);
    h.state_mut().shutdown();
    drop(h);

    // A launch that names the studio file opens that file alone.
    let mut h = launch(named(&dir.0, &path));
    assert!(h.query_by_label_contains(SHOW_REOPENED).is_none());
    assert_eq!(built(&mut h).0, ["Speaker"]);
    h.state_mut().shutdown();
}

#[test]
fn the_saved_show_comes_back_over_a_studio_repaired_from_the_card() {
    let dir = Folder::new("shell-saved-show-repaired");
    let path = studio_file(&dir.0);
    let mut h = launch(own(&dir.0, &path));
    operate(&mut h);
    operated(&mut h);
    save_show(&mut h);
    h.state_mut().shutdown();
    drop(h);
    // Since then the studio asks for a detector that cannot start here.
    trouble::ask_for_sam(&path, &dir.0);
    let mut h = launch(own(&dir.0, &path));
    assert!(!h.state().running());
    h.get_by_label(crate::ui::shell::trouble::NOT_STARTED);
    h.get_by_label(header::SETTINGS).click();
    h.run_steps(3);
    h.state_mut().settings.as_mut().unwrap().detector.choice = Detector::Off;
    h.run_steps(2);
    h.get_by_label(settings::APPLY).click();
    h.run_steps(2);
    assert!(h.state().running(), "{:?}", h.state());
    // What the operator saved is there, and the window says so.
    assert_eq!(built(&mut h).0, ["Speaker", "Drummer"]);
    h.get_by_label_contains(SHOW_REOPENED);
    h.state_mut().shutdown();
}
