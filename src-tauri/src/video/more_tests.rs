use super::{Range, range, serve_from};
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
        "pk-video-held-{}-{}-{}",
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
fn range_at_the_edges_of_u64() {
    let max = u64::MAX;
    assert_eq!(range(Some("bytes=-5"), max), Range::Part(max - 5, max - 1));
    assert_eq!(
        range(Some("bytes=0-18446744073709551615"), 10),
        Range::Part(0, 9)
    );
    assert_eq!(range(Some("bytes=18446744073709551615-"), 10), Range::Bad);
    assert_eq!(
        range(Some("bytes=-18446744073709551615"), 10),
        Range::Part(0, 9)
    );
    assert_eq!(range(Some("bytes=18446744073709551616-"), 10), Range::Whole);
    // no panic is all that is asked of these
    for h in [
        "bytes=--1",
        "bytes=\u{e9}-",
        "bytes=-\u{65e5}",
        "byte",
        "bytes",
        "=",
        "bytes=,",
        "bytes= - ",
    ] {
        for size in [0, 1, max] {
            let _ = range(Some(h), size);
        }
    }
}

#[test]
fn symlinks_and_absolute_paths_do_not_leave_the_folder() {
    let d = dir();
    fs::create_dir(d.0.join("outside")).unwrap();
    fs::write(d.0.join("outside/secret.mp4"), body()).unwrap();
    symlink(d.0.join("outside/secret.mp4"), d.0.join("lib/link.mp4")).unwrap();
    symlink("../outside", d.0.join("lib/door")).unwrap();
    fs::create_dir(d.0.join("lib/sub")).unwrap();
    fs::create_dir(d.0.join("lib/folder.mp4")).unwrap();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    // a neighbour whose name starts like the library's
    fs::create_dir(d.0.join("lib-old")).unwrap();
    fs::write(d.0.join("lib-old/old.mp4"), body()).unwrap();
    symlink("../lib-old/old.mp4", d.0.join("lib/near.mp4")).unwrap();
    let s = start(d.0.join("lib"));
    let absolute = encode(d.0.join("outside/secret.mp4").to_str().unwrap());
    let encoded_slash = absolute.replace('/', "%2F");
    for rel in [
        "link.mp4",
        "door/secret.mp4",
        "near.mp4",
        "folder.mp4",
        "..%2Foutside%2Fsecret.mp4",
        "sub/%2e%2e/%2e%2e/outside/secret.mp4",
        "sub/../a.mp4",
        absolute.as_str(),
        encoded_slash.as_str(),
    ] {
        assert_eq!(get(&s, rel, None).status, 404, "{rel}");
    }
}

#[test]
fn the_folder_is_asked_for_at_each_request() {
    let d = dir();
    fs::create_dir(d.0.join("second")).unwrap();
    fs::write(d.0.join("lib/a.mp4"), b"first").unwrap();
    fs::write(d.0.join("second/a.mp4"), b"second one").unwrap();
    let folder = Arc::new(Mutex::new(None::<PathBuf>));
    let seen = folder.clone();
    let s = server(serve_from(move || seen.lock().unwrap().clone()).unwrap());
    assert_eq!(get(&s, "a.mp4", None).status, 404);
    *folder.lock().unwrap() = Some(d.0.join("lib"));
    assert_eq!(get(&s, "a.mp4", None).body, b"first");
    *folder.lock().unwrap() = Some(d.0.join("second"));
    assert_eq!(get(&s, "a.mp4", None).body, b"second one");
}

#[test]
fn awkward_names_and_an_empty_file() {
    let d = dir();
    let names = ["100%.mp4", "a+b #1?.mp4", "%2e%2e.mp4"];
    for n in names {
        fs::write(d.0.join("lib").join(n), body()).unwrap();
    }
    fs::write(d.0.join("lib/empty.mp4"), b"").unwrap();
    let s = start(d.0.join("lib"));
    for n in names {
        let r = get(&s, &encode(n), None);
        assert_eq!(r.status, 200, "{n}");
        assert_eq!(r.body, body());
    }
    let r = get(&s, "empty.mp4", None);
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Length"), Some("0"));
    let r = get(&s, "empty.mp4", Some("bytes=0-"));
    assert_eq!(r.status, 416);
    assert_eq!(r.header("Content-Range"), Some("bytes */0"));
}

#[test]
fn garbage_and_vanishing_clients_do_not_stop_the_server() {
    let d = dir();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    fs::write(d.0.join("lib/big.mp4"), vec![7u8; 8 << 20]).unwrap();
    let s = start(d.0.join("lib"));
    let big = format!("GET {}big.mp4 HTTP/1.1\r\nHost: x\r\n\r\n", s.token_path);
    let bad_escape = format!("GET {}%zz%2 HTTP/1.1\r\n\r\n", s.token_path);
    let junk: [&[u8]; 7] = [
        b"",
        b"\r\n\r\n",
        b"\x00\xff\xfe nonsense\r\n\r\n",
        b"GET\r\n\r\n",
        b"GET /half",
        bad_escape.as_bytes(),
        big.as_bytes(),
    ];
    for bytes in junk {
        let mut c = connect(&s);
        let _ = c.write_all(bytes);
        let _ = c.shutdown(Shutdown::Both);
        drop(c);
        assert_eq!(get(&s, "a.mp4", None).body, body());
    }
}

#[test]
fn a_slow_client_does_not_hold_up_another() {
    let d = dir();
    fs::write(d.0.join("lib/a.mp4"), body()).unwrap();
    let s = start(d.0.join("lib"));
    let mut slow = connect(&s);
    write!(slow, "GET {}a.mp4 HTTP/1.1\r\n", s.token_path).unwrap();
    assert_eq!(get(&s, "a.mp4", None).body, body());
    slow.write_all(b"Connection: close\r\n\r\n").unwrap();
    let r = read_reply(slow);
    assert_eq!(r.status, 200);
    assert_eq!(r.body, body());
}
