//! Videos in the library window on Linux. WebKitGTK plays them with
//! GStreamer, which cannot read Tauri's own addresses, so they come from a
//! small server on this computer that only this app is told the address of.
//! And WebKitGTK ends the whole page when a part of GStreamer it counts on is
//! not installed, so that is asked before any video is put on the page.
//!
//! macOS and Windows play them from Tauri's addresses and use none of this.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    fs,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::Duration,
};

use crate::keeper;

/// What WebKitGTK makes for every video and does without none of: the sound
/// output and the reader of MOV and MP4 files, both in gst-plugins-good, and
/// the player itself, in gst-plugins-base. A missing decoder is not here: the
/// page hears of that as an error.
const NEEDED: [&CStr; 4] = [c"playbin3", c"autoaudiosink", c"audioconvert", c"qtdemux"];

/// Whether a video can be put on the page without ending it.
pub fn plays() -> bool {
    static PLAYS: OnceLock<bool> = OnceLock::new();
    *PLAYS.get_or_init(|| has(&NEEDED))
}

/// Whether GStreamer has all of these. It is asked through the library
/// WebKitGTK has loaded already, so nothing more has to be linked or shipped.
fn has(elements: &[&CStr]) -> bool {
    type Init = unsafe extern "C" fn(*mut c_int, *mut c_void, *mut c_void) -> c_int;
    type Find = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type Unref = unsafe extern "C" fn(*mut c_void);

    // SAFETY: the names and signatures are GStreamer 1.0's, which never
    // change within 1.x. gst_init_check takes nulls and may be called again.
    // What find answers is a reference of ours, given back once.
    unsafe {
        let library = libc::dlopen(c"libgstreamer-1.0.so.0".as_ptr(), libc::RTLD_LAZY);
        if library.is_null() {
            return false;
        }
        let init = libc::dlsym(library, c"gst_init_check".as_ptr());
        let find = libc::dlsym(library, c"gst_element_factory_find".as_ptr());
        let unref = libc::dlsym(library, c"gst_object_unref".as_ptr());
        if init.is_null() || find.is_null() || unref.is_null() {
            return false;
        }
        let init = std::mem::transmute::<*mut c_void, Init>(init);
        let find = std::mem::transmute::<*mut c_void, Find>(find);
        let unref = std::mem::transmute::<*mut c_void, Unref>(unref);

        init(
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) != 0
            && elements.iter().all(|name| {
                let found = find(name.as_ptr());
                if !found.is_null() {
                    unref(found);
                }
                !found.is_null()
            })
    }
}

/// What part of a file a request asks for.
#[derive(Debug, PartialEq)]
pub enum Range {
    Whole,
    /// From this byte to that one, both included.
    Part(u64, u64),
    /// None of the file.
    Bad,
}

/// Read a Range header. One that makes no sense is passed over, as HTTP says.
pub fn range(header: Option<&str>, size: u64) -> Range {
    let Some((first, last)) = header
        .and_then(|header| header.trim().strip_prefix("bytes="))
        .and_then(|asked| asked.split_once('-'))
    else {
        return Range::Whole;
    };
    // parse() alone would take a "+".
    let number = |text: &str| {
        text.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| text.parse::<u64>().ok())
            .flatten()
    };

    let end = size.saturating_sub(1);
    match (first, last) {
        ("", last) => match number(last) {
            None => Range::Whole,
            Some(0) => Range::Bad,
            Some(_) if size == 0 => Range::Bad,
            Some(n) => Range::Part(size.saturating_sub(n), end),
        },
        (first, last) => {
            let to = if last.is_empty() {
                Some(end)
            } else {
                number(last)
            };
            match (number(first), to) {
                (Some(from), Some(to)) if !last.is_empty() && to < from => Range::Whole,
                (Some(from), Some(_)) if from >= size => Range::Bad,
                (Some(from), Some(to)) => Range::Part(from, to.min(end)),
                _ => Range::Whole,
            }
        }
    }
}

/// Serve the photos and videos of the folder `folder` names, to this computer
/// only. Answers the address that goes before a file's place in the folder.
/// It holds a secret, or any page in a browser here could read the library.
pub fn serve_from(
    folder: impl Fn() -> Option<PathBuf> + Send + Sync + 'static,
) -> io::Result<String> {
    let mut secret = [0u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut secret)?;
    let secret = keeper::hex(secret);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let base = format!("http://{}/{secret}/", listener.local_addr()?);
    let folder = Arc::new(folder);

    std::thread::Builder::new()
        .name("videos".into())
        .spawn(move || {
            for client in listener.incoming() {
                let Ok(client) = client else {
                    // Out of file handles, say: not at once again.
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let (folder, secret) = (folder.clone(), secret.clone());
                // One that cannot be answered is dropped; the page asks again.
                let _ = std::thread::Builder::new().spawn(move || {
                    let _ = answer(client, &secret, &*folder);
                });
            }
        })?;

    Ok(base)
}

/// Longer than any request of WebKitGTK's.
const LONGEST: u64 = 16 * 1024;

fn answer(client: TcpStream, secret: &str, folder: &dyn Fn() -> Option<PathBuf>) -> io::Result<()> {
    // For the request only. A paused video stops reading for as long as it
    // is paused.
    client.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lines = BufReader::new(client.try_clone()?.take(LONGEST));
    let mut first = String::new();
    lines.read_line(&mut first)?;

    let mut asked = None;
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line)? == 0 {
            return Ok(());
        }
        if line.trim_end().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("range")
        {
            asked = Some(value.trim().to_string());
        }
    }

    let mut words = first.split_whitespace();
    let (method, target) = (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    );
    if !["GET", "HEAD"].contains(&method) {
        return head(&client, "405 Method Not Allowed", "Content-Length: 0\r\n");
    }

    let missing = || head(&client, "404 Not Found", "Content-Length: 0\r\n");
    let target = target.split(['?', '#']).next().unwrap_or_default();
    let Some(path) = target
        .strip_prefix('/')
        .and_then(|rest| rest.strip_prefix(secret))
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|path| {
            percent_encoding::percent_decode_str(path)
                .decode_utf8()
                .ok()
        })
    else {
        return missing();
    };
    let Some(Ok(file)) = folder().map(|folder| keeper::held(&folder, &path)) else {
        return missing();
    };
    let Ok(mut file) = fs::File::open(file) else {
        return missing();
    };
    let size = file.metadata()?.len();

    let kind = match path.rsplit('.').next().map(str::to_lowercase).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        _ => "application/octet-stream",
    };
    let (status, from, length, part) = match range(asked.as_deref(), size) {
        Range::Whole => ("200 OK", 0, size, String::new()),
        Range::Part(from, to) => (
            "206 Partial Content",
            from,
            to - from + 1,
            format!("Content-Range: bytes {from}-{to}/{size}\r\n"),
        ),
        Range::Bad => {
            let fields = format!("Content-Range: bytes */{size}\r\nContent-Length: 0\r\n");
            return head(&client, "416 Range Not Satisfiable", &fields);
        }
    };

    head(
        &client,
        status,
        &format!(
            "Content-Type: {kind}\r\nAccept-Ranges: bytes\r\n{part}Content-Length: {length}\r\n"
        ),
    )?;
    if method == "GET" {
        file.seek(SeekFrom::Start(from))?;
        io::copy(&mut file.take(length), &mut &client)?;
    }
    Ok(())
}

/// The page may draw what it gets on a canvas, for the small pictures.
fn head(mut client: &TcpStream, status: &str, fields: &str) -> io::Result<()> {
    client.write_all(
        format!(
            "HTTP/1.1 {status}\r\n{fields}Access-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        )
        .as_bytes(),
    )
}

#[cfg(test)]
mod missing {
    use super::has;

    #[test]
    fn a_part_that_is_not_there_is_noticed() {
        assert!(!has(&[c"photo-keeper-has-no-such-element"]));
    }

    // identity is in GStreamer itself, which WebKitGTK cannot be without.
    #[test]
    fn a_part_that_is_there_is_found() {
        assert!(has(&[c"identity"]));
        assert!(!has(&[c"identity", c"photo-keeper-has-no-such-element"]));
    }
}

// Written from a description of what the server must do, not from the code.
#[cfg(test)]
mod tests {
    include!("video/tests.rs");
}
#[cfg(test)]
mod more_tests {
    include!("video/more_tests.rs");
}
