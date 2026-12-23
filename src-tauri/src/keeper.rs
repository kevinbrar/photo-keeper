//! What Photo Keeper adds to the importer: a checksum for every file, a check
//! that the files on disk still match those checksums, and a second copy of
//! the library on another disk.
//!
//! Nothing here talks to the phone and nothing here deletes or overwrites a
//! photo. The rules this module must keep are in DECISIONS.md.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::UNIX_EPOCH,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    Context,
    disks::same_drive,
    land::land,
    library::{Imported, room, there, writable},
    phone::MEDIA,
};

/// The checksums of a folder, kept in the folder so they travel with the disk.
pub const MANIFEST: &str = "photo-keeper-checksums.db";

const CHUNK: usize = 1 << 20;

pub fn hex(digest: impl AsRef<[u8]>) -> String {
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `hash_file` reads from the drive and not from the computer's
/// memory of it. Shown on Linux by a test. On macOS the same is asked for,
/// but nobody has measured it; on Windows it is not. The window says "read
/// back from the drive" only where this is true.
pub const READS_DRIVE: bool = cfg!(target_os = "linux");

/// Have the next read of this file come from the drive. What was written to it
/// goes to the drive first, or the computer has to keep it in memory.
#[cfg(target_os = "linux")]
fn forget(file: &fs::File) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    match file.sync_all() {
        // A disk that can only be read, or has no such thing as syncing.
        Err(e)
            if [libc::EINVAL, libc::EROFS, libc::ENOSYS, libc::EOPNOTSUPP]
                .contains(&e.raw_os_error().unwrap_or(0)) => {}
        synced => synced?,
    }
    // SAFETY: a call about an open file of ours; it touches no memory of ours.
    match unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    }
}

/// F_NOCACHE keeps what this file is read as out of memory. Untested: what an
/// import wrote a moment ago may still be answered from there.
#[cfg(target_os = "macos")]
fn forget(file: &fs::File) -> io::Result<()> {
    use std::os::fd::AsRawFd;

    // SAFETY: a call about an open file of ours; it touches no memory of ours.
    match unsafe { libc::fcntl(file.as_raw_fd(), libc::F_NOCACHE, 1) } {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn forget(_: &fs::File) -> io::Result<()> {
    Ok(())
}

/// The SHA-256 of a file as the drive gives it back now (`READS_DRIVE`).
pub fn hash_file(
    path: &Path,
    cancel: &AtomicBool,
    mut read: impl FnMut(u64),
) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    forget(&file)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK];

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
        }

        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }

        hasher.update(&chunk[..n]);
        read(n as u64);
    }

    Ok(hex(hasher.finalize()))
}

/// A path inside the folder, written with `/` on every system: the same disk
/// is read on a Mac and on Windows.
pub fn relative(folder: &Path, file: &Path) -> Option<String> {
    let inside = file.strip_prefix(folder).ok()?;
    let parts: Option<Vec<&str>> = inside
        .components()
        .map(|part| match part {
            std::path::Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();

    Some(parts?.join("/"))
}

fn absolute(folder: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(folder.to_path_buf(), |path, part| path.join(part))
}

/// Where a checksum came from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    /// The bytes as the phone sent them, hashed during the import.
    Phone,
    /// The file as it was on disk when first seen: it was imported before
    /// checksums were kept, or put in the folder by hand.
    Disk,
}

impl Source {
    fn stored(self) -> &'static str {
        match self {
            Source::Phone => "phone",
            Source::Disk => "disk",
        }
    }
}

pub struct Manifest(rusqlite::Connection);

impl Manifest {
    pub fn open(folder: &Path) -> Result<Self, String> {
        let db = rusqlite::Connection::open(folder.join(MANIFEST))
            .doing("cannot open photo-keeper-checksums.db")?;

        db.busy_timeout(std::time::Duration::from_secs(10))
            .doing("cannot prepare photo-keeper-checksums.db")?;

        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS checksums (
                 path     TEXT PRIMARY KEY,
                 size     INTEGER NOT NULL,
                 sha256   TEXT NOT NULL,
                 source   TEXT NOT NULL,
                 added_at DATETIME DEFAULT CURRENT_TIMESTAMP
             );",
        )
        .doing("cannot prepare photo-keeper-checksums.db")?;

        Ok(Manifest(db))
    }

    /// Write a checksum down. One already there for this path is kept unless
    /// this one comes from the phone: a checksum is what the file is compared
    /// with, so the file itself must never quietly replace it.
    pub fn record(
        &self,
        path: &str,
        size: u64,
        sha256: &str,
        source: Source,
    ) -> Result<(), String> {
        let sql = match source {
            Source::Phone => "INSERT OR REPLACE",
            Source::Disk => "INSERT OR IGNORE",
        };

        self.0
            .execute(
                &format!(
                    "{sql} INTO checksums (path, size, sha256, source) VALUES (?1, ?2, ?3, ?4)"
                ),
                rusqlite::params![path, size as i64, sha256, source.stored()],
            )
            .map(|_| ())
            .doing("cannot record the checksum")
    }

    pub fn all(&self) -> Result<HashMap<String, (u64, String)>, String> {
        self.0
            .prepare("SELECT path, size, sha256 FROM checksums")
            .and_then(|mut sql| {
                sql.query_map([], |row| {
                    Ok((row.get(0)?, (row.get::<_, i64>(1)? as u64, row.get(2)?)))
                })?
                .collect()
            })
            .doing("cannot read photo-keeper-checksums.db")
    }
}

/// A photo or video in the folder.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Inside the folder, with `/`.
    pub path: String,
    pub size: u64,
    /// Seconds since 1970. The import sets it to when the photo was taken.
    pub taken: i64,
    pub video: bool,
}

const VIDEO: [&str; 5] = ["mov", "mp4", "m4v", "avi", "3gp"];

/// The photo or video the library holds at this place, written with `/`.
/// Nothing else: not a path that climbs out, starts at a drive or a root,
/// follows a link out of the folder, or names a file that is not media.
pub fn held(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let plain = |part: &str| {
        let mut parts = Path::new(part).components();
        matches!(parts.next(), Some(std::path::Component::Normal(_))) && parts.next().is_none()
    };
    if !path.split('/').all(plain) {
        return Err("not a file in the library".into());
    }

    let file = absolute(folder, path);
    if !file.is_file() {
        return Err("cannot find the file".into());
    }

    let (Ok(root), Ok(real)) = (folder.canonicalize(), file.canonicalize()) else {
        return Err("cannot find the file".into());
    };
    if !real.starts_with(root) || !is_media(&real) {
        return Err("not a file in the library".into());
    }

    Ok(file)
}

/// Whether the file is a photo or video, by its name.
pub fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA.contains(&e.to_lowercase().as_str()))
}

/// Whether this is the second file macOS keeps on an exFAT or FAT32 drive for
/// a file's labels: `._IMG_0001.JPG`, which is no photo. Known by how it
/// begins, since a photo may be named so too.
fn is_label(path: &Path, name: &str) -> bool {
    let mut start = [0; 4];
    name.starts_with("._")
        && fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut start))
            .is_ok()
        && start == [0, 5, 0x16, 7]
}

/// The path as the disk spells it. One that takes IMG.HEIC and img.heic for
/// one name finds a file under either, and lists it under the first.
pub fn spelled(folder: &Path, relative: &str) -> String {
    let mut at = folder.to_path_buf();
    let mut parts = Vec::new();

    for part in relative.split('/') {
        let mut other = None;
        let mut exact = false;
        for entry in fs::read_dir(&at).into_iter().flatten().flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if name == part {
                exact = true;
                break;
            }
            if name.to_lowercase() == part.to_lowercase() {
                other = Some(name);
            }
        }
        let part = other.filter(|_| !exact).unwrap_or_else(|| part.into());
        at.push(&part);
        parts.push(part);
    }

    parts.join("/")
}

/// Recorded paths that are in no listing, but are a listed file under another
/// spelling: that file's path, by the recorded one.
fn respelled<'a>(
    folder: &Path,
    listed: &[Item],
    recorded: impl Iterator<Item = &'a String>,
) -> HashMap<&'a str, String> {
    let present: HashSet<&str> = listed.iter().map(|item| item.path.as_str()).collect();
    recorded
        .filter(|path| !present.contains(path.as_str()))
        // Found under a name that is not listed: the disk folds case.
        .filter(|path| absolute(folder, path).is_file())
        .map(|path| (path.as_str(), spelled(folder, path)))
        .filter(|(_, real)| present.contains(real.as_str()))
        .collect()
}

/// Every photo and video in the folder, newest first. Hidden folders are
/// passed over, where systems keep what was thrown away, and so is Windows'
/// bin, which is at the top of every drive it has used. The scratch files of
/// a copy do not end like a photo.
pub fn items(folder: &Path) -> Result<Vec<Item>, String> {
    there(folder)?;

    let mut found = Vec::new();
    let mut waiting = vec![folder.to_path_buf()];

    while let Some(dir) = waiting.pop() {
        for entry in fs::read_dir(&dir).doing("cannot read the folder")? {
            let entry = entry.doing("cannot read the folder")?;
            let path = entry.path();
            let name = entry.file_name();

            let Ok(meta) = entry.metadata() else { continue };

            if meta.is_dir() {
                let name = name.to_string_lossy();
                if !name.starts_with('.') && !name.eq_ignore_ascii_case("$RECYCLE.BIN") {
                    waiting.push(path);
                }
                continue;
            }

            let Some(extension) = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_lowercase)
            else {
                continue;
            };

            if !MEDIA.contains(&extension.as_str()) {
                continue;
            }

            if is_label(&path, &name.to_string_lossy()) {
                continue;
            }

            let Some(relative) = relative(folder, &path) else {
                continue;
            };

            found.push(Item {
                path: relative,
                size: meta.len(),
                taken: meta
                    .modified()
                    .ok()
                    .and_then(|when| when.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |since| since.as_secs() as i64),
                video: VIDEO.contains(&extension.as_str()),
            });
        }
    }

    found.sort_by(|a, b| b.taken.cmp(&a.taken).then_with(|| a.path.cmp(&b.path)));
    Ok(found)
}

/// How far a check or a second copy has got.
#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub total_bytes: u64,
    pub name: String,
}

/// One file that is not as it should be, and what is wrong with it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub path: String,
    pub reason: String,
}

/// What checking a folder against its checksums found.
#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// Read back and equal to their checksum.
    pub matched: usize,
    /// Of `matched`, those whose checksum is of the bytes the phone sent.
    pub from_phone: usize,
    /// In the folder with no checksum until now. They are given one, of the
    /// file as it is: this check cannot say they match the phone.
    pub adopted: usize,
    /// Different from their checksum, or gone.
    pub problems: Vec<Problem>,
    pub stopped: bool,
}

/// What an empty file without a checksum is: a name an import was stopped on,
/// or a photo something else has emptied. Never a photo to vouch for.
const EMPTY: &str = "is empty: there is no photo in it";

/// Read every photo and video in the folder back (`hash_file`) and compare it
/// with its checksum.
pub fn check(
    folder: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(&Progress),
) -> Result<Checked, String> {
    let on_disk = items(folder)?;
    let manifest = Manifest::open(folder)?;
    let known = manifest.all()?;

    let phone: HashSet<String> = manifest
        .0
        .prepare("SELECT path FROM checksums WHERE source = 'phone'")
        .and_then(|mut sql| sql.query_map([], |row| row.get(0))?.collect())
        .doing("cannot read photo-keeper-checksums.db")?;

    let mut checked = Checked::default();
    let mut at = Progress {
        total: on_disk.len(),
        total_bytes: on_disk.iter().map(|item| item.size).sum(),
        ..Progress::default()
    };

    let present: HashSet<&str> = on_disk.iter().map(|item| item.path.as_str()).collect();
    let other_names = respelled(folder, &on_disk, known.keys());
    let mut also: HashMap<&str, Vec<&str>> = HashMap::new();
    for (recorded, real) in &other_names {
        also.entry(real.as_str()).or_default().push(recorded);
    }

    for (path, _) in known.iter().filter(|(path, _)| {
        !present.contains(path.as_str()) && !other_names.contains_key(path.as_str())
    }) {
        checked.problems.push(Problem {
            path: path.clone(),
            reason: "missing from the folder".into(),
        });
    }

    for item in &on_disk {
        at.name = item.path.clone();
        progress(&at);

        let before = at.bytes;
        let hashed = hash_file(&absolute(folder, &item.path), cancel, |n| {
            at.bytes += n;
        });
        at.bytes = before + item.size;
        at.done += 1;

        // Its other names have a checksum too, and it has to be that as well.
        let others = also.get(item.path.as_str()).into_iter().flatten();
        if let Ok(sha256) = &hashed {
            for other in others.clone().filter(|other| known[**other].1 != *sha256) {
                checked.problems.push(Problem {
                    path: other.to_string(),
                    reason: "changed since it was copied".into(),
                });
            }
        }

        match (hashed, known.get(&item.path)) {
            (Err(e), _) if e.kind() == io::ErrorKind::Interrupted => {
                checked.stopped = true;
                break;
            }
            (Err(e), _) => checked.problems.push(Problem {
                path: item.path.clone(),
                reason: format!("cannot be read: {e}"),
            }),
            (Ok(sha256), Some((_, expected))) if sha256 == *expected => {
                checked.matched += 1;
                if phone.contains(&item.path) {
                    checked.from_phone += 1;
                }
            }
            (Ok(_), Some(_)) => checked.problems.push(Problem {
                path: item.path.clone(),
                reason: "changed since it was copied".into(),
            }),
            (Ok(_), None) if item.size == 0 => checked.problems.push(Problem {
                path: item.path.clone(),
                reason: EMPTY.into(),
            }),
            (Ok(sha256), None) => {
                manifest.record(&item.path, item.size, &sha256, Source::Disk)?;
                checked.adopted += 1;
            }
        }
    }

    checked.problems.sort_by(|a, b| a.path.cmp(&b.path));
    progress(&at);
    Ok(checked)
}

/// What making the second copy did.
#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Mirrored {
    pub copied: usize,
    /// Already there with the same checksum on record.
    pub already: usize,
    pub bytes: u64,
    pub problems: Vec<Problem>,
    pub stopped: bool,
    /// The second disk ran out of room.
    pub full: bool,
}

/// The second copy is no copy if it is the library, or lies inside it.
fn apart(folder: &Path, second: &Path) -> Result<(), String> {
    let (Ok(a), Ok(b)) = (folder.canonicalize(), second.canonicalize()) else {
        return Err("cannot read the folders".into());
    };

    if a.starts_with(&b) || b.starts_with(&a) {
        return Err("the second copy must be in a different folder, on a different disk".into());
    }

    Ok(())
}

/// Copy every photo and video of `from` that `to` does not hold yet. A file is
/// written beside its place, read back and compared, and only then given its
/// name: `to` never holds a file under its name that did not match.
///
/// Nothing in `to` is replaced or removed. A file there that differs from the
/// one in `from` is reported and left alone.
///
/// Once every photo is there, what `from` has imported is added to `to`'s
/// rollport-library.db, so `to` can take over as the library.
pub fn mirror(
    from: &Path,
    to: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(&Progress),
) -> Result<Mirrored, String> {
    there(to)
        .and_then(|()| writable(to))
        .map_err(|reason| format!("the second copy: {reason}"))?;

    apart(from, to)?;

    // Read before the files are listed: every row is then a file that is
    // already on disk and in the list. A record that cannot be read is said
    // at the end: the photos are copied all the same.
    let imported = Imported::of(from);
    let source = items(from)?;
    let ours = Manifest::open(from)?;
    let theirs = Manifest::open(to)?;
    let known = ours.all()?;
    let held = theirs.all()?;

    let mut mirrored = Mirrored::default();
    let mut at = Progress {
        total: source.len(),
        total_bytes: source.iter().map(|item| item.size).sum(),
        ..Progress::default()
    };

    for item in &source {
        if cancel.load(Ordering::Relaxed) {
            mirrored.stopped = true;
            break;
        }

        at.name = item.path.clone();
        progress(&at);

        let target = absolute(to, &item.path);
        let expected = known.get(&item.path).map(|(_, sha256)| sha256.as_str());
        let before = at.bytes;

        let outcome = if item.size == 0 && expected.is_none() {
            Err(EMPTY.to_string())
        } else if target.exists() {
            match (held.get(&item.path), expected) {
                // The checksums are what was written down, not what is there
                // now: a file cut short since then is not the same file.
                (Some((size, theirs)), Some(ours))
                    if theirs == ours
                        && *size == item.size
                        && target.metadata().is_ok_and(|file| file.len() == item.size) =>
                {
                    Ok(false)
                }
                (Some(_), Some(_)) => Err("the second copy holds a different file".to_string()),
                // One side has no checksum yet: compare the files themselves.
                _ => same(&absolute(from, &item.path), &target, cancel).and_then(|sha256| {
                    ours.record(&item.path, item.size, &sha256, Source::Disk)?;
                    theirs.record(&item.path, item.size, &sha256, Source::Disk)?;
                    Ok(false)
                }),
            }
        } else if room(to) < item.size {
            mirrored.full = true;
            break;
        } else {
            send(
                &absolute(from, &item.path),
                &target,
                expected,
                item,
                cancel,
                |n| {
                    at.bytes += n;
                },
            )
            .and_then(|sha256| {
                if expected.is_none() {
                    ours.record(&item.path, item.size, &sha256, Source::Disk)?;
                }
                theirs.record(&item.path, item.size, &sha256, Source::Disk)?;
                Ok(true)
            })
        };

        at.bytes = before + item.size;
        at.done += 1;

        match outcome {
            Ok(true) => {
                mirrored.copied += 1;
                mirrored.bytes += item.size;
            }
            Ok(false) => mirrored.already += 1,
            Err(reason) if reason == "stopped" => {
                mirrored.stopped = true;
                break;
            }
            Err(reason) => mirrored.problems.push(Problem {
                path: item.path.clone(),
                reason,
            }),
        }
    }

    // A photo the library has lost is in no list of files to copy, yet the
    // library still says it was imported.
    if !mirrored.stopped && !mirrored.full {
        let present: HashSet<&str> = source.iter().map(|item| item.path.as_str()).collect();
        let other_names = respelled(from, &source, known.keys());
        let mut missing: Vec<&String> = known
            .keys()
            .filter(|path| {
                !present.contains(path.as_str()) && !other_names.contains_key(path.as_str())
            })
            .collect();
        missing.sort();

        for path in missing {
            mirrored.problems.push(Problem {
                path: path.clone(),
                reason: "missing from the library".into(),
            });
        }
    }

    // What the library has imported goes along only once every photo has:
    // a second copy that says it holds a photo it lacks would never fetch it
    // from the phone if it had to become the library.
    let whole = !mirrored.stopped && !mirrored.full && mirrored.problems.is_empty();
    let carried = match imported {
        Ok(Some(imported)) if whole => imported.carry(to),
        Ok(_) => Ok(()),
        Err(reason) => Err(format!("in the library: {reason}")),
    };
    if let Err(reason) = carried {
        mirrored.problems.push(Problem {
            path: "rollport-library.db".into(),
            reason,
        });
    }

    progress(&at);
    Ok(mirrored)
}

fn told(e: io::Error) -> String {
    if e.kind() == io::ErrorKind::Interrupted {
        "stopped".into()
    } else {
        e.to_string()
    }
}

/// The checksum two files share, or why they do not.
fn same(a: &Path, b: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let first = hash_file(a, cancel, |_| {}).map_err(told)?;
    let second = hash_file(b, cancel, |_| {}).map_err(told)?;

    if first == second {
        Ok(first)
    } else {
        Err("the second copy holds a different file".into())
    }
}

/// Copy one file and prove the copy. Answers its checksum.
fn send(
    from: &Path,
    target: &Path,
    expected: Option<&str>,
    item: &Item,
    cancel: &AtomicBool,
    mut wrote: impl FnMut(u64),
) -> Result<String, String> {
    let Some(parent) = target.parent() else {
        return Err("has no folder".into());
    };
    fs::create_dir_all(parent).doing("cannot make the folder")?;

    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let partial = parent.join(format!(".{name}.keeper-partial"));

    struct Partial<'a>(Option<&'a Path>);
    impl Drop for Partial<'_> {
        fn drop(&mut self) {
            if let Some(path) = self.0 {
                let _ = fs::remove_file(path);
            }
        }
    }
    let mut clean = Partial(Some(&partial));

    let mut source = fs::File::open(from).doing("cannot read the original")?;
    let mut sink = fs::File::create(&partial).doing("cannot write the copy")?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK];

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }

        let n = source.read(&mut chunk).doing("cannot read the original")?;
        if n == 0 {
            break;
        }

        hasher.update(&chunk[..n]);
        sink.write_all(&chunk[..n]).doing("cannot write the copy")?;
        wrote(n as u64);
    }

    sink.sync_all().doing("cannot write the copy")?;
    drop(sink);

    let read = hex(hasher.finalize());

    if expected.is_some_and(|expected| expected != read) {
        return Err("the original has changed since it was copied from the phone".into());
    }

    let landed = hash_file(&partial, cancel, |_| {}).map_err(told)?;
    if landed != read {
        return Err("the copy did not match the original".into());
    }

    // Never over a file that appeared meanwhile.
    match land(&partial, target) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err("the second copy holds a different file".into());
        }
        landed => landed.doing("cannot name the copy")?,
    }
    clean.0 = None;

    let _ = fs::File::options()
        .write(true)
        .open(target)
        .and_then(|done| {
            done.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(item.taken.max(0) as u64))
        });

    Ok(read)
}

/// What the window says about whether the phone's photos can go.
#[derive(Serialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Safety {
    pub library: Checked,
    /// None when no second copy is set up, or its disk is not plugged in.
    pub second: Option<Checked>,
    /// Photos in the library that the second copy does not hold.
    pub only_here: usize,
    /// Both copies are on one physical drive: one failure would take both.
    /// None when that cannot be told.
    pub same_disk: Option<bool>,
    pub reads_drive: bool,
}

/// Check the library, and the second copy when it is there.
pub fn safety(
    folder: &Path,
    second: Option<&Path>,
    cancel: &AtomicBool,
    mut progress: impl FnMut(&str, &Progress),
) -> Result<Safety, String> {
    let library = check(folder, cancel, |at| progress("library", at))?;

    let second = second.filter(|path| there(path).is_ok() && !library.stopped);
    let Some(second) = second else {
        return Ok(Safety {
            library,
            reads_drive: READS_DRIVE,
            ..Safety::default()
        });
    };

    apart(folder, second)?;

    let checked = check(second, cancel, |at| progress("second", at))?;

    let ours = Manifest::open(folder)?.all()?;
    let theirs = Manifest::open(second)?.all()?;
    let only_here = ours
        .iter()
        .filter(|(path, (_, sha256))| theirs.get(*path).is_none_or(|(_, other)| other != sha256))
        .count();

    Ok(Safety {
        library,
        second: Some(checked),
        only_here,
        same_disk: same_drive(folder, second),
        reads_drive: READS_DRIVE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        library::{Library, read_folder},
        state::{Kind, Media, Settings, Takes},
    };

    static GO: AtomicBool = AtomicBool::new(false);

    fn folder(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "photo-keeper-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn put(folder: &Path, relative: &str, bytes: &[u8]) {
        let path = absolute(folder, relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// A library as an import leaves it: files, and the phone's checksums.
    fn library(name: &str) -> PathBuf {
        let path = folder(name);
        let manifest = Manifest::open(&path).unwrap();

        for (relative, bytes) in [
            ("2024/05/IMG_0001.HEIC", &b"a photo"[..]),
            ("2024/05/IMG_0002.MOV", &b"a video, rather longer"[..]),
            ("2025/01/IMG_0003.JPG", &b"another"[..]),
        ] {
            put(&path, relative, bytes);
            manifest
                .record(
                    relative,
                    bytes.len() as u64,
                    &hex(Sha256::digest(bytes)),
                    Source::Phone,
                )
                .unwrap();
        }

        path
    }

    #[test]
    fn the_checksum_is_sha256_as_everyone_else_computes_it() {
        // The published test vector for "abc" (FIPS 180-2).
        let path = folder("vector");
        put(&path, "abc.jpg", b"abc");

        assert_eq!(
            hash_file(&path.join("abc.jpg"), &GO, |_| {}).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn paths_are_written_the_same_on_every_system() {
        let path = folder("paths");
        let file = path.join("2024").join("05").join("IMG_0001.HEIC");

        assert_eq!(relative(&path, &file).unwrap(), "2024/05/IMG_0001.HEIC");
        assert_eq!(absolute(&path, "2024/05/IMG_0001.HEIC"), file);
    }

    #[test]
    fn items_are_photos_and_videos_and_nothing_else() {
        let path = library("items");
        put(&path, "notes.txt", b"not media");
        put(&path, ".IMG_0009.JPG.partial", b"half a photo");
        put(&path, ".hidden/IMG_0010.JPG", b"hidden");

        let found = items(&path).unwrap();

        assert_eq!(found.len(), 3);
        assert_eq!(found.iter().filter(|item| item.video).count(), 1);
    }

    #[test]
    fn an_untouched_library_matches() {
        let path = library("clean");

        let checked = check(&path, &GO, |_| {}).unwrap();

        assert_eq!(
            (checked.matched, checked.from_phone, checked.adopted),
            (3, 3, 0)
        );
        assert!(checked.problems.is_empty());
    }

    #[test]
    fn one_flipped_bit_is_found() {
        let path = library("bitrot");
        put(&path, "2024/05/IMG_0001.HEIC", b"a phoso");

        let checked = check(&path, &GO, |_| {}).unwrap();

        assert_eq!(checked.matched, 2);
        assert_eq!(
            checked.problems,
            [Problem {
                path: "2024/05/IMG_0001.HEIC".into(),
                reason: "changed since it was copied".into()
            }]
        );
    }

    #[test]
    fn a_changed_file_never_replaces_its_checksum() {
        let path = library("stays");
        put(&path, "2024/05/IMG_0001.HEIC", b"a phoso");

        check(&path, &GO, |_| {}).unwrap();
        let again = check(&path, &GO, |_| {}).unwrap();

        assert_eq!(again.problems.len(), 1);
    }

    #[test]
    fn a_missing_file_is_found() {
        let path = library("missing");
        fs::remove_file(absolute(&path, "2025/01/IMG_0003.JPG")).unwrap();

        let checked = check(&path, &GO, |_| {}).unwrap();

        assert_eq!(checked.matched, 2);
        assert_eq!(checked.problems[0].reason, "missing from the folder");
    }

    #[test]
    fn a_file_with_no_checksum_is_adopted_and_not_called_the_phones() {
        let path = library("adopted");
        put(&path, "old/IMG_0100.JPG", b"from before");

        let first = check(&path, &GO, |_| {}).unwrap();
        let second = check(&path, &GO, |_| {}).unwrap();

        assert_eq!((first.matched, first.adopted), (3, 1));
        assert_eq!(
            (second.matched, second.from_phone, second.adopted),
            (4, 3, 0)
        );
    }

    #[test]
    fn the_second_copy_is_the_same_bytes_dates_and_checksums() {
        let from = library("from");
        let to = folder("to");

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!((mirrored.copied, mirrored.already), (3, 0));
        assert!(mirrored.problems.is_empty());

        for item in items(&from).unwrap() {
            assert_eq!(
                fs::read(absolute(&from, &item.path)).unwrap(),
                fs::read(absolute(&to, &item.path)).unwrap()
            );
        }

        assert_eq!(items(&from).unwrap(), items(&to).unwrap());
        assert_eq!(
            Manifest::open(&from).unwrap().all().unwrap(),
            Manifest::open(&to).unwrap().all().unwrap()
        );
        assert_eq!(check(&to, &GO, |_| {}).unwrap().matched, 3);
        // It imported nothing, so the second copy is no library either.
        assert!(Library::open(&to).unwrap().is_none());
    }

    #[test]
    fn a_second_run_copies_only_what_is_new() {
        let from = library("more");
        let to = folder("more-to");
        mirror(&from, &to, &GO, |_| {}).unwrap();
        put(&from, "2025/02/IMG_0004.JPG", b"new");

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!((mirrored.copied, mirrored.already), (1, 3));
    }

    #[test]
    fn a_damaged_original_is_not_copied() {
        let from = library("damaged");
        let to = folder("damaged-to");
        put(&from, "2024/05/IMG_0001.HEIC", b"a phoso");

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.copied, 2);
        assert_eq!(mirrored.problems.len(), 1);
        assert!(!absolute(&to, "2024/05/IMG_0001.HEIC").exists());
        assert!(!absolute(&to, "2024/05/.IMG_0001.HEIC.keeper-partial").exists());
    }

    #[test]
    fn a_different_file_in_the_second_copy_is_left_alone() {
        let from = library("differs");
        let to = folder("differs-to");
        put(&to, "2024/05/IMG_0001.HEIC", b"hers, not ours");

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.copied, 2);
        assert_eq!(
            mirrored.problems[0].reason,
            "the second copy holds a different file"
        );
        assert_eq!(
            fs::read(absolute(&to, "2024/05/IMG_0001.HEIC")).unwrap(),
            b"hers, not ours"
        );
    }

    #[test]
    fn the_second_copy_cannot_be_inside_the_library() {
        let from = library("inside");
        let to = from.join("copy");
        fs::create_dir_all(&to).unwrap();

        assert!(mirror(&from, &to, &GO, |_| {}).is_err());
        assert!(mirror(&from, &from, &GO, |_| {}).is_err());
    }

    #[test]
    fn a_second_copy_on_the_same_disk_is_said_to_be() {
        let from = library("same-disk");
        let to = folder("same-disk-to");
        mirror(&from, &to, &GO, |_| {}).unwrap();

        // Both are in the temporary folder, so on one disk.
        let said = safety(&from, Some(&to), &GO, |_, _| {}).unwrap();
        assert_eq!(said.same_disk, Some(true));
        // The library is not a second copy of itself.
        assert!(safety(&from, Some(&from), &GO, |_, _| {}).is_err());
    }

    #[test]
    fn only_a_photo_inside_the_library_can_be_opened() {
        let path = library("held");
        put(&path, "notes.txt", b"not media");
        let outside = folder("held-outside");
        put(&outside, "SECRET.JPG", b"not ours");
        let name = outside.file_name().unwrap().to_str().unwrap();

        assert_eq!(
            held(&path, "2024/05/IMG_0001.HEIC").unwrap(),
            path.join("2024").join("05").join("IMG_0001.HEIC")
        );

        assert!(held(&path, &format!("../{name}/SECRET.JPG")).is_err());
        assert!(held(&path, outside.join("SECRET.JPG").to_str().unwrap()).is_err());
        assert!(held(&path, "2024//05/IMG_0001.HEIC").is_err());
        assert!(held(&path, "2024/05/./IMG_0001.HEIC").is_err());
        assert!(held(&path, "notes.txt").is_err());
        assert!(held(&path, "2024/05/MISSING.JPG").is_err());
        assert!(held(&path, "2024/05").is_err());

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("SECRET.JPG"), path.join("LINK.JPG")).unwrap();
            assert!(held(&path, "LINK.JPG").is_err());
        }
    }

    #[test]
    fn a_check_counts_every_file_and_byte_as_it_goes() {
        let path = library("check-progress");
        let mut seen = Vec::new();

        check(&path, &GO, |at| seen.push(at.clone())).unwrap();

        assert!(seen.iter().all(|at| (at.total, at.total_bytes) == (3, 36)));
        let last = seen.last().unwrap();
        assert_eq!((last.done, last.bytes), (3, 36));
        assert!(seen.windows(2).all(|two| two[0].bytes <= two[1].bytes));
    }

    #[test]
    fn a_second_copy_counts_every_file_and_byte_as_it_goes() {
        let from = library("mirror-progress");
        let to = folder("mirror-progress-to");
        let mut seen = Vec::new();

        let mirrored = mirror(&from, &to, &GO, |at| seen.push(at.clone())).unwrap();

        assert_eq!((mirrored.copied, mirrored.bytes), (3, 36));

        assert!(seen.iter().all(|at| (at.total, at.total_bytes) == (3, 36)));
        let last = seen.last().unwrap();
        assert_eq!((last.done, last.bytes), (3, 36));
        assert!(seen.windows(2).all(|two| two[0].bytes <= two[1].bytes));
    }

    #[test]
    fn a_stopped_check_is_stopped_and_blames_no_file() {
        let path = library("check-stop");
        let stop = AtomicBool::new(true);

        let checked = check(&path, &stop, |_| {}).unwrap();

        assert!(checked.stopped);
        assert_eq!(checked.matched, 0);
        assert!(checked.problems.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_is_a_problem_not_a_stop() {
        use std::os::unix::fs::PermissionsExt;

        let path = library("unreadable");
        let file = path.join("2025").join("01").join("IMG_0003.JPG");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        // Root reads everything; the test says nothing there.
        if fs::read(&file).is_ok() {
            return;
        }

        let checked = check(&path, &GO, |_| {}).unwrap();

        assert!(!checked.stopped);
        assert_eq!(checked.matched, 2);
        assert_eq!(checked.problems.len(), 1);
        assert_eq!(checked.problems[0].path, "2025/01/IMG_0003.JPG");
        assert!(checked.problems[0].reason.starts_with("cannot be read"));
    }

    #[test]
    fn only_being_stopped_reads_as_stopped() {
        assert_eq!(told(io::Error::from(io::ErrorKind::Interrupted)), "stopped");
        assert_ne!(told(io::Error::from(io::ErrorKind::NotFound)), "stopped");
        assert!(!told(io::Error::from(io::ErrorKind::NotFound)).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_second_copy_on_another_disk_is_not_said_to_share_one() {
        use std::os::unix::fs::MetadataExt;

        let from = library("other-disk");
        let to = Path::new("/dev/shm").join(format!("photo-keeper-other-{}", std::process::id()));
        // Without a second filesystem to hand there is nothing to tell apart.
        if fs::create_dir_all(&to).is_err()
            || fs::metadata(&to).unwrap().dev() == fs::metadata(&from).unwrap().dev()
        {
            return;
        }

        mirror(&from, &to, &GO, |_| {}).unwrap();
        let said = safety(&from, Some(&to), &GO, |_, _| {}).unwrap();
        let _ = fs::remove_dir_all(&to);

        // Not on a drive at all, so the most that can be said is "cannot tell".
        assert_eq!(said.same_disk, None);
        assert_eq!(said.second.unwrap().matched, 3);
    }

    #[test]
    fn a_second_copy_whose_record_differs_is_not_taken_for_the_same() {
        for (name, size, sha256) in [
            // Another checksum for the same size.
            ("differs-sum", 7, "0".repeat(64)),
            // The same checksum for another size.
            ("differs-size", 8, hex(Sha256::digest(b"another"))),
        ] {
            let from = library(name);
            let to = folder(&format!("{name}-to"));
            mirror(&from, &to, &GO, |_| {}).unwrap();
            Manifest::open(&to)
                .unwrap()
                .record("2025/01/IMG_0003.JPG", size, &sha256, Source::Phone)
                .unwrap();

            let again = mirror(&from, &to, &GO, |_| {}).unwrap();

            assert_eq!((again.copied, again.already), (0, 2), "{name}");
            assert_eq!(again.problems.len(), 1, "{name}");
            assert_eq!(again.problems[0].path, "2025/01/IMG_0003.JPG");
        }
    }

    #[test]
    fn a_second_copy_that_is_not_there_or_not_reached_is_not_checked() {
        let from = library("no-second");
        let gone = from.with_extension("gone");

        let said = safety(&from, Some(&gone), &GO, |_, _| {}).unwrap();
        assert_eq!(said.library.matched, 3);
        assert!(said.second.is_none());

        // A check stopped in the library says nothing of the second copy.
        let to = folder("no-second-to");
        mirror(&from, &to, &GO, |_| {}).unwrap();
        let stop = AtomicBool::new(true);
        let said = safety(&from, Some(&to), &stop, |_, _| {}).unwrap();
        assert!(said.library.stopped);
        assert!(said.second.is_none());
    }

    #[test]
    fn stopping_leaves_no_half_file() {
        let from = library("stop");
        let to = folder("stop-to");
        let stop = AtomicBool::new(true);

        let mirrored = mirror(&from, &to, &stop, |_| {}).unwrap();

        assert!(mirrored.stopped);
        assert!(items(&to).unwrap().is_empty());
    }

    #[test]
    fn safety_counts_what_only_the_library_holds() {
        let from = library("safety");
        let to = folder("safety-to");
        mirror(&from, &to, &GO, |_| {}).unwrap();
        put(&from, "2025/02/IMG_0004.JPG", b"new");

        let said = safety(&from, Some(&to), &GO, |_, _| {}).unwrap();

        assert_eq!(said.library.matched, 3);
        assert_eq!(said.library.adopted, 1);
        assert_eq!(said.second.unwrap().matched, 3);
        assert_eq!(said.only_here, 1);
    }

    #[test]
    fn safety_without_a_second_copy_says_so() {
        let from = library("alone");

        let said = safety(&from, None, &GO, |_, _| {}).unwrap();

        assert!(said.second.is_none());
        assert_eq!(said.library.matched, 3);
    }

    /// A library as an import leaves it, with what it took from the phone
    /// written down, in a layout of its own, a while ago.
    fn imported(name: &str) -> PathBuf {
        let path = library(name);
        let library = Library::create(&path).unwrap();
        library
            .seed_settings(&Settings {
                layout: "{taken:%Y}/{name}".into(),
                takes: Takes::of([Kind::Photo]),
            })
            .unwrap();

        for (n, phone) in [
            "/DCIM/100APPLE/IMG_0001.HEIC",
            "/DCIM/100APPLE/IMG_0002.MOV",
            "/DCIM/101APPLE/IMG_0003.JPG",
        ]
        .into_iter()
        .enumerate()
        {
            library
                .record(&Media {
                    path: phone.into(),
                    size: 10 + n as u64,
                    mtime: chrono::DateTime::from_timestamp(1_700_000_000 + n as i64, 300_000_000)
                        .unwrap()
                        .naive_utc(),
                    ..Media::at("", "2024-01-01 00:00:00")
                })
                .unwrap();
        }

        rusqlite::Connection::open(path.join("rollport-library.db"))
            .unwrap()
            .execute("UPDATE media SET synced_at = '2024-01-02 03:04:05'", [])
            .unwrap();

        path
    }

    /// If the first drive dies, the second copy becomes the library: an
    /// import into it fetches only what neither holds, named the same way.
    #[test]
    fn a_second_copy_can_take_over_as_the_library() {
        let from = imported("over");
        let to = folder("over-to");

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();
        assert!(mirrored.problems.is_empty());

        let (ours, theirs) = (read_folder(&from).unwrap(), read_folder(&to).unwrap());
        assert_eq!(theirs.keys.len(), 3);
        assert_eq!(theirs.keys, ours.keys);
        // When the library last imported, not when the copy was made.
        assert_eq!(ours.last, Some(1_704_164_645));
        assert_eq!(theirs.last, ours.last);
        assert_eq!(theirs.settings.layout, "{taken:%Y}/{name}");
        assert_eq!(theirs.settings.takes, Takes::of([Kind::Photo]));

        // A second run adds nothing twice.
        mirror(&from, &to, &GO, |_| {}).unwrap();
        assert_eq!(read_folder(&to).unwrap().keys, ours.keys);
    }

    /// A second copy that lacks a photo must not say it was imported: as
    /// the library it would never fetch that photo from the phone again.
    #[test]
    fn a_second_copy_that_misses_a_photo_takes_no_record() {
        let from = imported("misses");
        let to = folder("misses-to");
        put(&from, "2024/05/IMG_0001.HEIC", b"a phoso");

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.problems.len(), 1);
        assert!(Library::open(&to).unwrap().is_none());
    }

    #[test]
    fn a_stopped_second_copy_takes_no_record() {
        let from = imported("stops");
        let to = folder("stops-to");

        let mirrored = mirror(&from, &to, &AtomicBool::new(true), |_| {}).unwrap();

        assert!(mirrored.stopped);
        assert!(Library::open(&to).unwrap().is_none());
    }

    /// The second copy's own records and settings are added to, never
    /// changed or removed.
    #[test]
    fn what_the_second_copy_already_records_stays() {
        let from = imported("keeps");
        let to = folder("keeps-to");
        let own = Media {
            path: "/DCIM/100APPLE/IMG_9999.JPG".into(),
            size: 99,
            mtime: chrono::DateTime::from_timestamp(1_600_000_000, 0)
                .unwrap()
                .naive_utc(),
            ..Media::at("", "2024-01-01 00:00:00")
        };
        let theirs = Library::create(&to).unwrap();
        theirs
            .seed_settings(&Settings {
                layout: "{name}".into(),
                takes: Takes::of([Kind::Video]),
            })
            .unwrap();
        theirs.record(&own).unwrap();
        drop(theirs);

        mirror(&from, &to, &GO, |_| {}).unwrap();

        let facts = read_folder(&to).unwrap();
        assert_eq!(facts.keys.len(), 4);
        assert!(facts.keys.contains(&crate::state::key(&own)));
        assert!(read_folder(&from).unwrap().keys.is_subset(&facts.keys));
        assert_eq!(facts.settings.layout, "{name}");
        assert_eq!(facts.settings.takes, Takes::of([Kind::Video]));
    }

    /// A record that could not be written is said, not passed over: she
    /// would otherwise believe the second copy can take over.
    #[test]
    fn a_record_that_cannot_be_written_is_a_problem() {
        let from = imported("unwritten");
        let to = folder("unwritten-to");
        fs::write(to.join("rollport-library.db"), b"not a database at all").unwrap();

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.copied, 3);
        assert_eq!(mirrored.problems.len(), 1);
        assert_eq!(mirrored.problems[0].path, "rollport-library.db");
        assert_eq!(
            fs::read(to.join("rollport-library.db")).unwrap(),
            b"not a database at all"
        );
    }

    /// The photos matter more than the record of them: a library whose
    /// record cannot be read is still copied, and the record is said.
    #[test]
    fn a_record_that_cannot_be_read_does_not_hold_the_photos_back() {
        let from = library("unread");
        let to = folder("unread-to");
        fs::write(from.join("rollport-library.db"), b"not a database at all").unwrap();

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.copied, 3);
        assert_eq!(mirrored.problems.len(), 1);
        assert_eq!(mirrored.problems[0].path, "rollport-library.db");
        assert!(mirrored.problems[0].reason.starts_with("in the library: "));
        assert!(Library::open(&to).unwrap().is_none());
    }

    /// A photo the library has lost is still in its record. Carried, the
    /// second copy would say it holds a photo that only the phone has.
    #[test]
    fn a_library_that_lost_a_photo_gives_no_record() {
        let from = imported("lost");
        let to = folder("lost-to");
        fs::remove_file(absolute(&from, "2024/05/IMG_0001.HEIC")).unwrap();

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.copied, 2);
        assert_eq!(mirrored.problems.len(), 1);
        assert_eq!(mirrored.problems[0].path, "2024/05/IMG_0001.HEIC");
        assert_eq!(mirrored.problems[0].reason, "missing from the library");
        assert!(Library::open(&to).unwrap().is_none());
    }

    /// A run that was stopped has not looked: it blames no file.
    #[test]
    fn a_stopped_second_copy_calls_no_photo_lost() {
        let from = imported("lost-stop");
        let to = folder("lost-stop-to");
        fs::remove_file(absolute(&from, "2024/05/IMG_0001.HEIC")).unwrap();

        let mirrored = mirror(&from, &to, &AtomicBool::new(true), |_| {}).unwrap();

        assert!(mirrored.stopped);
        assert!(mirrored.problems.is_empty());
    }

    /// A file cut short in the second copy still has its old checksum
    /// written down. It is not taken for the photo, and no record says so.
    #[test]
    fn a_second_copy_cut_short_gives_no_record() {
        let from = library("short");
        let to = folder("short-to");
        mirror(&from, &to, &GO, |_| {}).unwrap();
        put(&to, "2024/05/IMG_0002.MOV", b"a video");
        Library::create(&from).unwrap();

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.already, 2);
        assert_eq!(mirrored.problems.len(), 1);
        assert_eq!(mirrored.problems[0].path, "2024/05/IMG_0002.MOV");
        assert!(Library::open(&to).unwrap().is_none());
        assert_eq!(
            fs::read(absolute(&to, "2024/05/IMG_0002.MOV")).unwrap(),
            b"a video"
        );
    }

    /// A link in the second copy's folder is not followed to write into
    /// some other library.
    #[cfg(unix)]
    #[test]
    fn a_record_is_not_written_through_a_link() {
        let from = imported("link");
        let to = folder("link-to");
        let other = folder("link-other");
        Library::create(&other).unwrap();
        std::os::unix::fs::symlink(
            other.join("rollport-library.db"),
            to.join("rollport-library.db"),
        )
        .unwrap();

        let mirrored = mirror(&from, &to, &GO, |_| {}).unwrap();

        assert_eq!(mirrored.problems.len(), 1);
        assert_eq!(mirrored.problems[0].path, "rollport-library.db");
        assert!(read_folder(&other).unwrap().keys.is_empty());
    }
}

#[cfg(test)]
mod reading {
    include!("keeper/reading.rs");
}
