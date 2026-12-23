//! Whether two folders sit on one physical drive, where one failure takes
//! both. Two partitions, two btrfs subvolumes or an encrypted volume and its
//! neighbour all have device numbers of their own, so those cannot tell: on
//! Linux the kernel is asked what each mount is made of, down to the drive.
//!
//! macOS has the same question under other names and is not answered here yet:
//! two APFS volumes of one container, or two partitions, look like two disks.
//! `diskutil info -plist <mount point>` gives `ParentWholeDisk`, and for APFS
//! `APFSPhysicalStores`, whose own `ParentWholeDisk` is the drive. Windows
//! has IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS. Until then the answer there is
//! "cannot tell", never "two drives".

use std::path::Path;

/// Some(true): one failure takes both. Some(false): certainly two drives.
/// None: nobody can tell, and the window says so.
pub fn same_drive(a: &Path, b: &Path) -> Option<bool> {
    let (a, b) = (a.canonicalize().ok()?, b.canonicalize().ok()?);

    if one_volume(&a, &b) {
        return Some(true);
    }

    #[cfg(target_os = "linux")]
    return match linux::one_drive(Path::new("/"), &a, &b) {
        Some(false) if !(linux::reached(&a) && linux::reached(&b)) => None,
        answer => answer,
    };

    #[cfg(not(target_os = "linux"))]
    None
}

/// Whether a folder is where Linux puts drives that come and go, but no drive
/// is mounted there now. If the folder exists all the same, it is one on the
/// system disk with the drive's name, and photos put in it are not on the
/// drive. False elsewhere: macOS and Windows take the place away with the drive.
pub fn drive_away(folder: &Path) -> bool {
    #[cfg(target_os = "linux")]
    return linux::nothing_mounted(Path::new("/"), folder);

    #[cfg(not(target_os = "linux"))]
    {
        let _ = folder;
        false
    }
}

/// Whether both are on one mounted volume, which is one drive at most.
#[cfg(unix)]
fn one_volume(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((a.metadata(), b.metadata()), (Ok(a), Ok(b)) if a.dev() == b.dev())
}

/// By the drive letter.
#[cfg(not(unix))]
fn one_volume(a: &Path, b: &Path) -> bool {
    let drive = |path: &Path| match path.components().next() {
        Some(std::path::Component::Prefix(prefix)) => Some(prefix.as_os_str().to_owned()),
        _ => None,
    };
    matches!((drive(a), drive(b)), (Some(a), Some(b)) if a == b)
}

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::BTreeSet,
        ffi::OsString,
        fs,
        os::unix::ffi::OsStringExt,
        path::{Path, PathBuf},
    };

    /// `root` is `/`, or a made-up system in a test.
    pub fn one_drive(root: &Path, a: &Path, b: &Path) -> Option<bool> {
        let mounts = mounts(root);
        let (a, b) = (holding(&mounts, a)?, holding(&mounts, b)?);
        let (ours, theirs) = (drives(root, &mounts, a, 0), drives(root, &mounts, b, 0));

        if !ours.names.is_disjoint(&theirs.names) {
            return Some(true);
        }
        // Two disks of one box may be one drive cut in two, or two drives.
        if !ours.boxes.is_disjoint(&theirs.boxes) {
            return None;
        }
        // A network share is not known either: this computer may be the
        // server, or a virtual machine on it.
        (ours.known() && theirs.known()).then_some(false)
    }

    /// Only for the places where drives are mounted; `root` as in `one_drive`.
    pub fn nothing_mounted(root: &Path, folder: &Path) -> bool {
        // A link may lead there from anywhere. One that leads nowhere is as
        // good as a missing folder, which is asked about elsewhere.
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.into());
        let Some(place) = ["/run/media", "/media", "/mnt"]
            .into_iter()
            .find(|place| folder.starts_with(place))
        else {
            return false;
        };
        let mounts = mounts(root);
        // /run/media only holds the folders drives are mounted in.
        holding(&mounts, &folder).is_some_and(|mount| {
            !mount.point.starts_with(place) || mount.point == Path::new("/run/media")
        })
    }

    /// Whether the mount found for a path is the one the kernel uses for it. A
    /// later mount above can hide it.
    pub fn reached(path: &Path) -> bool {
        use std::os::fd::AsRawFd;
        let mounts = mounts(Path::new("/"));
        let used = fs::File::open(path).ok().and_then(|file| {
            let about = format!("/proc/self/fdinfo/{}", file.as_raw_fd());
            let about = fs::read_to_string(about).ok()?;
            let id = about
                .lines()
                .find_map(|line| line.strip_prefix("mnt_id:"))?;
            Some(id.trim().to_string())
        });
        used.is_some() && holding(&mounts, path).map(|mount| &mount.id) == used.as_ref()
    }

    /// One line of /proc/self/mountinfo.
    struct Mount {
        id: String,
        /// major:minor. btrfs gives a made-up one.
        number: String,
        point: PathBuf,
        kind: String,
        source: PathBuf,
    }

    fn mounts(root: &Path) -> Vec<Mount> {
        let Ok(table) = fs::read(root.join("proc/self/mountinfo")) else {
            return Vec::new();
        };

        table
            .split(|byte| *byte == b'\n')
            .filter_map(|line| {
                let mut words = line.split(|byte| *byte == b' ');
                let id = String::from_utf8_lossy(words.next()?).into_owned();
                let number = String::from_utf8_lossy(words.nth(1)?).into_owned();
                let point = unescaped(words.nth(1)?);
                // The options, then any number of optional fields up to "-".
                words.find(|word| *word == b"-")?;
                let kind = String::from_utf8_lossy(words.next()?).into_owned();
                let source = unescaped(words.next()?);
                Some(Mount {
                    id,
                    number,
                    point,
                    kind,
                    source,
                })
            })
            .collect()
    }

    /// A space, tab, newline or backslash is written as `\040` and the like.
    fn unescaped(word: &[u8]) -> PathBuf {
        let mut bytes = Vec::with_capacity(word.len());
        let mut rest = word;
        while let Some((first, after)) = rest.split_first() {
            let code = (*first == b'\\')
                .then(|| after.get(..3))
                .flatten()
                .and_then(|digits| std::str::from_utf8(digits).ok())
                .and_then(|digits| u8::from_str_radix(digits, 8).ok());
            match code {
                Some(byte) => {
                    bytes.push(byte);
                    rest = &after[3..];
                }
                None => {
                    bytes.push(*first);
                    rest = after;
                }
            }
        }
        OsString::from_vec(bytes).into()
    }

    /// The mount a path is on: the deepest that holds it, and of two on one
    /// place the later, which lies on top.
    fn holding<'a>(mounts: &'a [Mount], path: &Path) -> Option<&'a Mount> {
        mounts
            .iter()
            .filter(|mount| path.starts_with(&mount.point))
            .max_by_key(|mount| mount.point.components().count())
    }

    /// The physical drives something is made of.
    #[derive(Default)]
    struct Drives {
        names: BTreeSet<String>,
        /// The SCSI or USB box each is in, where there is one.
        boxes: BTreeSet<PathBuf>,
        /// A part of it led to no drive, so there may be one not named.
        lost: bool,
    }

    impl Drives {
        fn known(&self) -> bool {
            !self.lost && !self.names.is_empty()
        }
    }

    fn drives(root: &Path, mounts: &[Mount], mount: &Mount, depth: u8) -> Drives {
        let mut found = Drives::default();
        // A file system in a file on a file system in a file… ends somewhere.
        if depth > 8 {
            found.lost = true;
            return found;
        }

        let mut waiting: Vec<Option<PathBuf>> = vec![device(root, mount)];

        // btrfs over several drives names only one of them.
        if mount.kind == "btrfs"
            && let Some(name) = waiting[0].as_deref().and_then(Path::file_name)
        {
            let volumes = fs::read_dir(root.join("sys/fs/btrfs"));
            for volume in volumes.into_iter().flatten().flatten() {
                let devices = volume.path().join("devices");
                if devices.join(name).symlink_metadata().is_ok() {
                    waiting = parts(root, &devices);
                    break;
                }
            }
        }

        let mut seen = BTreeSet::new();
        while let Some(next) = waiting.pop() {
            let Some(device) = next else {
                found.lost = true;
                continue;
            };
            if !seen.insert(device.clone()) {
                continue;
            }

            // A partition is in its disk's folder.
            if device.join("partition").exists() {
                waiting.push(device.parent().map(Path::to_path_buf));
                continue;
            }

            let made_of = parts(root, &device.join("slaves"));
            if !made_of.is_empty() {
                waiting.extend(made_of);
                continue;
            }

            // A file used as a disk is as good as the drive the file is on.
            if let Ok(file) = fs::read_to_string(device.join("loop/backing_file")) {
                let file = Path::new(file.lines().next().unwrap_or_default());
                match holding(mounts, file) {
                    Some(mount) => {
                        let under = drives(root, mounts, mount, depth + 1);
                        found.names.extend(under.names);
                        found.boxes.extend(under.boxes);
                        found.lost |= under.lost;
                    }
                    None => found.lost = true,
                }
                continue;
            }

            // Made by software (a network disk, a ZFS volume, memory) and
            // silent about what is under it. Only NVMe drives with several
            // paths are real ones there.
            let virtual_ones = root.join("sys/devices/virtual");
            let real = virtual_ones.join("nvme-subsystem");
            if [&virtual_ones, &real]
                .map(|at| at.canonicalize().is_ok_and(|at| device.starts_with(at)))
                == [true, false]
            {
                found.lost = true;
                continue;
            }

            let target = |at: &&Path| {
                at.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("target"))
            };
            found
                .boxes
                .extend(device.ancestors().find(target).map(Path::to_path_buf));
            found.names.extend(
                device
                    .file_name()
                    .map(|name| drive(&name.to_string_lossy()).to_string()),
            );
        }
        found
    }

    /// The devices a folder of sysfs lists, by name; None for one that is
    /// not described.
    fn parts(root: &Path, listed: &Path) -> Vec<Option<PathBuf>> {
        fs::read_dir(listed)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| {
                let block = root.join("sys/class/block").join(entry.file_name());
                block.canonicalize().ok()
            })
            .collect()
    }

    /// Where sysfs describes the device a mount names.
    fn device(root: &Path, mount: &Mount) -> Option<PathBuf> {
        let named = mount.source.strip_prefix("/dev").ok().and_then(|inside| {
            let node = root.join("dev").join(inside).canonicalize().ok()?;
            let block = root.join("sys/class/block").join(node.file_name()?);
            block.canonicalize().ok()
        });

        named.or_else(|| {
            let numbered = root.join("sys/dev/block").join(&mount.number);
            numbered.canonicalize().ok()
        })
    }

    /// nvme0n1 and nvme0n2 are parts of one drive, nvme0.
    fn drive(name: &str) -> &str {
        match name.strip_prefix("nvme").and_then(|rest| rest.find('n')) {
            Some(at) => &name[..4 + at],
            None => name,
        }
    }

    #[cfg(test)]
    #[test]
    fn a_path_is_on_the_mount_the_kernel_says() {
        assert!(reached(Path::new("/proc")));
        assert!(reached(&std::env::temp_dir().canonicalize().unwrap()));
        assert!(!reached(Path::new("/no-such-folder")));
    }

    // Written from a description of what one_drive must do, not from the code.
    #[cfg(test)]
    mod tests {
        include!("disks/tests.rs");
    }
    #[cfg(test)]
    mod more_tests {
        include!("disks/more_tests.rs");
    }
}
