// Where what is read back comes from, and what counts as a photo.

use super::*;

/// The bytes this thread has had fetched from a drive.
#[cfg(target_os = "linux")]
fn fetched() -> u64 {
    let io = fs::read_to_string("/proc/thread-self/io").unwrap();
    let line = io.lines().find_map(|line| line.strip_prefix("read_bytes:"));
    line.unwrap().trim().parse().unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn a_file_just_written_is_read_from_the_drive_each_time() {
    // Beside the test program: the folder for temporary files may be memory.
    let beside = std::env::current_exe().unwrap();
    let file = beside.with_file_name(format!("read-back-{}.bin", std::process::id()));
    let mut bytes = vec![0; 8 << 20];
    fs::File::open("/dev/urandom")
        .unwrap()
        .read_exact(&mut bytes)
        .unwrap();
    // Not synced, as a careless writer leaves it.
    fs::write(&file, &bytes).unwrap();
    let kind = std::process::Command::new("stat")
        .args(["-f", "-c", "%T"])
        .arg(&file)
        .output()
        .unwrap();

    let mut read = Vec::new();
    for _ in 0..3 {
        let before = fetched();
        let sum = hash_file(&file, &AtomicBool::new(false), |_| {}).unwrap();
        read.push(fetched() - before);
        assert_eq!(sum, hex(Sha256::digest(&bytes)));
    }
    let _ = fs::remove_file(&file);

    // Memory has no drive to read from.
    if String::from_utf8_lossy(&kind.stdout).trim() != "tmpfs" {
        assert!(
            read.iter().all(|read| *read >= bytes.len() as u64),
            "{read:?}"
        );
    }
}

/// macOS keeps a file's label on an exFAT drive in a second file beside it.
#[test]
fn a_mac_label_beside_a_photo_is_no_photo() {
    let dir = std::env::temp_dir().join(format!("photo-keeper-label-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".Trashes")).unwrap();
    fs::write(dir.join("IMG_0001.JPG"), b"a photo").unwrap();
    fs::write(dir.join("._IMG_0001.JPG"), b"\x00\x05\x16\x07\x00\x02\x00\x00").unwrap();
    fs::write(dir.join("._mine.JPG"), b"a photo of that name").unwrap();
    fs::write(dir.join(".Trashes/IMG_0002.JPG"), b"thrown away").unwrap();
    fs::create_dir_all(dir.join("$RECYCLE.BIN/S-1-5")).unwrap();
    fs::write(dir.join("$RECYCLE.BIN/S-1-5/$RABC.JPG"), b"thrown away").unwrap();

    let mut names: Vec<_> = items(&dir).unwrap().into_iter().map(|item| item.path).collect();
    names.sort();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(names, ["._mine.JPG", "IMG_0001.JPG"]);
}

#[test]
fn a_path_is_written_as_the_disk_spells_it() {
    let dir = std::env::temp_dir().join(format!("photo-keeper-spelled-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("2026/Nov")).unwrap();
    fs::write(dir.join("2026/Nov/IMG_\u{c9}.HEIC"), b"a photo").unwrap();

    for (asked, real) in [
        ("2026/nov/img_\u{e9}.heic", "2026/Nov/IMG_\u{c9}.HEIC"),
        ("2026/Nov/IMG_\u{c9}.HEIC", "2026/Nov/IMG_\u{c9}.HEIC"),
        ("2026/nov/other.heic", "2026/Nov/other.heic"),
    ] {
        assert_eq!(spelled(&dir, asked), real);
    }
    let _ = fs::remove_dir_all(&dir);
}
