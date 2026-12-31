//! The secrets of an RTMP URL, and hiding them in text.
//!
//! # Theory
//!
//! An ingest URL reads
//! `scheme://[user[:password]@]host[:port]/app/key[?query]`. The scheme,
//! the host and the app name say where the stream goes and are safe to
//! show. Everything else is a credential, or may be one:
//!
//! * the user info before `@`, as a whole and as its user and password;
//! * every path segment beyond the app name. The last one is the stream
//!   key; a segment between the two is hidden as well, because nothing in
//!   a URL says which segment a service reads as the key. Empty segments
//!   do not count, so neither a trailing slash nor a doubled one moves the
//!   key. A URL with a single segment has no app name: that segment is
//!   taken for the key, since hiding an app name costs little and showing
//!   a key is the failure this module exists to prevent;
//! * every value of the query (`?s_bl=1&a=...`), every part of the query
//!   without a name, and every piece of a part between slashes, which
//!   ffmpeg reads as path (`rtmp://host/app?auth=token/key`). A `#` ends a
//!   segment or a part like the separators beside it.
//!
//! [`redact_url`] renders a URL for display: scheme, host and app name,
//! then one [`REDACTED`] for all that follows. [`redact`] hides the secrets
//! of a URL in any text. Every line of ffmpeg's log goes through it as it
//! is read, and what a session's error quotes of ffmpeg once more, before
//! it reaches the app's log or the screen: ffmpeg prints the URL whole
//! when it opens it, and a server's error text may repeat the key alone
//! or with its path. It is for what ffmpeg wrote, not for the app's own
//! sentences: those hold no secret, and a key that is one of their words
//! would be struck from them (`rtmp://host/live/status`).
//!
//! # Keys and other secrets
//!
//! Hiding has a price. Each secret is searched for in every line ffmpeg
//! logs, and a line with its words replaced tells the operator nothing.
//! `rtmp://host/app/show/KEY?backup=true` holds a folder and a flag beside
//! its key, and `show` and `true` are words of ordinary messages and parts
//! of longer ones ("showing", "construe"). So the secrets are of two
//! kinds, and the second is searched for with more care:
//!
//! * A *key* is what a service reads as the stream key, or may: the last
//!   path segment (the only one, in a URL with a single segment), every
//!   segment beyond the app name when a `#` in the path leaves open where
//!   the key ends, and the pieces of a query part between slashes. The
//!   user info and its two parts are treated like one. A key is hidden
//!   however ordinary it looks: in `rtmp://host/live/show` the key is
//!   `show`, and nothing ffmpeg wrote may show it.
//! * Every *other* secret (a segment between the app name and the key, a
//!   query value, a query part without a name) is hidden wherever it
//!   occurs only when it reads like a credential: [`LONG_SECRET`] or more
//!   characters that are not one ordinary word or number. An ordinary word
//!   (letters only, all in one case or with a capital first) and a number
//!   (digits only) are hidden where they stand alone, and left as they are
//!   inside a longer word or number. `TOKabc123`, `api-s` and `AbCdEf` read
//!   like credentials; `show`, `Live`, `TRUE` and `6000` do not.
//!
//! Standing alone is how a path, a pair of the query and a name are
//! printed: between slashes, after `=`, in quotes or brackets, before a
//! comma or at the end of a line. An ordinary word is therefore still
//! hidden in every such place, should it be a password after all
//! (`?pwd=demo`). What is given up is only its replacement inside other
//! words and numbers, where a log line would have to print it with a
//! letter or a digit directly beside it to show it.
//!
//! # How text is searched
//!
//! In one pass from the left. At each place the longest thing that is found
//! there is taken, and the pass goes on behind it, so a secret that
//! contains another is hidden whole and nothing is searched twice:
//!
//! * the URL as it was given becomes [`redact_url`]'s rendering;
//! * a key of [`LONG_SECRET`] or more characters is replaced wherever it
//!   occurs, also inside a longer word, and so is every other secret of
//!   that length that is not an ordinary word or number;
//! * an ordinary word or number that is not a key, and a shorter key, path
//!   segment, query part without a name or user info part, is replaced
//!   where it stands alone, with no letter or digit directly before or
//!   after it. `/app/k` and "stream k refused" must not show a one-letter
//!   key, but hiding every `k` would turn the text into noise. Anything
//!   else may stand beside it: a quote, a bracket, a slash, `=`, `&`, a
//!   full stop, a hyphen, an underscore or the end of the line;
//! * a shorter query value is replaced together with its name where the
//!   pair stands alone (`s_bl=1` becomes `s_bl=<redacted>`). Such values
//!   are flags rather than credentials (Facebook's persistent keys carry
//!   several), and hiding every lone `1` and `0` would garble most of what
//!   ffmpeg logs;
//! * the host, with and without its port, is kept as it is. It is no
//!   secret, and a flag of the query may well occur in it (Facebook's
//!   `s_vt=api-s` in `live-api-s.facebook.com`), which must not make the
//!   one readable part of an error unreadable.
//!
//! A secret containing a single quote is also searched for in the form the
//! tee's quoting gives it ([`quote_tee_token`]), which is how ffmpeg prints
//! the name of its output.
//!
//! # Invariants
//!
//! * Outside the places where the text names the host, [`redact`] leaves
//!   no key and no user info part of [`LONG_SECRET`] or more characters
//!   whole where the text held one, and no other secret of that length
//!   that reads like a credential. It leaves no ordinary word or number of
//!   the URL standing alone, and no shorter path secret, query part
//!   without a name or user info part.
//! * An ordinary word or number of the URL that is not a key is replaced
//!   nowhere but where it stands alone. A longer word or number that
//!   contains it is changed only where it holds another secret as well.
//! * What stands in place of a secret shows none: [`REDACTED`], after a
//!   query value's name where that was found with it, or for the whole URL
//!   its rendering.
//! * A [`REDACTED`] that is in the text already is left whole, so a text
//!   may pass [`redact`] more than once (ffmpeg's lines are filtered as
//!   they are read, and what a session's error quotes of them once more):
//!   the second pass leaves every mark of the first whole. That is said
//!   of the marks alone; the other words of the text are filtered again
//!   as any text is.
//! * A text without `://` cannot be split, so all of it is one secret.
//!   [`validate_rtmp_url`](super::validate_rtmp_url) refuses such a URL, so
//!   no session runs with one; this only keeps a mistyped field (a key
//!   pasted where the URL belongs) out of `Debug` output.

use std::collections::HashSet;

use crate::args::quote_tee_token;

/// Text substituted for secrets in logs and debug output.
pub const REDACTED: &str = "<redacted>";

/// Characters from which a key is hidden wherever it occurs, and every
/// other secret that is not an ordinary word or number; a shorter one only
/// where it cannot be part of an ordinary word (see the module docs).
pub const LONG_SECRET: usize = 4;

/// An RTMP URL split around its secrets; see the module docs.
struct UrlParts<'a> {
    /// `rtmp` or `rtmps`.
    scheme: &'a str,
    /// User info before `@`, a secret.
    user: Option<&'a str>,
    /// Host and optional port.
    host: &'a str,
    /// What follows the host; shown as it is when it holds no secret.
    rest: &'a str,
    /// The first path segment when another follows it.
    app: Option<&'a str>,
    /// What may be the stream key: the last path segment (or the only
    /// one), every segment beyond the app name of a path with a `#`, and
    /// the pieces of query parts between slashes.
    keys: Vec<&'a str>,
    /// The other secrets without a name: the path segments between the app
    /// name and the key, and the query parts without a name.
    others: Vec<&'a str>,
    /// Query values with their names, the value never empty.
    values: Vec<(&'a str, &'a str)>,
}

impl<'a> UrlParts<'a> {
    /// Splits `url`; `None` without a `://`.
    fn parse(url: &'a str) -> Option<Self> {
        let (scheme, after) = url.split_once("://")?;
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let (authority, rest) = after.split_at(end);
        let (user, host) = match authority.rsplit_once('@') {
            Some((user, host)) if !user.is_empty() => (Some(user), host),
            _ => (None, authority),
        };
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let mut segments = path.split(['/', '#']).filter(|s| !s.is_empty());
        let first = segments.next();
        let mut keys: Vec<&str> = segments.collect();
        let app = if keys.is_empty() {
            keys.extend(first);
            None
        } else {
            first
        };
        // The last segment is the key. Those before it are not, unless a
        // `#` leaves open where the key ends: then each may be it.
        let mut others = Vec::new();
        if !path.contains('#') {
            others.extend(keys.drain(..keys.len().saturating_sub(1)));
        }
        let mut values = Vec::new();
        for part in query.split(['&', '?', '#']) {
            let (name, value) = match part.split_once('=') {
                Some((name, value)) if !name.is_empty() => (Some(name), value),
                Some((_, value)) => (None, value),
                None => (None, part),
            };
            if value.is_empty() {
                continue;
            }
            match name {
                Some(name) => values.push((name, value)),
                None => others.push(value),
            }
            if value.contains('/') {
                keys.extend(value.split('/').filter(|p| !p.is_empty()));
            }
        }
        Some(Self {
            scheme,
            user,
            host,
            rest,
            app,
            keys,
            others,
            values,
        })
    }

    /// The URL as it may be shown: scheme, host and app name, the user
    /// info and everything beyond the app name each as one [`REDACTED`].
    fn shown(&self) -> String {
        let user = self.user.map_or(String::new(), |_| format!("{REDACTED}@"));
        let mut out = format!("{}://{user}{}", self.scheme, self.host);
        if self.keys.is_empty() && self.others.is_empty() && self.values.is_empty() {
            out.push_str(self.rest);
        } else {
            if let Some(app) = self.app {
                out.push('/');
                out.push_str(app);
            }
            out.push('/');
            out.push_str(REDACTED);
        }
        out
    }
}

/// One thing to look for in text, and what stands in its place.
struct Needle {
    /// The text searched for; never empty.
    find: String,
    /// What replaces it.
    put: String,
    /// Whether it is replaced only where it stands alone, with no letter or
    /// digit directly before or after it.
    alone: bool,
}

impl Needle {
    /// A key, or a part of the user info, replaced by [`REDACTED`]:
    /// anywhere when it is long, where it stands alone when it is short.
    fn key(secret: &str) -> Self {
        Self {
            find: secret.to_owned(),
            put: REDACTED.to_owned(),
            alone: secret.chars().count() < LONG_SECRET,
        }
    }

    /// A secret that is not a key, replaced by [`REDACTED`]: anywhere when
    /// it is long and reads like a credential, where it stands alone when
    /// it is short or an ordinary word or number.
    fn other(secret: &str) -> Self {
        Self {
            alone: secret.chars().count() < LONG_SECRET || is_ordinary(secret),
            ..Self::key(secret)
        }
    }

    /// Text that is kept as it is, so that no secret is looked for inside
    /// it: where the stream goes is no secret, whatever it contains.
    fn kept(text: &str) -> Self {
        Self {
            find: text.to_owned(),
            put: text.to_owned(),
            alone: false,
        }
    }

    /// Whether this needle is to be replaced at byte `at` of `text`.
    fn is_at(&self, text: &str, at: usize) -> bool {
        let touches = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        text[at..].starts_with(&self.find)
            && !(self.alone
                && (touches(text[..at].chars().next_back())
                    || touches(text[at + self.find.len()..].chars().next())))
    }
}

/// Whether `text` is one ordinary word (letters only, all in one case or
/// with a capital first) or one number (digits only): what a folder or a
/// flag of a URL looks like, and what the words of any message contain.
/// Letters of mixed case, letters with digits and anything with a sign in
/// it read like a credential instead. See the module docs.
fn is_ordinary(text: &str) -> bool {
    let number = text.chars().all(char::is_numeric);
    let letters = text.chars().all(char::is_alphabetic);
    let capital_inside = text.chars().skip(1).any(char::is_uppercase);
    let small = text.chars().any(char::is_lowercase);
    number || (letters && !(capital_inside && small))
}

/// Everything to look for in text for `url`, the longest first; see the
/// module docs.
fn needles(url: &str) -> Vec<Needle> {
    let mut out = Vec::new();
    match UrlParts::parse(url) {
        Some(parts) => {
            out.push(Needle {
                find: url.to_owned(),
                put: parts.shown(),
                alone: false,
            });
            let user = parts.user.into_iter();
            let login = parts.user.and_then(|u| u.split_once(':'));
            let login = login
                .into_iter()
                .flat_map(|(name, password)| [name, password]);
            out.extend(user.chain(login).chain(parts.keys).map(Needle::key));
            out.extend(parts.others.into_iter().map(Needle::other));
            for (name, value) in parts.values {
                out.push(if value.chars().count() < LONG_SECRET {
                    Needle {
                        find: format!("{name}={value}"),
                        put: format!("{name}={REDACTED}"),
                        alone: true,
                    }
                } else {
                    Needle::other(value)
                });
            }
            // The host with its port and without it (`host:443`, `[::1]`).
            out.push(Needle::kept(parts.host));
            if let Some((name, port)) = parts.host.rsplit_once(':')
                && port.bytes().all(|b| b.is_ascii_digit())
            {
                out.push(Needle::kept(name));
            }
        }
        None => out.push(Needle::key(url)),
    }
    // ffmpeg prints its output's name as the tee was given it, quoted.
    let quoted: Vec<Needle> = out
        .iter()
        .filter(|n| n.find.contains('\''))
        .map(|n| {
            let token = quote_tee_token(&n.find);
            Needle {
                find: token[1..token.len() - 1].to_owned(),
                put: n.put.clone(),
                alone: n.alone,
            }
        })
        .collect();
    out.extend(quoted);
    // Stable, so of two needles for the same text the one pushed first
    // stays: a key before any other secret (a word that is both is hidden
    // as the key), a secret without a name before a named value, any
    // secret before the host.
    out.sort_by_key(|n| std::cmp::Reverse(n.find.len()));
    let mut seen = HashSet::new();
    out.retain(|n| !n.find.is_empty() && seen.insert(n.find.clone()));
    out
}

/// `url` with its user info and everything beyond its app name replaced by
/// [`REDACTED`]: `rtmp://host/app/<redacted>`. See the module docs.
pub fn redact_url(url: &str) -> String {
    redact(url, Some(url))
}

/// `text` with every secret of `url` hidden; see the module docs for what
/// counts as one and where it is replaced. Without a URL there is nothing
/// to hide.
pub fn redact(text: &str, url: Option<&str>) -> String {
    let needles = url.map(needles).unwrap_or_default();
    if !needles.iter().any(|n| text.contains(&n.find)) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        // What an earlier pass has hidden stays as it is. A mark is not
        // ffmpeg's text: a key that is part of the mark's own word would
        // be found in it, and the mark cut open around the find would
        // show where in that word the key lies.
        if text[at..].starts_with(REDACTED) {
            out.push_str(REDACTED);
            at += REDACTED.len();
            continue;
        }
        match needles.iter().find(|n| n.is_at(text, at)) {
            Some(needle) => {
                out.push_str(&needle.put);
                at += needle.find.len();
            }
            None => {
                out.push(c);
                at += c.len_utf8();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
