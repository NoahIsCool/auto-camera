//! Tests of the Settings panel's form, driven through its AccessKit tree
//! with canned audio listings: no audio device, model file or engine is
//! needed.

use std::path::PathBuf;

use ac_engine::EncoderSetting;
use ac_sources::AudioDevice;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use super::*;
use crate::setup::{Detector, Device, Output, Sound, Unlisted};
use crate::testing::temp_path;

/// A stream key no label, value or message may show.
const KEY: &str = "live_SECRETKEY123";

/// The reason OWLv2 is given for not running in these tests.
const NO_OWL: &str = "This copy of Auto Camera was built without OWLv2. Run the installer again \
                      to get one that has it.";

/// The reason SAM 3.1 is given for not running in these tests.
const NO_SAM: &str = "The SAM 3.1 files are not installed (/studio/models/sam3 is missing). The \
                      installer puts them there; run it again.";

/// A soundboard with eighteen channels, the default input, and a mono
/// microphone at CD rate.
fn two() -> AudioDevices {
    Ok(vec![
        AudioDevice {
            uid: "AppleUSBAudioEngine:board:1".into(),
            name: "Scarlett 18i20 USB".into(),
            input_channels: 18,
            sample_rate: 48_000,
            default_input: true,
        },
        AudioDevice {
            uid: "BuiltInMicrophoneDevice".into(),
            name: "MacBook Pro Microphone".into(),
            input_channels: 1,
            sample_rate: 44_100,
            default_input: false,
        },
    ])
}

/// Two interfaces of one model, which share a name.
fn twins() -> AudioDevices {
    let device = |uid: &str| AudioDevice {
        uid: uid.into(),
        name: "USB Audio CODEC".into(),
        input_channels: 2,
        sample_rate: 48_000,
        default_input: false,
    };
    Ok(vec![device("codec:left-rack"), device("codec:right-rack")])
}

/// A Mac with no audio input connected.
fn none() -> AudioDevices {
    Ok(Vec::new())
}

/// A copy of the app that cannot open audio devices.
fn unsupported() -> AudioDevices {
    Err(Unlisted::Unsupported)
}

/// A Mac whose audio system does not answer.
fn failing() -> AudioDevices {
    Err(Unlisted::Failed("the audio server is not running".into()))
}

/// What a plain studio file reads: no sound, no detector, the engine's
/// default output and no destination.
fn stored() -> Settings {
    Settings {
        sound: Sound::Silent,
        sound_delay_ms: 0,
        detector: Detector::Off,
        look_closer: true,
        output: Output {
            width: 1920,
            height: 1080,
            fps: 30,
            video_bitrate_kbps: 6000,
            encoder: EncoderSetting::Auto,
            stream: String::new(),
            recording: String::new(),
        },
    }
}

/// A machine that can run both detectors, in a studio that plays a video
/// file.
fn facts() -> Facts {
    Facts {
        detectors: Detectors {
            owl: Ok(()),
            sam: Ok(()),
        },
        video: true,
    }
}

/// The form and the last answer it gave.
struct Form {
    /// The form.
    panel: Panel,
    /// Its last answer.
    action: Option<Action>,
}

/// A harness on a panel opened on `now` with `facts`, listing with
/// `lister`, run until the listing has answered.
fn harness(now: Settings, facts: Facts, lister: Lister) -> Harness<'static, Form> {
    let panel = Panel::new(Path::new("config/show.toml"), now, facts, lister);
    let mut h = Harness::builder()
        .with_size(egui::vec2(700.0, 700.0))
        .build_ui_state(
            |ui, form: &mut Form| {
                if let Some(a) = form.panel.show(ui) {
                    form.action = Some(a);
                }
            },
            Form {
                panel,
                action: None,
            },
        );
    for _ in 0..200 {
        h.step();
        if !h.state().panel.listing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(2);
    h
}

/// Whether any node of the form shows `text`, as a label or as a value.
fn shows(h: &Harness<'_, Form>, text: &str) -> bool {
    h.query_all_by(|node| {
        node.label().is_some_and(|l| l.contains(text))
            || node.value().is_some_and(|v| v.contains(text))
    })
    .next()
    .is_some()
}

#[test]
fn apply_waits_for_a_change_and_gives_the_settings() {
    let mut h = harness(stored(), facts(), two);
    assert_eq!(h.state().panel.tab, Tab::Sound);
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    assert!(h.get_by_label(APPLY).accesskit_node().is_disabled());
    h.get_by_label(UNCHANGED);
    h.get_by_label("Detector").click();
    h.run_steps(2);
    h.get_by_label(detector::OWL).click();
    h.run_steps(2);
    assert!(!h.get_by_label(APPLY).accesskit_node().is_disabled());
    h.get_by_label(APPLY).click();
    h.run_steps(2);
    let wanted = Settings {
        detector: Detector::Owl,
        ..stored()
    };
    assert_eq!(h.state().action, Some(Action::Apply(wanted)));
    // Going back to what the file has is no change again.
    h.get_by_label(detector::OFF).click();
    h.run_steps(2);
    assert!(h.get_by_label(APPLY).accesskit_node().is_disabled());
    h.get_by_label(CANCEL).click();
    h.run_steps(2);
    assert_eq!(h.state().action, Some(Action::Cancel));
}

#[test]
fn a_detector_that_cannot_run_is_greyed_with_its_reason() {
    let facts = Facts {
        detectors: Detectors {
            owl: Err(NO_OWL.into()),
            sam: Err(NO_SAM.into()),
        },
        video: true,
    };
    let mut h = harness(stored(), facts.clone(), two);
    h.get_by_label("Detector").click();
    h.run_steps(2);
    assert!(h.get_by_label(detector::OWL).accesskit_node().is_disabled());
    assert!(h.get_by_label(detector::SAM).accesskit_node().is_disabled());
    assert!(!h.get_by_label(detector::OFF).accesskit_node().is_disabled());
    h.get_by_label(NO_OWL);
    h.get_by_label(NO_SAM);
    assert!(
        h.query_by_label(detector::SYNTHETIC).is_none(),
        "only a test-pattern studio has it"
    );
    // A greyed choice cannot be applied even if the form is made to hold it,
    // and the reason is named after its tab from another one.
    h.state_mut().panel.detector.choice = Detector::Sam;
    assert_eq!(h.state().panel.settings(), Err(NO_SAM.into()));
    h.state_mut().panel.tab = Tab::Output;
    assert_eq!(
        h.state().panel.settings(),
        Err(format!("Detector: {NO_SAM}"))
    );

    // The detector the studio already has can be kept, whatever runs here.
    let now = Settings {
        detector: Detector::Owl,
        ..stored()
    };
    let mut h = harness(now, facts, two);
    h.get_by_label("Detector").click();
    h.run_steps(2);
    assert!(!h.get_by_label(detector::OWL).accesskit_node().is_disabled());
    assert!(h.query_by_label(NO_OWL).is_none());
    assert_eq!(h.state().panel.detector.value(), Ok(Detector::Owl));
    h.get_by_label(detector::OFF).click();
    h.run_steps(2);
    assert_eq!(h.state().panel.detector.value(), Ok(Detector::Off));
}

#[test]
fn a_test_pattern_studio_keeps_its_own_detector_in_the_list() {
    let now = Settings {
        detector: Detector::Synthetic,
        ..stored()
    };
    let mut h = harness(now, facts(), two);
    h.get_by_label("Detector").click();
    h.run_steps(2);
    h.get_by_label(detector::SYNTHETIC);
    assert_eq!(h.state().panel.detector.value(), Ok(Detector::Synthetic));
}

/// Whether OWLv2's "look closer" switch is ticked, as the form shows it;
/// `None` when it is not shown.
fn look_closer_ticked(h: &Harness<'_, Form>) -> Option<bool> {
    let switch = h.query_by_label(detector::LOOK_CLOSER)?;
    let ticked = switch.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    Some(ticked)
}

#[test]
fn owl_offers_to_look_closer_and_no_other_detector_does() {
    let mut h = harness(stored(), facts(), two);
    h.get_by_label("Detector").click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), None, "no detector, no switch");
    // Chosen, OWLv2 shows it ticked: looking closer is on unless turned
    // off, and what it costs is said under it.
    h.get_by_label(detector::OWL).click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), Some(true));
    h.get_by_label(detector::LOOK_CLOSER_HINT);
    let owl = Settings {
        detector: Detector::Owl,
        ..stored()
    };
    assert!(owl.look_closer);
    assert_eq!(h.state().panel.settings(), Ok(owl.clone()));
    // Unticked, it is part of what Apply gives.
    h.get_by_label(detector::LOOK_CLOSER).click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), Some(false));
    let whole_only = Settings {
        look_closer: false,
        ..owl
    };
    assert_eq!(h.state().panel.settings(), Ok(whole_only.clone()));
    h.get_by_label(APPLY).click();
    h.run_steps(2);
    assert_eq!(h.state().action, Some(Action::Apply(whole_only.clone())));
    // SAM 3.1 has no such switch: it goes, and SAM is given as the studio
    // file reads a detector without one.
    h.get_by_label(detector::SAM).click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), None);
    let sam = Settings {
        detector: Detector::Sam,
        ..stored()
    };
    assert!(sam.look_closer);
    assert_eq!(h.state().panel.settings(), Ok(sam));
    // Back on OWLv2 the switch is as it was left.
    h.get_by_label(detector::OWL).click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), Some(false));
    assert_eq!(h.state().panel.settings(), Ok(whole_only));
    // And back on no detector nothing has changed, whatever the switch
    // last showed.
    h.get_by_label(detector::OFF).click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), None);
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    assert!(h.get_by_label(APPLY).accesskit_node().is_disabled());
}

#[test]
fn the_look_closer_switch_opens_as_the_studio_has_it_and_is_a_change_alone() {
    // A studio whose OWLv2 has it turned off opens unticked, on any tab.
    let now = Settings {
        detector: Detector::Owl,
        look_closer: false,
        ..stored()
    };
    let mut h = harness(now.clone(), facts(), two);
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    h.get_by_label("Detector").click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), Some(false));
    assert!(h.get_by_label(APPLY).accesskit_node().is_disabled());
    // Ticking it is a change by itself, and unticking it again is none.
    h.get_by_label(detector::LOOK_CLOSER).click();
    h.run_steps(2);
    let closer = Settings {
        look_closer: true,
        ..now.clone()
    };
    assert_eq!(h.state().panel.settings(), Ok(closer.clone()));
    assert!(!h.get_by_label(APPLY).accesskit_node().is_disabled());
    h.get_by_label(APPLY).click();
    h.run_steps(2);
    assert_eq!(h.state().action, Some(Action::Apply(closer)));
    h.get_by_label(detector::LOOK_CLOSER).click();
    h.run_steps(2);
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));

    // The studio's own OWLv2 keeps its switch on a machine that cannot run
    // OWLv2, as it can be kept there.
    let cannot = Facts {
        detectors: Detectors {
            owl: Err(NO_OWL.into()),
            sam: Ok(()),
        },
        video: true,
    };
    let mut h = harness(now.clone(), cannot, two);
    h.get_by_label("Detector").click();
    h.run_steps(2);
    assert_eq!(look_closer_ticked(&h), Some(false));
    h.get_by_label(detector::LOOK_CLOSER).click();
    h.run_steps(2);
    assert_eq!(h.state().panel.detector.value(), Ok(Detector::Owl));
    assert!(h.state().panel.settings().is_ok_and(|s| s.look_closer));

    // A studio on SAM 3.1 or the test pattern has no switch to show.
    for detector in [Detector::Sam, Detector::Synthetic] {
        let now = Settings {
            detector,
            ..stored()
        };
        let mut h = harness(now, facts(), two);
        h.get_by_label("Detector").click();
        h.run_steps(2);
        assert_eq!(look_closer_ticked(&h), None, "{detector:?}");
        assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    }
}

#[test]
fn a_device_is_picked_from_the_list_and_kept_by_its_uid() {
    let mut h = harness(stored(), facts(), two);
    h.get_by_label(sound::Kind::Device.label()).click();
    h.run_steps(2);
    h.get_by_label("18 channels · 48 kHz · default input");
    h.get_by_label("1 channel · 44.1 kHz");
    assert_eq!(h.state().panel.settings(), Err(sound::CHOOSE_DEVICE.into()));
    assert!(h.get_by_label(APPLY).accesskit_node().is_disabled());
    h.get_by_label("Scarlett 18i20 USB").click();
    h.run_steps(2);
    let board = |channels| {
        Ok(Sound::Device(Device {
            uid: "AppleUSBAudioEngine:board:1".into(),
            name: "Scarlett 18i20 USB".into(),
            channels,
        }))
    };
    assert_eq!(h.state().panel.sound.value(), board(None));
    // More than two channels: the two that make left and right are asked.
    h.get_by_label("Left is");
    h.state_mut().panel.sound.pick = Some((3, 4));
    assert_eq!(h.state().panel.sound.value(), board(Some((3, 4))));
    h.state_mut().panel.sound.pick = Some((7, 7));
    assert_eq!(h.state().panel.sound.value(), board(Some((7, 7))));
    // The first two are what a studio file means without a pick.
    h.state_mut().panel.sound.pick = Some((1, 2));
    assert_eq!(h.state().panel.sound.value(), board(None));
    for outside in [(19, 20), (0, 1)] {
        h.state_mut().panel.sound.pick = Some(outside);
        let why = h.state().panel.sound.value().unwrap_err();
        assert!(why.contains("Scarlett 18i20 USB has 18 channels"), "{why}");
    }
    // Another device starts from its own first channels, and a device with
    // one or two is not asked.
    h.get_by_label("MacBook Pro Microphone").click();
    h.run_steps(2);
    assert!(h.query_by_label("Left is").is_none());
    assert_eq!(
        h.state().panel.sound.value(),
        Ok(Sound::Device(Device {
            uid: "BuiltInMicrophoneDevice".into(),
            name: "MacBook Pro Microphone".into(),
            channels: None,
        }))
    );
    h.get_by_label(APPLY).click();
    h.run_steps(2);
    assert!(matches!(
        &h.state().action,
        Some(Action::Apply(Settings { sound: Sound::Device(d), .. })) if d.uid == "BuiltInMicrophoneDevice"
    ));
}

#[test]
fn the_studios_device_is_kept_as_it_is_even_when_unplugged() {
    let own = Device {
        uid: "old-board".into(),
        name: "FOH".into(),
        channels: Some((17, 18)),
    };
    let now = Settings {
        sound: Sound::Device(own.clone()),
        ..stored()
    };
    let mut h = harness(now.clone(), facts(), two);
    h.get_by_label("FOH");
    h.get_by_label("not connected");
    assert_eq!(
        h.state().panel.sound.value(),
        Ok(Sound::Device(own.clone()))
    );
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    // Picking another device and coming back gives the studio's again.
    h.get_by_label("Scarlett 18i20 USB").click();
    h.run_steps(2);
    assert!(h.state().panel.settings().is_ok());
    h.get_by_label("FOH").click();
    h.run_steps(2);
    assert_eq!(h.state().panel.sound.value(), Ok(Sound::Device(own)));

    // Connected, it is listed once, under macOS's name, and keeps the name
    // and the channels the studio gave it until the operator picks others.
    let own = Device {
        uid: "AppleUSBAudioEngine:board:1".into(),
        name: "FOH".into(),
        channels: Some((17, 18)),
    };
    let now = Settings {
        sound: Sound::Device(own.clone()),
        ..now
    };
    let mut h = harness(now, facts(), two);
    assert!(h.query_by_label("FOH").is_none());
    assert!(h.query_by_label("not connected").is_none());
    assert_eq!(
        h.state().panel.sound.value(),
        Ok(Sound::Device(own.clone()))
    );
    h.state_mut().panel.sound.pick = Some((1, 2));
    assert_eq!(
        h.state().panel.sound.value(),
        Ok(Sound::Device(Device {
            channels: None,
            ..own
        }))
    );
}

#[test]
fn devices_of_one_name_are_told_apart() {
    let mut h = harness(stored(), facts(), twins);
    h.get_by_label(sound::Kind::Device.label()).click();
    h.run_steps(2);
    h.get_by_label("2 channels · 48 kHz · codec:left-rack");
    h.get_by_label("2 channels · 48 kHz · codec:right-rack");
}

#[test]
fn a_list_that_cannot_be_made_says_why_instead_of_being_empty() {
    let mut h = harness(stored(), facts(), unsupported);
    h.get_by_label(sound::Kind::Device.label()).click();
    h.run_steps(2);
    h.get_by_label(sound::UNSUPPORTED);
    assert!(h.query_by_label(sound::NONE_FOUND).is_none());
    assert_eq!(h.state().panel.settings(), Err(sound::CHOOSE_DEVICE.into()));

    let mut h = harness(stored(), facts(), failing);
    h.get_by_label(sound::Kind::Device.label()).click();
    h.run_steps(2);
    h.get_by_label("macOS did not list the audio inputs: the audio server is not running");

    let mut h = harness(stored(), facts(), none);
    h.get_by_label(sound::Kind::Device.label()).click();
    h.run_steps(2);
    h.get_by_label(sound::NONE_FOUND);
    // Refresh lists again.
    h.get_by_label("Refresh").click();
    for _ in 0..200 {
        h.step();
        if !h.state().panel.listing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(2);
    h.get_by_label(sound::NONE_FOUND);
}

#[test]
fn an_audio_file_must_exist_and_a_dropped_one_is_taken() {
    let mut h = harness(stored(), facts(), two);
    h.get_by_label(sound::Kind::File.label()).click();
    h.run_steps(2);
    assert_eq!(h.state().panel.settings(), Err(sound::CHOOSE_FILE.into()));
    let feed = temp_path("settings-feed.wav");
    h.state_mut().panel.sound.path = format!("  {}  ", feed.display());
    let why = h.state().panel.settings().unwrap_err();
    assert!(why.starts_with("There is no file at"), "{why}");
    std::fs::write(&feed, b"not really audio").unwrap();
    assert_eq!(h.state().panel.sound.value(), Ok(Sound::File(feed.clone())));
    std::fs::remove_file(&feed).unwrap();

    // A file dropped on the window becomes the sound, from any tab.
    h.state_mut().panel.tab = Tab::Output;
    h.state_mut().panel.sound.kind = sound::Kind::Silent;
    h.input_mut().dropped_files.push(egui::DroppedFile {
        path: Some("/Music/walk-in.wav".into()),
        ..egui::DroppedFile::default()
    });
    h.run_steps(1);
    assert_eq!(h.state().panel.tab, Tab::Sound);
    assert_eq!(h.state().panel.sound.kind, sound::Kind::File);
    assert_eq!(h.state().panel.sound.path, "/Music/walk-in.wav");

    // The studio's own file is kept as it is, even when it is gone.
    let gone = PathBuf::from("/studio/../media/gone.wav");
    let now = Settings {
        sound: Sound::File(gone.clone()),
        ..stored()
    };
    let h = harness(now, facts(), two);
    assert_eq!(h.state().panel.sound.value(), Ok(Sound::File(gone)));
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
}

#[test]
fn the_videos_own_sound_needs_a_video_file() {
    let cameras = Facts {
        video: false,
        ..facts()
    };
    let mut h = harness(stored(), cameras.clone(), two);
    assert!(
        h.get_by_label(sound::Kind::Video.label())
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_label(sound::NO_VIDEO);
    h.state_mut().panel.sound.kind = sound::Kind::Video;
    assert_eq!(h.state().panel.settings(), Err(sound::NO_VIDEO.into()));

    // With a video file it is one click.
    let mut h = harness(stored(), facts(), two);
    assert!(h.query_by_label(sound::NO_VIDEO).is_none());
    h.get_by_label(sound::Kind::Video.label()).click();
    h.run_steps(2);
    assert_eq!(h.state().panel.sound.value(), Ok(Sound::Video));

    // A studio that has it keeps it.
    let now = Settings {
        sound: Sound::Video,
        ..stored()
    };
    let h = harness(now, cameras, two);
    assert_eq!(h.state().panel.sound.value(), Ok(Sound::Video));
}

#[test]
fn the_stream_address_is_checked_and_its_key_never_shown() {
    let mut h = harness(stored(), facts(), two);
    h.get_by_label("Output").click();
    h.run_steps(2);
    h.get_by_label("Picture size");
    for bad in [
        format!("https://ingest.example/app/{KEY}"),
        format!("rtmp://ingest.example/app/{KEY} extra"),
        "rtmp://".to_owned(),
    ] {
        h.state_mut().panel.output.stream = bad;
        h.run_steps(2);
        let why = h.state().panel.settings().unwrap_err();
        assert_eq!(why, output::STREAM_FORMAT);
        assert!(!shows(&h, KEY), "the key is drawn");
    }
    h.state_mut().panel.output.stream = format!("  rtmps://ingest.example/app/{KEY}\n");
    h.state_mut().panel.output.bitrate = 4500;
    h.state_mut().panel.output.size = (1280, 720);
    h.state_mut().panel.output.fps = 25;
    h.state_mut().panel.output.encoder = EncoderSetting::Libx264;
    h.run_steps(2);
    assert!(!shows(&h, KEY), "the key is drawn");
    h.get_by_label(APPLY).click();
    h.run_steps(2);
    let Some(Action::Apply(settings)) = h.state().action.clone() else {
        panic!("{:?}", h.state().action.is_some());
    };
    // Nor does anything that might be logged or printed by a failed check.
    let printed = format!("{:?} {:?}", h.state().panel, h.state().action);
    assert!(
        printed.contains("<hidden>") && !printed.contains(KEY),
        "{}",
        printed.len()
    );
    assert_eq!(
        settings.output,
        Output {
            width: 1280,
            height: 720,
            fps: 25,
            video_bitrate_kbps: 4500,
            encoder: EncoderSetting::Libx264,
            stream: format!("rtmps://ingest.example/app/{KEY}"),
            recording: String::new(),
        }
    );
    // A bitrate no encoder takes is refused in words.
    h.state_mut().panel.output.bitrate = 50;
    let why = h.state().panel.settings().unwrap_err();
    assert!(why.contains("between 100 and 100000 kbit/s"), "{why}");

    // A stored address is masked too, and is kept exactly when untouched.
    let now = Settings {
        output: Output {
            stream: format!("rtmp://ingest.example/app/{KEY}"),
            ..stored().output
        },
        ..stored()
    };
    let mut h = harness(now.clone(), facts(), two);
    h.get_by_label("Output").click();
    h.run_steps(2);
    assert!(!shows(&h, KEY), "the key is drawn");
    assert_eq!(h.state().panel.output.value(), Ok(now.output));
    // Emptied, the studio stops streaming by default.
    h.state_mut().panel.output.stream = "  ".into();
    assert_eq!(h.state().panel.output.value().unwrap().stream, "");
}

#[test]
fn a_recording_file_needs_a_file_name_not_a_free_one() {
    let dir = temp_path("settings-recordings");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness(stored(), facts(), two);
    h.state_mut().panel.tab = Tab::Output;
    let file = dir.join("show.mp4");
    h.state_mut().panel.output.recording = format!(" {} ", file.display());
    assert_eq!(
        h.state().panel.output.value().unwrap().recording,
        file.display().to_string()
    );
    // A recording that exists and a folder that does not are both fine:
    // the output records beside the one and makes the other.
    std::fs::write(&file, b"an earlier show").unwrap();
    assert!(h.state().panel.settings().is_ok());
    let deeper = dir.join("no-such/show.mp4");
    h.state_mut().panel.output.recording = deeper.display().to_string();
    assert_eq!(
        h.state().panel.output.value().unwrap().recording,
        deeper.display().to_string()
    );
    // A folder is not a recording.
    h.state_mut().panel.output.recording = dir.display().to_string();
    let why = h.state().panel.settings().unwrap_err();
    assert!(why.contains("is a folder"), "{why}");
    // A relative name is stored whole, so it means the same from anywhere.
    h.state_mut().panel.output.recording = "next-show.mp4".into();
    let stored_as = h.state().panel.output.value().unwrap().recording;
    assert!(
        Path::new(&stored_as).is_absolute() && stored_as.ends_with("next-show.mp4"),
        "{stored_as}"
    );

    // What the studio has is kept as it is, even where no recording could
    // be made now.
    let now = Settings {
        output: Output {
            recording: file.display().to_string(),
            ..stored().output
        },
        ..stored()
    };
    let h = harness(now.clone(), facts(), two);
    assert_eq!(h.state().panel.output.value(), Ok(now.output));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_recording_path_is_made_whole_and_presets_keep_the_studios_own_value() {
    let home = Path::new("/Users/op");
    assert_eq!(
        output::tidy("~/Movies/show.mp4", Some(home)),
        PathBuf::from("/Users/op/Movies/show.mp4")
    );
    // Without a home folder it is kept as typed, under the working folder.
    assert!(output::tidy("~/Movies/show.mp4", None).ends_with("~/Movies/show.mp4"));
    assert_eq!(
        output::tidy("/rec/a.mp4", Some(home)),
        PathBuf::from("/rec/a.mp4")
    );
    // A tilde elsewhere is part of a name.
    assert_eq!(
        output::tidy("/rec/~a.mp4", Some(home)),
        PathBuf::from("/rec/~a.mp4")
    );
    let sizes = crate::setup::SIZES;
    assert_eq!(output::offered(&sizes, (1920, 1080)), sizes.to_vec());
    assert_eq!(
        output::offered(&sizes, (640, 360)),
        vec![(1280, 720), (1920, 1080), (640, 360)]
    );
    assert_eq!(output::size_label((640, 360)), "640×360");
    assert_eq!(output::size_label((1280, 720)), "1280×720 (720p)");
}

#[test]
fn a_failed_apply_shows_why_and_keeps_cancel_only_over_a_studio() {
    let mut h = harness(stored(), facts(), two);
    h.state_mut()
        .panel
        .fail("the studio did not start: no detector".into(), true);
    h.run_steps(2);
    h.get_by_label("the studio did not start: no detector");
    h.get_by_label(CANCEL);
    h.state_mut().panel.fail("nothing runs".into(), false);
    h.run_steps(2);
    h.get_by_label("nothing runs");
    assert!(h.query_by_label(CANCEL).is_none());
}

#[test]
fn the_form_is_edited_while_it_holds_something_the_studio_file_does_not() {
    let mut h = harness(stored(), facts(), two);
    assert!(!h.state().panel.edited(), "as it opened");
    // Looking at another tab is nothing to lose.
    h.get_by_label("Output").click();
    h.run_steps(2);
    assert_eq!(h.state().panel.tab, Tab::Output);
    assert!(!h.state().panel.edited());
    // A change that could be applied is.
    h.state_mut().panel.output.fps = 25;
    assert!(h.state().panel.settings().is_ok());
    assert!(h.state().panel.edited());
    // So is a field that cannot be applied as it stands.
    h.state_mut().panel.output.fps = 30;
    h.state_mut().panel.output.stream = "not an address".into();
    assert!(h.state().panel.settings().is_err());
    assert!(h.state().panel.edited());
    // Put back as it was, nothing is unsaved; and an Apply that failed
    // changes nothing about that either way.
    h.state_mut().panel.output.stream = String::new();
    assert!(!h.state().panel.edited());
    h.state_mut()
        .panel
        .fail("the studio did not start".into(), true);
    assert!(!h.state().panel.edited());
}

/// The delay's field: the one number field of the Sound tab.
fn delay_field<'a>(h: &'a Harness<'_, Form>) -> egui_kittest::Node<'a> {
    h.query_all_by(|node| node.role() == egui::accesskit::Role::SpinButton)
        .next()
        .expect("the Sound tab has the delay's field")
}

#[test]
fn the_sound_delay_is_a_setting_of_its_own_on_the_sound_tab() {
    let now = Settings {
        sound: Sound::Video,
        ..stored()
    };
    let mut h = harness(now.clone(), facts(), two);
    h.get_by_label(delay::LABEL);
    h.get_by_label(delay::HINT);
    assert!(!delay_field(&h).accesskit_node().is_disabled());
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    // A delay is a change that Apply gives, and nothing else changes.
    h.state_mut().panel.delay.ms = 120;
    h.run_steps(2);
    assert!(h.state().panel.edited());
    h.get_by_label(APPLY).click();
    h.run_steps(2);
    let wanted = Settings {
        sound_delay_ms: 120,
        ..now.clone()
    };
    assert_eq!(h.state().action, Some(Action::Apply(wanted)));
    // Below zero is the picture later, and as good a value.
    h.state_mut().panel.delay.ms = -40;
    h.run_steps(2);
    assert_eq!(
        h.state().panel.settings().map(|s| s.sound_delay_ms),
        Ok(-40)
    );
    // Back at what the file reads, nothing has changed.
    h.state_mut().panel.delay.ms = 0;
    h.run_steps(2);
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    assert!(!h.state().panel.edited());
}

/// Sets the delay's field to `value` as an assistive tool does, which the
/// field does not hold to its range, or steps it (`value` `None`) up by
/// one as its arrow key does.
fn set_delay(h: &Harness<'_, Form>, value: Option<f64>) {
    use egui::accesskit::{Action, ActionData, ActionRequest};
    let (target_node, target_tree) = delay_field(h).accesskit_node().locate();
    h.event(egui::Event::AccessKitActionRequest(ActionRequest {
        action: value.map_or(Action::Increment, |_| Action::SetValue),
        target_node,
        target_tree,
        data: value.map(ActionData::NumericValue),
    }));
}

#[test]
fn a_delay_the_operator_sets_is_held_to_what_the_engine_takes() {
    let now = Settings {
        sound: Sound::Video,
        ..stored()
    };
    let mut h = harness(now, facts(), two);
    let held = |h: &Harness<'_, Form>| {
        let form = h.state().panel.delay;
        assert_eq!(form.value(), form.ms, "the field shows what Apply gives");
        h.state().panel.settings().map(|s| s.sound_delay_ms)
    };
    for (set, kept) in [
        (9999.0, 2000),
        (-9999.0, -500),
        (2000.0, 2000),
        (-500.0, -500),
        (120.0, 120),
    ] {
        set_delay(&h, Some(set));
        h.run_steps(2);
        assert_eq!(held(&h), Ok(kept), "set to {set}");
    }
    // Stepped up at the top of the range, it stays there.
    set_delay(&h, Some(1999.0));
    h.run_steps(2);
    for _ in 0..3 {
        set_delay(&h, None);
        h.run_steps(2);
    }
    assert_eq!(held(&h), Ok(2000));
    // And a number put into the form any other way is held to it too.
    h.state_mut().panel.delay.ms = i32::MAX;
    assert_eq!(h.state().panel.delay.value(), 2000);
    h.state_mut().panel.delay.ms = i32::MIN;
    assert_eq!(h.state().panel.delay.value(), -500);
}

#[test]
fn the_sound_delay_is_greyed_while_the_studio_has_no_sound() {
    let mut h = harness(stored(), facts(), two);
    h.get_by_label(delay::NO_SOUND);
    assert!(h.query_by_label(delay::HINT).is_none());
    assert!(delay_field(&h).accesskit_node().is_disabled());
    // Choosing a sound brings the field to life.
    h.get_by_label(sound::Kind::Video.label()).click();
    h.run_steps(2);
    h.get_by_label(delay::HINT);
    assert!(!delay_field(&h).accesskit_node().is_disabled());
}

#[test]
fn a_delay_from_a_file_written_by_hand_is_not_changed_by_being_shown() {
    // Beyond what the engine takes: the engine says so when the studio
    // loads, and the form must not quietly turn it into another number.
    let now = Settings {
        sound: Sound::Video,
        sound_delay_ms: 5000,
        ..stored()
    };
    let mut h = harness(now, facts(), two);
    h.run_steps(4);
    assert_eq!(h.state().panel.delay.value(), 5000);
    assert_eq!(h.state().panel.settings(), Err(UNCHANGED.into()));
    // Once the operator sets a number, it is one the engine takes.
    set_delay(&h, Some(4999.0));
    h.run_steps(2);
    assert_eq!(h.state().panel.delay.value(), 2000);
    assert_eq!(
        h.state().panel.settings().map(|s| s.sound_delay_ms),
        Ok(2000)
    );
}
