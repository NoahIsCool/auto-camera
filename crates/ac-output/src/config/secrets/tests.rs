//! Unit tests for the URL's secrets: what [`redact_url`] shows and what
//! [`redact`] hides, for each shape of URL an operator may paste and each
//! way ffmpeg or a server is known to print a key.

use super::*;

/// Asserts that `text` shows none of `secrets`.
fn hides(text: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(!text.contains(secret), "{text:?} shows {secret:?}");
    }
}

#[test]
fn the_usual_url_shows_host_and_app_and_hides_the_key() {
    let url = "rtmp://a.rtmp.youtube.com/live2/abcd-efgh-ijkl";
    assert_eq!(
        redact_url(url),
        "rtmp://a.rtmp.youtube.com/live2/<redacted>"
    );
    let line = format!("[fifo @ 0x1] Error opening {url}: refused; key abcd-efgh-ijkl");
    assert_eq!(
        redact(&line, Some(url)),
        "[fifo @ 0x1] Error opening rtmp://a.rtmp.youtube.com/live2/<redacted>: refused; \
         key <redacted>"
    );
    // The scheme and the port are kept, whatever their case.
    assert_eq!(
        redact_url("rtmps://live-api-s.facebook.com:443/rtmp/FB-KEY-1"),
        "rtmps://live-api-s.facebook.com:443/rtmp/<redacted>"
    );
    assert_eq!(
        redact_url("RTMPS://Host/App/key12345"),
        "RTMPS://Host/App/<redacted>"
    );
    // Without a URL there is nothing to hide.
    assert_eq!(redact("text", None), "text");
}

#[test]
fn a_trailing_slash_does_not_move_the_key() {
    for url in [
        "rtmp://h/app/KEYxyz987/",
        "rtmp://h/app/KEYxyz987//",
        "rtmp://h//app//KEYxyz987",
    ] {
        assert_eq!(redact_url(url), "rtmp://h/app/<redacted>", "{url}");
        assert_eq!(
            redact(
                &format!("opening {url} failed; stream KEYxyz987"),
                Some(url)
            ),
            "opening rtmp://h/app/<redacted> failed; stream <redacted>"
        );
    }
    // What ffmpeg 6.1 logs for a URL whose query follows the slash.
    let url = "rtmp://h/live/KEYxyz987/?token=TOKabc123&s_bl=1";
    assert_eq!(
        redact(
            &format!("fifo: Error opening {url}: Connection refused"),
            Some(url)
        ),
        "fifo: Error opening rtmp://h/live/<redacted>: Connection refused"
    );
}

#[test]
fn a_single_segment_is_taken_for_the_key() {
    for url in ["rtmp://h/KEYxyz987", "rtmp://h/KEYxyz987/"] {
        assert_eq!(redact_url(url), "rtmp://h/<redacted>", "{url}");
        assert_eq!(
            redact("stream KEYxyz987 refused", Some(url)),
            "stream <redacted> refused"
        );
    }
    // A URL that ends at the host has nothing to hide but its user info.
    assert_eq!(redact_url("rtmp://host"), "rtmp://host");
    assert_eq!(redact_url("rtmp://host/"), "rtmp://host/");
    assert_eq!(redact_url("rtmp://u:p@host/"), "rtmp://<redacted>@host/");
    assert_eq!(redact_url("rtmp://host/?a="), "rtmp://host/?a=");
    assert_eq!(redact("text", Some("rtmp://host")), "text");
}

#[test]
fn a_short_key_is_hidden_where_it_stands_alone() {
    let url = "rtmp://host/app/k";
    assert_eq!(redact_url(url), "rtmp://host/app/<redacted>");
    let hide = |text: &str, url: &str| redact(text, Some(url));
    // Inside the URL, in a path, quoted and as a word of its own; never
    // as a letter of another word.
    assert_eq!(
        hide("open rtmp://host/app/k: kaput", url),
        "open rtmp://host/app/<redacted>: kaput"
    );
    assert_eq!(
        hide("stream k refused; playpath 'k', path /app/k.", url),
        "stream <redacted> refused; playpath '<redacted>', path /app/<redacted>."
    );
    assert_eq!(
        hide("kk k-k ok k", url),
        "kk <redacted>-<redacted> ok <redacted>"
    );
    // Letters and digits of any script count as part of a word.
    assert_eq!(hide("\u{e9}k k\u{e9} k1 1k", url), "\u{e9}k k\u{e9} k1 1k");
    let url = "rtmp://host/app/abc";
    assert_eq!(
        hide("stream 'abc' refused at /app/abc, not abcd or xabc", url),
        "stream '<redacted>' refused at /app/<redacted>, not abcd or xabc"
    );
    // An occurrence that starts inside a refused one is still found.
    assert_eq!(hide("xa-a-a", "rtmp://host/app/a-a"), "xa-<redacted>");
    // Four characters are hidden wherever they occur.
    assert_eq!(
        hide("abcd xabcdx", "rtmp://host/app/abcd"),
        "<redacted> x<redacted>x"
    );
}

#[test]
fn the_key_and_each_query_value_are_hidden_on_their_own() {
    let url = "rtmps://live.example.com:443/rtmp/FB-1234?s_bl=1&s_sw=0&a=AbzTOKEN99==";
    assert_eq!(
        redact_url(url),
        "rtmps://live.example.com:443/rtmp/<redacted>"
    );
    let hide = |text: &str| redact(text, Some(url));
    assert_eq!(
        hide("Server error: stream FB-1234 not allowed, token AbzTOKEN99== expired"),
        "Server error: stream <redacted> not allowed, token <redacted> expired"
    );
    // The play path as ffmpeg reads it: the key with its query.
    assert_eq!(
        hide("fname = FB-1234?s_bl=1&s_sw=0&a=AbzTOKEN99=="),
        "fname = <redacted>?s_bl=<redacted>&s_sw=<redacted>&a=<redacted>"
    );
    // A flag is hidden with its name only: the numbers of ffmpeg's own
    // lines stay readable.
    let line = "tee: Slave muxer #1 failed: Broken pipe, continuing with 1/2 slaves. 10 0";
    assert_eq!(hide(line), line);
    assert_eq!(
        hide("xs_bl=1 s_bl=10 s_bl=1"),
        "xs_bl=1 s_bl=10 s_bl=<redacted>"
    );
    // Parts without a name, without a value, and a second question mark.
    let url = "rtmp://h/app/key12345?TOKEN777&=VALUE888&empty=&?late=LATE9999";
    let safe = redact("TOKEN777 VALUE888 LATE9999 key12345 empty=", Some(url));
    assert_eq!(safe, "<redacted> <redacted> <redacted> <redacted> empty=");
}

#[test]
fn a_slash_in_the_query_is_read_as_ffmpeg_reads_it() {
    // ffmpeg takes `live?auth=TOKabc123` for the app and `streamKEY9` for
    // the play path.
    let url = "rtmp://h/live?auth=TOKabc123/streamKEY9";
    assert_eq!(redact_url(url), "rtmp://h/<redacted>");
    let safe = redact(
        "publish streamKEY9 denied (TOKabc123), auth=TOKabc123/streamKEY9",
        Some(url),
    );
    assert_eq!(
        safe,
        "publish <redacted> denied (<redacted>), auth=<redacted>"
    );
    // Short pieces are hidden as short keys are, and the whole value too.
    let url = "rtmp://h/app/key12345?sig=ab/cd";
    assert_eq!(
        redact("ab cd xab/cdx sig=ab/cd", Some(url)),
        "<redacted> <redacted> x<redacted>x sig=<redacted>"
    );
}

#[test]
fn everything_beyond_the_app_name_is_hidden() {
    let url = "rtmp://h/app/instance7/KEYxyz987";
    assert_eq!(redact_url(url), "rtmp://h/app/<redacted>");
    assert_eq!(
        redact(
            "path = /app/instance7/KEYxyz987, app = app/instance7, fname = KEYxyz987",
            Some(url)
        ),
        "path = /app/<redacted>/<redacted>, app = app/<redacted>, fname = <redacted>"
    );
}

#[test]
fn where_the_stream_goes_stays_readable() {
    // One of the flags of Facebook's persistent keys is part of its
    // ingest's name; the name is kept, with its port and without.
    let url = "rtmps://live-api-s.facebook.com:443/rtmp/FB-1234?s_bl=1&s_vt=api-s&a=AbzTOKEN99";
    assert_eq!(
        redact_url(url),
        "rtmps://live-api-s.facebook.com:443/rtmp/<redacted>"
    );
    let hide = |text: &str| redact(text, Some(url));
    for line in [
        "rtmps: Cannot open connection tls://live-api-s.facebook.com:443",
        "tcp: Failed to resolve hostname live-api-s.facebook.com: Name or service not known",
    ] {
        assert_eq!(hide(line), line);
    }
    assert_eq!(
        hide("fifo: Error opening rtmps://live-api-s.facebook.com:443/rtmp/FB-1234: api-s"),
        "fifo: Error opening rtmps://live-api-s.facebook.com:443/rtmp/<redacted>: <redacted>"
    );
    // A key that is also the app name, or part of the host: the URL is
    // shown as ever, and the key is hidden wherever else it stands.
    let url = "rtmp://live.example.com/live/live";
    assert_eq!(redact_url(url), "rtmp://live.example.com/live/<redacted>");
    assert_eq!(
        redact("live.example.com refused live, app live", Some(url)),
        "live.example.com refused <redacted>, app <redacted>"
    );
    // A key that begins like the host is still hidden whole.
    assert_eq!(
        redact("h1234567 at h:1935", Some("rtmp://h:1935/app/h1234567")),
        "<redacted> at h:1935"
    );
}

#[test]
fn user_info_is_hidden_whole_and_in_part() {
    let url = "rtmp://streamer:pa55word@h/app/KEYxyz987";
    assert_eq!(redact_url(url), "rtmp://<redacted>@h/app/<redacted>");
    let safe = redact(
        "auth streamer:pa55word failed; user streamer, password pa55word",
        Some(url),
    );
    assert_eq!(
        safe,
        "auth <redacted> failed; user <redacted>, password <redacted>"
    );
    // A short password is hidden as a short key is.
    assert_eq!(
        redact(
            "password pw wrong, pwd kept",
            Some("rtmp://me:pw@h/app/key1")
        ),
        "password <redacted> wrong, pwd kept"
    );
    // User info without a password, and with the query's own `@`.
    assert_eq!(
        redact_url("rtmp://token1234@h/app/key1?mail=a@b.example"),
        "rtmp://<redacted>@h/app/<redacted>"
    );
    assert_eq!(
        redact(
            "token1234 a@b.example",
            Some("rtmp://token1234@h/app/key1?mail=a@b.example")
        ),
        "<redacted> <redacted>"
    );
}

#[test]
fn a_secret_inside_another_is_hidden_whole() {
    // The longer one goes first, or `abcd-` would be left standing.
    let url = "rtmp://h/app/abcd-efgh?t=efgh";
    assert_eq!(
        redact("key abcd-efgh, t efgh", Some(url)),
        "key <redacted>, t <redacted>"
    );
    // The same text as a path secret and as a named value is hidden as the
    // secret, name and all.
    let url = "rtmp://h/app/s=1?s=1";
    assert_eq!(redact("got s=1", Some(url)), "got <redacted>");
}

#[test]
fn a_key_with_a_quote_is_hidden_as_the_tee_prints_it() {
    let url = "rtmp://h/app/KEY'xyz987";
    let output = quote_tee_token(&format!("[f=flv:onfail=ignore]{url}"));
    assert!(output.contains(r"KEY'\''xyz987"), "{output}");
    let safe = redact(&format!("Output #0, tee, to '{output}':"), Some(url));
    assert_eq!(
        safe,
        "Output #0, tee, to ''[f=flv:onfail=ignore]rtmp://h/app/<redacted>'':"
    );
    assert_eq!(
        redact(r"stream KEY'\''xyz987 and KEY'xyz987", Some(url)),
        "stream <redacted> and <redacted>"
    );
}

#[test]
fn text_that_is_not_a_url_is_one_secret() {
    // A key pasted where the URL belongs: no part of it is known to be
    // safe to show.
    assert_eq!(redact_url("abcd-efgh-ijkl"), "<redacted>");
    assert_eq!(
        redact("my abcd-efgh-ijkl key", Some("abcd-efgh-ijkl")),
        "my <redacted> key"
    );
    assert_eq!(redact_url("host/app/key"), "<redacted>");
    // Nothing at all hides nothing, and does not fill the text with marks.
    assert_eq!(redact_url(""), "");
    assert_eq!(redact("text", Some("")), "text");
}

#[test]
fn no_way_of_printing_a_url_shows_its_secrets() {
    let secrets = ["KEYxyz987", "TOKabc123", "pa55word", "inst4nce"];
    let urls = [
        "rtmp://h.example/app/KEYxyz987",
        "rtmp://h.example/app/KEYxyz987/",
        "rtmp://h.example/KEYxyz987",
        "rtmps://streamer:pa55word@h.example:443/app/KEYxyz987?token=TOKabc123&s_bl=1",
        "rtmp://h.example/app/inst4nce/KEYxyz987/?t=TOKabc123",
        "rtmp://h.example/app?auth=TOKabc123/KEYxyz987",
        "rtmp://h.example/app/KEYxyz987?TOKabc123",
        "rtmp://h.example/app/KEYxyz987?t=TOKabc123#pa55word",
    ];
    for url in urls {
        let after_host = url.split_once("h.example").unwrap().1;
        let output = quote_tee_token(&format!("[f=flv:onfail=ignore:use_fifo=1]{url}"));
        let prints = [
            url.to_owned(),
            format!("[fifo @ 0x1] [error] Error opening {url}: Connection refused"),
            format!("[info] Output #0, tee, to '{output}':"),
            format!("Proto = rtmp, path = {after_host}, tcurl = rtmp://h.example:1935/app"),
            format!("{url}{url} {}", url.trim_end_matches('/')),
            format!("{url}/"),
            secrets.map(|s| format!("'{s}' ({s}) x{s}x {s}.")).join(" "),
        ];
        for print in prints {
            let safe = redact(&print, Some(url));
            let in_url: Vec<&str> = secrets.into_iter().filter(|s| url.contains(s)).collect();
            hides(&safe, &in_url);
        }
        // Where the stream goes stays readable.
        let shown = redact_url(url);
        assert!(shown.contains("h.example"), "{shown}");
        assert!(shown.ends_with("/<redacted>"), "{shown}");
    }
}
