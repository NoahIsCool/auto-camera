//! The built-in person words: the nouns that name one person.
//!
//! # Theory
//!
//! A subject whose head noun is a person word or a role word has the person
//! basis ([`crate::Basis::Person`]); every other subject is an object. The
//! basis decides two things:
//!
//! * how a shot size is measured: at body lines counted down from the head
//!   of a whole-person box, or by scaling the box (the fill rule);
//! * what a detector answers with: people-first OWLv2 gives a person prompt
//!   whole people (those who hold the boxes of its phrase, or of the object
//!   it names) and an object prompt the phrase's own boxes
//!   (`ac_vision::matching`), and the SAM 3.1 sidecar marks a person
//!   prompt's boxes as whole people.
//!
//! A person noun that is missing here is therefore found and framed as a
//! thing: where "woman close-up" cuts the woman's whole box at the
//! shoulders, "puppeteer close-up" scales whatever box the detector draws
//! for "puppeteer". So the list holds the nouns an operator types for the
//! people at a service, a concert, a talk or a play, and three rules say
//! what belongs in it:
//!
//! * **One person, or several, but not a group.** A plural asks for each of
//!   several people, every one a subject of their own, so it keeps its
//!   singular's basis: the parser matches the "s" and "es" plurals of every
//!   entry ("hosts", "actresses"), and irregular plurals are listed beside
//!   their singular ("men", "ladies", "missionaries"). A group noun stays
//!   out: "choir", "band", "audience", "crowd", "congregation", "orchestra",
//!   "cast", "couple". A group is one box around many people, and the
//!   object basis frames that box whole. On the person basis people-first
//!   matching would hand the group's box to a single member, and framing
//!   would cut a box of many people at one body's lines. "choir member" is
//!   a person through its head noun, "member".
//! * **Not a thing as well.** A "bass" is an instrument as well as a singer
//!   and a "chair" is furniture as well as whoever chairs a session; read
//!   as people, they would return whoever stands at the thing instead of
//!   the thing. A "baby" is usually in someone's arms, inside that person's
//!   box, where people-first matching may return the carrier; its own box,
//!   as an object, is the better answer.
//! * **Not a role word.** "speaker", "pastor", "preacher", "guitarist",
//!   "drummer" and "singer" are people through the role table of
//!   [`crate::lexicon`], which also rewrites them.
//!
//! A studio adds a noun that is missing, or that these rules leave out,
//! with `person_words` in its `[lexicon]` table.
//!
//! # Limits
//!
//! A person word changes the basis, never the phrase: the detector is asked
//! for the noun as typed, and none of these nouns has been measured on a
//! model. OWLv2 sees people and objects, not roles. Nothing in a picture
//! says who the "host" or the "guest" is, so such a noun may match several
//! people or all of them, while a noun with something to see (an
//! instrument, a wedding dress) has better odds. People-first OWLv2
//! thresholds a prompt that is nothing but a person noun as a description
//! of a person, and a longer phrase around one as an object unless it
//! holds a person word of the matcher's own (`ac_vision::matching`). A
//! role entry, which rewrites the noun into a benchmarked phrase, is the
//! stronger tool once a phrase has been measured.
//!
//! # Invariants
//!
//! * Every entry is one lowercase word that [`crate::Lexicon::validate`]
//!   accepts; none is a shot word, a role word or a repeat.
//! * No entry is a group noun or the name of a thing; the tests pin the
//!   words named above as objects.
//! * Every entry is a proposal until Noah confirms it, like the rest of the
//!   lexicon.

/// Built-in person words, grouped by where an operator meets them; see the
/// module docs for what belongs here.
pub(super) const PERSON_WORDS: &[&str] = &[
    // Anyone. The people-first matcher's own person words
    // (`ac_vision::matching`) are all among these.
    "person",
    "people",
    "man",
    "men",
    "woman",
    "women",
    "gentleman",
    "gentlemen",
    "lady",
    "ladies",
    "guy",
    "girl",
    "boy",
    "kid",
    "child",
    "children",
    "someone",
    "somebody",
    "human",
    "individual",
    // On any stage.
    "performer",
    "artist",
    "player",
    "soloist",
    "leader",
    "member",
    "guest",
    "host",
    "hostess",
    "cohost",
    "presenter",
    "announcer",
    "narrator",
    "mc",
    "emcee",
    "compere",
    "director",
    "volunteer",
    // Music.
    "musician",
    "vocalist",
    "bassist",
    "pianist",
    "keyboardist",
    "organist",
    "violinist",
    "violist",
    "cellist",
    "fiddler",
    "harpist",
    "flautist",
    "flutist",
    "clarinetist",
    "clarinettist",
    "saxophonist",
    "trumpeter",
    "trombonist",
    "percussionist",
    "piper",
    "bagpiper",
    "bugler",
    "instrumentalist",
    "accompanist",
    "conductor",
    "bandleader",
    "choirmaster",
    "chorister",
    "songwriter",
    "rapper",
    "dj",
    "frontman",
    "frontmen",
    "frontwoman",
    "frontwomen",
    // Worship.
    "priest",
    "minister",
    "vicar",
    "chaplain",
    "reverend",
    "bishop",
    "deacon",
    "rabbi",
    "imam",
    "cantor",
    "celebrant",
    "officiant",
    "reader",
    "lector",
    "usher",
    "evangelist",
    "missionary",
    "missionaries",
    // Plays and shows.
    "actor",
    "actress",
    "dancer",
    "ballerina",
    "comedian",
    "magician",
    "juggler",
    "acrobat",
    "clown",
    "poet",
    "storyteller",
    "contestant",
    "judge",
    "winner",
    // Talks, panels and classes.
    "lecturer",
    "teacher",
    "professor",
    "instructor",
    "facilitator",
    "student",
    "graduate",
    "author",
    "panelist",
    "panellist",
    "moderator",
    "interviewer",
    "interviewee",
    "interpreter",
    "signer",
    "candidate",
    "president",
    "ceo",
    "chairman",
    "chairmen",
    "chairwoman",
    "chairwomen",
    "chairperson",
    // Weddings and family occasions.
    "bride",
    "groom",
    "bridesmaid",
    "groomsman",
    "groomsmen",
    "mother",
    "father",
    "parent",
];

#[cfg(test)]
mod tests;
