//! Tests of what the machine is asked: which detectors can run, with
//! reasons in plain words, and the audio device listing's refusal in a
//! build that has none. No test needs a model, a device or a camera.

use super::*;
use crate::setup::{SAM_EXAMPLE, TEMPLATE};
use crate::testing::temp_path;

#[test]
fn a_detector_that_cannot_run_says_what_is_missing_and_who_provides_it() {
    assert_eq!(owl_problem(true, None), Ok(()));
    let unbuilt = owl_problem(false, None).unwrap_err();
    assert!(unbuilt.contains("built without OWLv2"), "{unbuilt}");
    // The build is named first: its model files do not matter yet.
    assert_eq!(
        owl_problem(false, Some(Path::new("/m/d.onnx"))),
        Err(unbuilt)
    );
    let missing = owl_problem(true, Some(Path::new("/m/detector.onnx"))).unwrap_err();
    assert!(
        missing.contains("not installed (/m/detector.onnx is missing)"),
        "{missing}"
    );
    assert_eq!(sam_problem(None), Ok(()));
    let sam = sam_problem(Some(Path::new("/m/sam31-mlx"))).unwrap_err();
    assert!(
        sam.contains("SAM 3.1") && sam.contains("/m/sam31-mlx"),
        "{sam}"
    );
    for reason in [&missing, &sam, &owl_problem(false, None).unwrap_err()] {
        assert!(reason.contains("installer"), "{reason}");
        let lower = reason.to_lowercase();
        assert!(
            !lower.contains("toml") && !lower.contains("edit") && !lower.contains("--features"),
            "{reason}"
        );
    }
}

#[test]
fn each_detector_is_judged_by_the_table_settings_would_write() {
    let dir = temp_path("machine-detectors");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("studio.toml");
    // A studio without a detector, away from any models: neither can run,
    // and each says why. Nothing needs a detector to be off.
    let off = "[[sources]]\nid = \"a\"\nkind = \"file\"\npath = \"a.mp4\"\n";
    assert_eq!(detector_problem(off, &path), Ok(()));
    let found = detectors(off, &path);
    let owl = found.owl.clone().unwrap_err();
    // A copy built without OWLv2 says that; one built with it, here where
    // no model is, that its files are missing. Never the loader's words.
    let wanted = if cfg!(feature = "onnx") {
        "The OWLv2 model files are not installed ("
    } else {
        "This copy of Auto Camera was built without OWLv2."
    };
    assert!(owl.starts_with(wanted), "{owl}");
    let sam = found.sam.clone().unwrap_err();
    assert!(
        sam.starts_with("The SAM 3.1 files are not installed ("),
        "{sam}"
    );
    for reason in [&owl, &sam] {
        assert!(reason.contains("installer"), "{reason}");
    }
    assert_eq!(found.of(Detector::Off), Ok(()));
    assert_eq!(found.of(Detector::Synthetic), Ok(()));
    assert_eq!(found.of(Detector::Sam), Err(sam.as_str()));
    assert_eq!(found.of(Detector::Owl), Err(owl.as_str()));

    // A studio whose own SAM command is all there can run it: it is judged
    // by its own paths, which Settings would keep.
    for file in ["python", "server.py"] {
        std::fs::write(dir.join(file), "").unwrap();
    }
    std::fs::create_dir_all(dir.join("weights")).unwrap();
    let own = format!(
        "{off}\n[detector]\nkind = \"sidecar\"\ncommand = [\"./python\", \"./server.py\", \
         \"--model\", \"./weights\", \"--side\", \"672\"]\n"
    );
    assert_eq!(detector_problem(&own, &path), Ok(()));
    assert_eq!(detectors(&own, &path).sam, Ok(()));
    std::fs::remove_dir_all(dir.join("weights")).unwrap();
    let gone = detectors(&own, &path).sam.unwrap_err();
    assert!(gone.contains("weights is missing"), "{gone}");
    // The path is named whole, as a folder to look in, not as the file
    // spells it.
    let named = format!("({} is missing)", dir.join("weights").display());
    assert!(gone.contains(&named), "{gone}");
    assert!(!sam.contains(".."), "{sam}");

    // The examples as they are, here: OWLv2 needs its build or its files.
    let example = detector_problem(TEMPLATE, &path).unwrap_err();
    assert!(example.contains("OWLv2"), "{example}");
    assert!(detector_problem(SAM_EXAMPLE, &path).is_err());
    // A studio that does not load is not judged able to run anything.
    assert!(detector_problem("[[sources]\n", &path).is_err());
    assert!(detectors("[[sources]\n", &path).owl.is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_build_without_audio_device_support_says_so() {
    if SUPPORTED {
        return;
    }
    assert_eq!(list_audio_devices(), Err(Unlisted::Unsupported));
}
