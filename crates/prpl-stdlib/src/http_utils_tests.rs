//! Comprehensive unit tests for `http_utils.rs`.

use crate::http_utils::{
    CookieOpts, ParsedUrl, guess_mime_type, parse_cookies, parse_multipart, percent_decode_query,
    percent_encode, query_parse, query_stringify, set_cookie, url_format, url_parse, url_resolve,
    ws_accept_key, ws_frame_decode, ws_frame_encode,
};

#[test]
fn url_parse_and_format_valid_cases() {
    let u = url_parse("HTTP+v1.2-a://alice:secret@[2001:db8::1]:8080/p/q?a=1#frag").expect("ok");
    assert_eq!(
        (u.scheme.as_str(), u.username.as_str(), u.password.as_str()),
        ("http+v1.2-a", "alice", "secret")
    );
    assert_eq!(
        (
            u.host.as_str(),
            u.port,
            u.path.as_str(),
            u.query.as_str(),
            u.fragment.as_str()
        ),
        ("2001:db8::1", 8080, "/p/q", "a=1", "frag")
    );
    assert_eq!(
        url_format(&u),
        "http+v1.2-a://alice:secret@[2001:db8::1]:8080/p/q?a=1#frag"
    );

    let u2 = url_parse("https://[::1]").expect("ok");
    assert_eq!(
        (u2.host.as_str(), u2.port, u2.path.as_str()),
        ("::1", 0, "/")
    );
    assert_eq!(url_format(&u2), "https://[::1]/");

    let u3 = url_parse("http://bob@example.com:80").expect("ok");
    assert_eq!(
        (
            u3.username.as_str(),
            u3.password.as_str(),
            u3.host.as_str(),
            u3.port
        ),
        ("bob", "", "example.com", 80)
    );
    assert_eq!(url_format(&u3), "http://bob@example.com:80/");
}

#[test]
fn url_format_defaults_and_parse_errors() {
    let custom = ParsedUrl {
        scheme: String::new(),
        username: String::new(),
        password: String::new(),
        host: "[::1]".to_owned(),
        port: 0,
        path: "rel/path".to_owned(),
        query: String::new(),
        fragment: String::new(),
    };
    assert_eq!(url_format(&custom), "http://[::1]/rel/path");

    let empty_path = ParsedUrl {
        scheme: "ws".to_owned(),
        username: String::new(),
        password: String::new(),
        host: "localhost".to_owned(),
        port: 0,
        path: String::new(),
        query: String::new(),
        fragment: String::new(),
    };
    assert_eq!(url_format(&empty_path), "ws://localhost/");

    for bad in [
        "no_scheme",
        "://host",
        "ht!tp://host",
        "http://",
        "http://[::1",
        "http://[::1]junk",
        "http://[::1]:badport",
        "http://host:99999",
    ] {
        assert!(url_parse(bad).is_err(), "expected error for {bad}");
    }
}

#[test]
fn url_resolve_all_forms() {
    let base = "https://example.com/dir/sub/page?old=1#oldf";
    for (rel, want) in [
        ("http://other.test/x", "http://other.test/x"),
        ("//cdn.test/a.js", "https://cdn.test/a.js"),
        ("#sec2", "https://example.com/dir/sub/page?old=1#sec2"),
        ("?k=2", "https://example.com/dir/sub/page?k=2"),
        ("?k=2#f2", "https://example.com/dir/sub/page?k=2#f2"),
        ("/abs/path?q=1#h", "https://example.com/abs/path?q=1#h"),
        ("../up?q=2#h2", "https://example.com/dir/up?q=2#h2"),
    ] {
        assert_eq!(url_resolve(base, rel).expect("ok"), want);
    }
    assert!(url_resolve("bad_base", "rel").is_err());
    assert!(url_resolve(base, "ht!tp://bad").is_err());
}

#[test]
fn percent_query_cookie_and_mime() {
    assert_eq!(percent_decode_query("a+b%20%2f%2F%ZZ%2"), "a b //%ZZ%2");
    assert_eq!(percent_encode("Az09-_.~ !/"), "Az09-_.~%20%21%2F");
    assert!(query_parse("").is_empty() && query_parse("?").is_empty());
    assert_eq!(
        query_parse("?k=v&flag&&x=a+b"),
        vec![
            ("k".into(), "v".into()),
            ("flag".into(), String::new()),
            ("x".into(), "a b".into()),
        ]
    );
    assert_eq!(
        query_stringify(&[("a b".into(), "1/2".into()), ("c".into(), "3".into())]),
        "a%20b=1%2F2&c=3"
    );
    assert_eq!(
        parse_cookies(" ; a = 1 ; =bad ; noval ; b=two "),
        vec![("a".into(), "1".into()), ("b".into(), "two".into())]
    );

    let full = set_cookie(
        "sid",
        "xyz",
        &CookieOpts {
            path: Some("/app".into()),
            domain: Some("example.com".into()),
            max_age: Some(600),
            same_site: Some("Lax".into()),
            http_only: true,
            secure: true,
        },
    );
    assert_eq!(
        full,
        "sid=xyz; Path=/app; Domain=example.com; Max-Age=600; HttpOnly; Secure; SameSite=Lax"
    );
    let empty_opts = set_cookie(
        "k",
        "v",
        &CookieOpts {
            path: Some(String::new()),
            domain: Some(String::new()),
            max_age: None,
            same_site: Some(String::new()),
            http_only: false,
            secure: false,
        },
    );
    assert_eq!(empty_opts, "k=v");

    for (file, expected) in [
        ("a.htm", "text/html; charset=utf-8"),
        ("a.css", "text/css; charset=utf-8"),
        ("a.js", "application/javascript; charset=utf-8"),
        ("a.mjs", "application/javascript; charset=utf-8"),
        ("a.json", "application/json"),
        ("a.txt", "text/plain; charset=utf-8"),
        ("a.md", "text/plain; charset=utf-8"),
        ("a.prpl", "text/plain; charset=utf-8"),
        ("a.xml", "application/xml"),
        ("a.svg", "image/svg+xml"),
        ("a.png", "image/png"),
        ("a.jpg", "image/jpeg"),
        ("a.jpeg", "image/jpeg"),
        ("a.gif", "image/gif"),
        ("a.webp", "image/webp"),
        ("a.wasm", "application/wasm"),
        ("a.pdf", "application/pdf"),
        ("a.bin", "application/octet-stream"),
    ] {
        assert_eq!(guess_mime_type(file), expected);
    }
}

#[test]
fn websocket_frames_all_lengths_and_multipart_edge_cases() {
    assert_eq!(
        ws_accept_key("  dGhlIHNhbXBsZSBub25jZQ==  "),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    let small = ws_frame_encode(2, b"abc", false);
    let dec_small = ws_frame_decode(&small).expect("ok");
    assert!(
        dec_small.fin
            && dec_small.opcode == 2
            && !dec_small.masked
            && dec_small.payload == "abc"
            && dec_small.consumed == 5
    );

    for (len, masked) in [(126usize, true), (65_536, false)] {
        let payload = vec![b'a'; len];
        let encoded = ws_frame_encode(1, &payload, masked);
        let decoded = ws_frame_decode(&encoded).expect("ok");
        assert_eq!(
            (decoded.payload.len(), decoded.masked, decoded.consumed),
            (len, masked, encoded.len())
        );
    }

    for bad in [
        &[0x81u8][..],
        &[0x81, 126, 0],
        &[0x81, 127, 0, 0, 0],
        &[0x81, 0x80, 1, 2],
        &[0x81, 5, b'a', b'b'],
    ] {
        assert!(ws_frame_decode(bad).is_err());
    }

    assert!(parse_multipart("body", "").is_err());
    let lf_body =
        "--B\nContent-Disposition: form-data; name=\"k\"\n\nval\n--B\nno_blank_line--B--\n";
    let parts = parse_multipart(lf_body, "B").expect("ok");
    assert_eq!(parts.len(), 1);
    assert_eq!(
        (
            parts[0].name.as_str(),
            parts[0].body.as_str(),
            parts[0].content_type.as_str()
        ),
        ("k", "val", "text/plain")
    );
}

#[test]
fn owasp_f13_ws_random_mask() {
    use crate::http_utils::ws_frame_encode_with_mask;

    let mut distinct = std::collections::BTreeSet::new();
    for _ in 0..8 {
        let f = ws_frame_encode(1, b"hello", true);
        let dec = ws_frame_decode(&f).expect("decode");
        assert!(dec.masked && dec.payload == "hello");
        distinct.insert([f[2], f[3], f[4], f[5]]);
    }
    assert!(distinct.len() > 1, "mask keys must be randomly generated");

    let det = ws_frame_encode_with_mask(1, b"hi", Some([0x11, 0x22, 0x33, 0x44]));
    assert_eq!(&det[2..6], &[0x11, 0x22, 0x33, 0x44]);
    assert_eq!(ws_frame_decode(&det).expect("det").payload, "hi");
}

#[test]
fn owasp_f16_f17_cookie_and_cd_param() {
    use crate::http_utils::set_cookie_checked;

    let ok_opts = CookieOpts::default();
    assert_eq!(
        set_cookie_checked("sid", "a b", &ok_opts),
        Ok("sid=a b".into())
    );
    for (n, v) in [
        ("sid\r\nX: 1", "v"),
        ("a b", "v"),
        ("a\x7f", "v"),
        ("sid", "v\r\nSet-Cookie: a=b"),
        ("sid", "v; Path=/evil"),
        ("sid", "v\x00"),
        ("sid", "v\x7f"),
        ("", "v"),
        ("a=b", "v"),
    ] {
        assert!(set_cookie_checked(n, v, &ok_opts).is_err());
    }
    let bad_path = CookieOpts {
        path: Some("/\r\nEvil: 1".into()),
        ..CookieOpts::default()
    };
    let bad_dom = CookieOpts {
        domain: Some("a.com\r\n".into()),
        ..CookieOpts::default()
    };
    let bad_ss = CookieOpts {
        same_site: Some("Lax;x".into()),
        ..CookieOpts::default()
    };
    assert!(set_cookie_checked("sid", "1", &bad_path).is_err());
    assert!(set_cookie_checked("sid", "1", &bad_dom).is_err());
    assert!(set_cookie_checked("sid", "1", &bad_ss).is_err());
    assert_eq!(set_cookie("sid", "a b;\x7f\r\n", &ok_opts), "sid=a b");

    let swapped = "--B\r\nContent-Disposition: name=\"fake\"; filename=\"evil.txt\"; name=\"real\"\r\n\r\npayload\r\n--B\r\nContent-Disposition: form-data; filename=\"only.txt\"; name=\"unclosed\r\n\r\nbody2\r\n--B\r\nContent-Disposition: form-data; name=unquoted\r\n\r\nbody3\r\n--B--\r\n";
    let parts = parse_multipart(swapped, "B").expect("multipart");
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].name, "real");
    assert_eq!(parts[0].filename.as_deref(), Some("evil.txt"));
    assert_eq!(parts[1].name, "");
    assert_eq!(parts[1].filename.as_deref(), Some("only.txt"));
    assert_eq!(parts[2].name, "unquoted");
}
