use super::{Range, range, serve_from};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// A temp folder holding `lib/`; anything beside `lib` is outside the library.
fn dir() -> Dir {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!(
        "pk-video-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst),
        nanos
    ));
    fs::create_dir_all(d.join("lib")).unwrap();
    Dir(d)
}

fn body() -> Vec<u8> {
    (0..100u8).collect()
}

struct Server {
    host: String,
    token_path: String,
}

fn start(folder: PathBuf) -> Server {
    server(serve_from(move || Some(folder.clone())).unwrap())
}

fn server(base: String) -> Server {
    let rest = base.strip_prefix("http://").expect("http base");
    let slash = rest.find('/').unwrap();
    Server {
        host: rest[..slash].to_string(),
        token_path: rest[slash..].to_string(),
    }
}

fn encode(path: &str) -> String {
    path.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_./".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
}

fn connect(s: &Server) -> TcpStream {
    let c = TcpStream::connect(&s.host).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    c.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    c
}

fn read_reply(mut c: TcpStream) -> Reply {
    let mut all = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match c.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => all.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset && !all.is_empty() => break,
            Err(e) => panic!("reading the reply: {e}"),
        }
    }
    let end = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("no end of headers");
    let head = String::from_utf8_lossy(&all[..end]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .expect("status");
    Reply {
        status,
        head,
        body: all[end + 4..].to_vec(),
    }
}

// `target` is the whole request path, already encoded.
fn request(s: &Server, method: &str, target: &str, range_header: Option<&str>) -> Reply {
    let mut c = connect(s);
    let mut req = format!("{method} {target} HTTP/1.1\r\nHost: {}\r\n", s.host);
    if let Some(r) = range_header {
        req.push_str(&format!("Range: {r}\r\n"));
    }
    req.push_str("Connection: close\r\n\r\n");
    c.write_all(req.as_bytes()).unwrap();
    read_reply(c)
}

// `rel` is already encoded and goes after the token.
fn get(s: &Server, rel: &str, range_header: Option<&str>) -> Reply {
    request(s, "GET", &format!("{}{rel}", s.token_path), range_header)
}

#[test]
fn range_without_a_usable_header_is_whole() {
    for h in [
        None,
        Some(""),
        Some("items=0-5"),
        Some("bytes=0-1,3-4"),
        Some("bytes="),
        Some("bytes=-"),
        Some("bytes=abc"),
        Some("bytes=a-b"),
        Some("bytes=5"),
        Some("bytes=1-2-3"),
    ] {
        assert_eq!(range(h, 100), Range::Whole, "{h:?}");
    }
}

#[test]
fn range_forms() {
    assert_eq!(range(Some("bytes=0-0"), 100), Range::Part(0, 0));
    assert_eq!(range(Some("bytes=10-19"), 100), Range::Part(10, 19));
    assert_eq!(range(Some("bytes=90-500"), 100), Range::Part(90, 99));
    assert_eq!(range(Some("bytes=10-"), 100), Range::Part(10, 99));
    assert_eq!(range(Some("bytes=99-"), 100), Range::Part(99, 99));
    assert_eq!(range(Some("bytes=-10"), 100), Range::Part(90, 99));
    assert_eq!(range(Some("bytes=-500"), 100), Range::Part(0, 99));
}

#[test]
fn range_that_cannot_be_met_is_bad() {
    assert_eq!(range(Some("bytes=100-"), 100), Range::Bad);
    assert_eq!(range(Some("bytes=100-200"), 100), Range::Bad);
    assert_eq!(range(Some("bytes=-0"), 100), Range::Bad);
    assert_eq!(range(Some("bytes=0-"), 0), Range::Bad);
    assert_eq!(range(Some("bytes=-5"), 0), Range::Bad);
    assert_eq!(range(Some("bytes=0-0"), 0), Range::Bad);
    assert_eq!(range(None, 0), Range::Whole);
}

#[test]
fn range_backwards_or_too_big_is_ignored() {
    assert_eq!(range(Some("bytes=20-10"), 100), Range::Whole);
    assert_eq!(
        range(Some("bytes=0-99999999999999999999"), 100),
        Range::Whole
    );
    assert_eq!(
        range(Some("bytes=99999999999999999999-"), 100),
        Range::Whole
    );
    assert_eq!(
        range(Some("bytes=-99999999999999999999"), 100),
        Range::Whole
    );
}

#[test]
fn base_address_is_local_with_a_long_hex_token() {
    let d = dir();
    let base = serve_from(|| None).unwrap();
    assert!(base.starts_with("http://127.0.0.1:"), "{base}");
    assert!(base.ends_with('/'));
    let s = server(base);
    let token = s.token_path.trim_matches('/');
    assert!(
        token.len() >= 32 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "{token}"
    );
    drop(d);
}

#[test]
fn whole_file_with_its_headers() {
    let d = dir();
    for name in ["a.mp4", "b.m4v", "c.mov"] {
        fs::write(d.0.join("lib").join(name), body()).unwrap();
    }
    let s = start(d.0.join("lib"));
    for (name, kind) in [
        ("a.mp4", "video/mp4"),
        ("b.m4v", "video/mp4"),
        ("c.mov", "video/quicktime"),
    ] {
        let r = get(&s, name, None);
        assert_eq!(r.status, 200, "{name}");
        assert_eq!(r.header("Content-Type"), Some(kind));
        assert_eq!(r.header("Content-Length"), Some("100"));
        assert_eq!(r.header("Accept-Ranges"), Some("bytes"));
        assert_eq!(r.header("Access-Control-Allow-Origin"), Some("*"));
        assert_eq!(
            r.header("Connection")
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("close")
        );
        assert_eq!(r.body, body());
    }
}

#[test]
fn part_of_a_file_is_206() {
    let d = dir();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    let s = start(d.0.join("lib"));
    let r = get(&s, "a.mp4", Some("bytes=10-19"));
    assert_eq!(r.status, 206);
    assert_eq!(r.header("Content-Range"), Some("bytes 10-19/100"));
    assert_eq!(r.header("Content-Length"), Some("10"));
    assert_eq!(r.body, body()[10..20]);
    let r = get(&s, "a.mp4", Some("bytes=-5"));
    assert_eq!(r.header("Content-Range"), Some("bytes 95-99/100"));
    assert_eq!(r.body, body()[95..]);
}

#[test]
fn impossible_range_is_416() {
    let d = dir();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    let s = start(d.0.join("lib"));
    let r = get(&s, "a.mp4", Some("bytes=100-"));
    assert_eq!(r.status, 416);
    assert_eq!(r.header("Content-Range"), Some("bytes */100"));
}

#[test]
fn head_has_the_headers_and_no_body() {
    let d = dir();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    let s = start(d.0.join("lib"));
    let path = format!("{}a.mp4", s.token_path);
    let r = request(&s, "HEAD", &path, None);
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Length"), Some("100"));
    assert_eq!(r.header("Content-Type"), Some("video/mp4"));
    assert!(r.body.is_empty());
    let r = request(&s, "HEAD", &path, Some("bytes=0-9"));
    assert_eq!(r.status, 206);
    assert_eq!(r.header("Content-Range"), Some("bytes 0-9/100"));
    assert_eq!(r.header("Content-Length"), Some("10"));
    assert!(r.body.is_empty());
}

#[test]
fn percent_encoded_names_are_decoded() {
    let d = dir();
    fs::create_dir(d.0.join("lib/2024 trip")).unwrap();
    let names = [
        "2024 trip/my clip.mp4",
        "2024 trip/\u{e9}t\u{e9} \u{65e5}\u{672c}.mov",
    ];
    for n in names {
        fs::write(d.0.join("lib").join(n), body()).unwrap();
    }
    let s = start(d.0.join("lib"));
    for n in names {
        let r = get(&s, &encode(n), None);
        assert_eq!(r.status, 200, "{n}");
        assert_eq!(r.body, body());
    }
}

#[test]
fn only_media_files_under_the_right_token_are_served() {
    let d = dir();
    for n in ["a.mp4", "notes.txt", "photo-keeper-checksums.db"] {
        fs::write(d.0.join("lib").join(n), body()).unwrap();
    }
    fs::create_dir(d.0.join("lib/sub")).unwrap();
    let s = start(d.0.join("lib"));
    for rel in [
        "notes.txt",
        "photo-keeper-checksums.db",
        "missing.mp4",
        "sub",
        "",
    ] {
        assert_eq!(get(&s, rel, None).status, 404, "{rel:?}");
    }
    let wrong = format!("/{}/a.mp4", "0".repeat(s.token_path.len() - 2));
    for target in [wrong.as_str(), "/a.mp4", "/"] {
        assert_eq!(request(&s, "GET", target, None).status, 404, "{target}");
    }
}

#[test]
fn dot_dot_does_not_leave_the_folder() {
    let d = dir();
    fs::write(d.0.join("secret.mp4"), body()).unwrap();
    let s = start(d.0.join("lib"));
    for rel in ["../secret.mp4", "%2e%2e/secret.mp4", "%2E%2E/secret.mp4"] {
        assert_eq!(get(&s, rel, None).status, 404, "{rel}");
    }
}

#[test]
fn other_methods_are_405() {
    let d = dir();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    let s = start(d.0.join("lib"));
    for method in ["POST", "PUT", "DELETE"] {
        let r = request(&s, method, &format!("{}a.mp4", s.token_path), None);
        assert_eq!(r.status, 405, "{method}");
    }
    assert!(d.0.join("lib/a.mp4").exists());
}
