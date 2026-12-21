//! Tests of the built-in person words: the list's own invariants, the nouns
//! of a service, a concert, a talk and a play, and the line between a
//! plural (people) and a group (a thing).

use std::collections::HashSet;

use super::PERSON_WORDS;
use crate::prompt::words::{phrase_key, phrase_words};
use crate::{Basis, Lexicon, ParsedPrompt, ShotSize, parse_prompt};

/// Parses `text` with the built-in lexicon.
fn parse(text: &str) -> ParsedPrompt {
    parse_prompt(text, &Lexicon::builtin())
}

/// The basis the built-in lexicon gives `text`.
fn basis(text: &str) -> Basis {
    parse(text).basis
}

/// The regular plural of `word`, which the parser undoes: "es" after a
/// sibilant, else "s".
fn plural(word: &str) -> String {
    let sibilant = ["s", "x", "ch", "sh"].iter().any(|end| word.ends_with(end));
    format!("{word}{}", if sibilant { "es" } else { "s" })
}

#[test]
fn the_builtin_lexicon_holds_the_list() {
    let lexicon = Lexicon::builtin();
    assert_eq!(lexicon.person_words, PERSON_WORDS);
    assert_eq!(lexicon.validate(), Ok(()));
}

#[test]
fn every_entry_is_one_lowercase_word() {
    for word in PERSON_WORDS {
        assert_eq!(phrase_words(word), [word.to_string()], "{word}");
        assert_eq!(phrase_key(word), *word, "{word}");
        assert!(word.chars().all(|c| c.is_ascii_lowercase()), "{word}");
    }
}

#[test]
fn no_entry_is_a_repeat_a_role_or_a_shot_word() {
    let lexicon = Lexicon::builtin();
    let mut listed = HashSet::new();
    for word in PERSON_WORDS {
        assert!(listed.insert(*word), "{word} is listed twice");
    }
    for word in PERSON_WORDS {
        // The parser undoes a regular plural, so listing one adds nothing.
        let plural = plural(word);
        assert!(!listed.contains(plural.as_str()), "{plural} is a plural");
    }
    for role in &lexicon.roles {
        let key = phrase_key(&role.word);
        assert!(!listed.contains(key.as_str()), "{key} is a role word");
    }
    for shot in &lexicon.shots {
        let key = phrase_key(&shot.phrase);
        assert!(!listed.contains(key.as_str()), "{key} is a shot word");
    }
}

#[test]
fn every_entry_and_its_plural_names_a_person() {
    for word in PERSON_WORDS {
        let plural = plural(word);
        for text in [
            (*word).to_string(),
            format!("the {word}"),
            plural.clone(),
            format!("two {plural}"),
        ] {
            let p = parse(&text);
            assert_eq!(p.basis, Basis::Person, "{text:?}");
            // A person word is sent as typed and is no shot word.
            assert_eq!(p.model_phrase, text, "{text:?}");
            assert!(p.shots.is_empty() && p.warnings.is_empty(), "{text:?}");
        }
        let p = parse(&format!("{word} close-up"));
        assert_eq!(p.model_phrase, *word);
        assert_eq!(p.shots, [ShotSize::Close], "{word}");
        assert_eq!(p.basis, Basis::Person, "{word}");
        assert!(p.warnings.is_empty(), "{word}: {:?}", p.warnings);
    }
}

#[test]
fn the_people_of_a_service_a_concert_a_talk_and_a_play_are_people() {
    for text in [
        // A concert.
        "singer",
        "vocalist",
        "drummer",
        "guitarist",
        "bassist",
        "pianist",
        "keyboardist",
        "organist",
        "violinist",
        "cellist",
        "saxophonist",
        "trumpeter",
        "musician",
        "conductor",
        "soloist",
        "DJ",
        "MC",
        // A service.
        "pastor",
        "preacher",
        "priest",
        "minister",
        "worship leader",
        "reader",
        "bride",
        "groom",
        // A talk.
        "speaker",
        "host",
        "presenter",
        "lecturer",
        "teacher",
        "professor",
        "panelist",
        "moderator",
        "interviewer",
        "guest",
        // A play or a show.
        "dancer",
        "actor",
        "actress",
        "comedian",
        "performer",
        "player",
        // Anyone.
        "child",
        "kid",
        "boy",
        "girl",
        "man",
        "woman",
        "lady",
        "guy",
    ] {
        assert_eq!(basis(text), Basis::Person, "{text:?}");
        let framed = format!("the {text} close-up");
        assert_eq!(basis(&framed), Basis::Person, "{framed:?}");
    }
}

#[test]
fn roles_are_read_inside_ordinary_prompts() {
    use ShotSize::{Close, Full, Medium, MediumClose};
    let rows: &[(&str, &str, &[ShotSize])] = &[
        ("host close-up", "host", &[Close]),
        ("MC medium", "MC", &[Medium]),
        ("DJ wide", "DJ", &[Full]),
        (
            "worship leader upper body",
            "worship leader",
            &[Medium, MediumClose],
        ),
        ("close-up of the bride", "the bride", &[Close]),
        (
            "the minister's upper body",
            "the minister",
            &[Medium, MediumClose],
        ),
        ("lead actress cu", "lead actress", &[Close]),
        ("the bride's father", "the bride's father", &[]),
        ("first violinist", "first violinist", &[]),
        ("choir member", "choir member", &[]),
        (
            "guest speaker at the lectern",
            "guest speaker at the lectern",
            &[],
        ),
        ("the dancers on the left", "the dancers on the left", &[]),
    ];
    for (text, phrase, shots) in rows {
        let p = parse(text);
        assert!(p.is_valid(), "{text:?}: {:?}", p.warnings);
        assert_eq!(p.model_phrase, *phrase, "{text:?}");
        assert_eq!(p.shots, *shots, "{text:?}");
        assert_eq!(p.basis, Basis::Person, "{text:?}");
    }
}

#[test]
fn a_group_is_a_thing_and_a_plural_is_people() {
    for text in [
        "choir",
        "the choir",
        "choirs",
        "children's choir",
        "a choir of children",
        "band",
        "the band",
        "audience",
        "the audience",
        "crowd",
        "congregation",
        "orchestra",
        "ensemble",
        "chorus",
        "string quartet",
        "the cast",
        "worship team",
        "panel",
        "the couple",
        "family",
    ] {
        assert_eq!(basis(text), Basis::Object, "{text:?}");
    }
    for text in [
        "singers",
        "the dancers",
        "children",
        "the ladies",
        "men",
        "people",
        "two violinists",
        "choir members",
        "band members",
        "the bridesmaids",
        "missionaries",
    ] {
        assert_eq!(basis(text), Basis::Person, "{text:?}");
    }
}

#[test]
fn a_word_that_also_names_a_thing_stays_a_thing() {
    for text in [
        "bass",
        "the bass",
        "bass close-up",
        "chair",
        "the chairs",
        "baby",
        "the baby close-up",
    ] {
        assert_eq!(basis(text), Basis::Object, "{text:?}");
    }
}

#[test]
fn case_hyphens_and_possessives_do_not_hide_a_person() {
    for text in [
        "HOST",
        "Dj",
        "co-host",
        "Singer-Songwriter",
        "the host's",
        "host, close-up",
        "  the  PRIEST  ",
    ] {
        assert_eq!(basis(text), Basis::Person, "{text:?}");
    }
    // A person word is the whole head noun: what a person owns, a longer
    // word that starts like one, and a noun after one are things.
    for text in [
        "the host's microphone",
        "host microphone",
        "hostel",
        "guesthouse",
        "ministry",
        "directory",
        "membership",
        "",
        "'",
    ] {
        assert_eq!(basis(text), Basis::Object, "{text:?}");
    }
}

#[test]
fn a_studio_can_add_a_noun_the_list_leaves_out() {
    let mut lexicon = Lexicon::builtin();
    for word in ["puppeteer", "choir", "baby"] {
        assert_eq!(parse_prompt(word, &lexicon).basis, Basis::Object);
        lexicon.add_person_word(word);
        assert_eq!(parse_prompt(word, &lexicon).basis, Basis::Person);
    }
    // A built-in word is not added a second time, however it is typed.
    let before = lexicon.person_words.len();
    lexicon.add_person_word("Host");
    lexicon.add_person_word("co-host");
    assert_eq!(lexicon.person_words.len(), before);
}
