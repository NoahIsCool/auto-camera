//! A keep-awake hold does not wait long for another program's start.
//!
//! # Theory
//!
//! The engine thread takes the hold, and that thread also composes every
//! frame. Programs are started one at a time (see `ac_proc`), so the
//! hold's own start can find another under way, and it must not keep the
//! engine for the ten seconds that other starts wait: after [`TURN`], a
//! twentieth of a second, it fails, and the engine tries again later.
//!
//! This is a test program of its own because it keeps every start of its
//! process waiting, which the tests of anything else that starts programs
//! must not meet.
//!
//! # Invariants
//!
//! * Nothing else is started in this test program.

#![cfg(unix)]

use std::io::ErrorKind;
use std::time::{Duration, Instant};

use ac_output::keep_awake::TURN;
use ac_output::{AwakeMode, Caffeinate, NotHeld};

#[test]
fn a_hold_gives_up_after_a_moment_of_another_programs_start() {
    let stand_in = Caffeinate::command("/bin/sh", ["-c", "exec sleep 60", "fake-caffeinate"]);
    // Another start is under way for as long as the closure runs: as far
    // as the hold can tell, the system has not finished it.
    let another = "/opt/tools/slow starter";
    let (refused, took) = ac_proc::alone(another, Duration::from_secs(20), || {
        let asked = Instant::now();
        let refused = stand_in.hold(AwakeMode::System).unwrap_err();
        (refused, asked.elapsed())
    })
    .expect("nothing else is started in this test program");
    assert!(took >= TURN, "it waited its moment: {took:?}");
    assert!(
        took < ac_proc::TURN / 10,
        "and nothing like the ten seconds that other starts wait: {took:?}"
    );
    assert!(refused.waited_for_a_turn(), "{refused:?}");
    let NotHeld::Spawn { source, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(source.kind(), ErrorKind::ResourceBusy, "{refused}");
    let said = refused.to_string();
    assert!(
        said.starts_with(
            "cannot start \"/bin/sh\": the start of another program \
             (\"/opt/tools/slow starter\") has not finished after "
        ),
        "{said}"
    );
    // One that is told to wait longer does, here for a start that ends
    // half a second later: it is taken, and not before that start is
    // over.
    let patient = stand_in.clone().waiting(Duration::from_secs(20));
    let (hold, taken, over) = std::thread::scope(|scope| {
        let (holder, over) = ac_proc::alone(another, Duration::from_secs(20), || {
            let holder = scope.spawn(|| {
                let hold = patient.hold(AwakeMode::System);
                (hold, Instant::now())
            });
            std::thread::sleep(Duration::from_millis(500));
            (holder, Instant::now())
        })
        .expect("the turn");
        let (hold, taken) = holder.join().expect("no panic");
        (hold, taken, over)
    });
    assert!(
        taken >= over,
        "taken {:?} before the other start was over",
        over.saturating_duration_since(taken)
    );
    let status = hold.expect("the hold").stop().expect("reaped");
    assert!(!status.success(), "killed: {status}");
    // With that start over, the hold is taken, and it ends when stopped.
    let hold = stand_in.hold(AwakeMode::System).expect("the hold");
    let status = hold.stop().expect("reaped");
    assert!(!status.success(), "killed: {status}");
}
