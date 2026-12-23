//! The last step of a copy: a file that is whole, synced and checked is given
//! its name. The name stands for nothing before that, so whatever ends the app
//! or the computer, no photo's name is ever on an empty or a half file. And
//! never over a file that has the name already.

use std::{fs, io, path::Path, sync::Mutex};

/// Rename `whole` to `name`, unless something has that name: then
/// `AlreadyExists`, and nothing has changed.
pub fn land(whole: &Path, name: &Path) -> io::Result<()> {
    match rename_new(whole, name) {
        Err(e) if unsupported(&e) => without_help(whole, name)?,
        landed => landed?,
    }

    // The folder's list of names is written too, where a folder can be synced:
    // the record that says the photo is here must not outlive its name.
    #[cfg(unix)]
    if let Some(folder) = name.parent() {
        let _ = fs::File::open(folder).and_then(|folder| folder.sync_all());
    }
    Ok(())
}

/// For a disk that cannot refuse a taken name itself, but can give one file a
/// second name, and refuses a taken one for that.
fn without_help(whole: &Path, name: &Path) -> io::Result<()> {
    match fs::hard_link(whole, name) {
        Ok(()) => fs::remove_file(whole),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => looking_first(whole, name),
    }
}

/// For a disk that can do neither, as FAT32 and exFAT may be on a Mac: look,
/// then name, one landing at a time. Only another program that makes the same
/// name in that instant could come between.
fn looking_first(whole: &Path, name: &Path) -> io::Result<()> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    let _held = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    match name.symlink_metadata() {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(whole, name),
        Err(e) => Err(e),
    }
}

#[cfg(unix)]
fn unsupported(e: &io::Error) -> bool {
    e.raw_os_error().is_some_and(|code| {
        code == libc::EINVAL
            || code == libc::ENOSYS
            || code == libc::ENOTSUP
            || code == libc::EOPNOTSUPP
    })
}

#[cfg(windows)]
fn unsupported(_: &io::Error) -> bool {
    false
}

#[cfg(unix)]
fn rename_new(whole: &Path, name: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};

    let whole = CString::new(whole.as_os_str().as_bytes())?;
    let name = CString::new(name.as_os_str().as_bytes())?;

    // SAFETY: both are strings that end in a null and live through the call.
    #[cfg(target_os = "linux")]
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            whole.as_ptr(),
            libc::AT_FDCWD,
            name.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    // SAFETY: as above.
    #[cfg(target_os = "macos")]
    let done = unsafe { libc::renamex_np(whole.as_ptr(), name.as_ptr(), libc::RENAME_EXCL) };

    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Windows refuses a taken name unless it is told to replace.
#[cfg(windows)]
fn rename_new(whole: &Path, name: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let wide = |path: &Path| -> io::Result<Vec<u16>> {
        let path = std::path::absolute(path)?;
        let text: Vec<u16> = path.as_os_str().encode_wide().collect();
        // In this form a path may be longer than 260 letters.
        let drive = text.get(1) == Some(&u16::from(b':'));
        let start = if drive { r"\\?\" } else { "" };
        Ok(start.encode_utf16().chain(text).chain([0]).collect())
    };
    let (whole, name) = (wide(whole)?, wide(name)?);

    // SAFETY: both are strings that end in a null and live through the call.
    if unsafe { MoveFileExW(whole.as_ptr(), name.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_name_is_refused_and_both_files_stay() {
        type Way = fn(&Path, &Path) -> io::Result<()>;
        for (way, land) in [
            ("land", land as Way),
            ("without_help", without_help),
            ("looking_first", looking_first),
        ] {
            let dir =
                std::env::temp_dir().join(format!("photo-keeper-{way}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            let [new, name, free] = ["new", "taken.JPG", "free.JPG"].map(|name| dir.join(name));
            fs::write(&new, b"new").unwrap();
            fs::write(&name, b"a photo").unwrap();

            let refused = land(&new, &name).unwrap_err();
            assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists, "{way}");
            assert_eq!(fs::read(&name).unwrap(), b"a photo");
            assert_eq!(fs::read(&new).unwrap(), b"new");

            land(&new, &free).unwrap();
            assert_eq!(fs::read(&free).unwrap(), b"new");
            assert!(!new.exists());
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_a_disk_that_cannot_is_helped() {
        let said = |code| unsupported(&io::Error::from_raw_os_error(code));
        assert!(
            [libc::EINVAL, libc::ENOSYS, libc::ENOTSUP, libc::EOPNOTSUPP].map(said) == [true; 4]
        );
        assert!([libc::EEXIST, libc::EACCES, libc::ENOSPC, libc::EIO].map(said) == [false; 4]);
    }
}
