use super::one_drive;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fake {
    root: PathBuf,
    mounts: String,
    id: u32,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fake {
    fn new() -> Fake {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "pk-disks-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst),
            nanos
        ));
        for d in [
            "proc/self",
            "dev/mapper",
            "sys/class/block",
            "sys/dev/block",
            "sys/devices",
            "sys/fs/btrfs",
        ] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        Fake {
            root,
            mounts: String::new(),
            id: 20,
        }
    }

    fn file(&self, rel: &str, text: &str) {
        let p = self.root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    // `at` is the device's folder below sys/devices; its last part is the kernel name.
    fn device(&self, at: &str) {
        let name = at.rsplit('/').next().unwrap();
        fs::create_dir_all(self.root.join("sys/devices").join(at)).unwrap();
        symlink(
            format!("../../devices/{at}"),
            self.root.join("sys/class/block").join(name),
        )
        .unwrap();
        self.file(&format!("dev/{name}"), "");
    }

    fn part(&self, disk_at: &str, name: &str) {
        let at = format!("{disk_at}/{name}");
        self.device(&at);
        self.file(&format!("sys/devices/{at}/partition"), "1\n");
    }

    // A device made of others (LUKS, LVM, RAID), in the order given.
    fn made_of(&self, name: &str, slaves: &[&str]) {
        let at = format!("virtual/block/{name}");
        self.device(&at);
        let dir = self.root.join("sys/devices").join(&at).join("slaves");
        fs::create_dir_all(&dir).unwrap();
        for s in slaves {
            symlink(format!("../../../../../class/block/{s}"), dir.join(s)).unwrap();
        }
    }

    fn mapper(&self, alias: &str, name: &str) {
        symlink(
            format!("../{name}"),
            self.root.join("dev/mapper").join(alias),
        )
        .unwrap();
    }

    // `point` and `source` are given already escaped, as the kernel writes them.
    fn mount(&mut self, point: &str, fstype: &str, source: &str) {
        self.id += 1;
        let id = self.id;
        self.mounts.push_str(&format!(
            "{id} 1 0:{id} / {point} rw,noatime shared:{id} - {fstype} {source} rw\n"
        ));
    }

    fn ask(&self, a: &str, b: &str) -> Option<bool> {
        self.file("proc/self/mountinfo", &self.mounts);
        let one = one_drive(&self.root, Path::new(a), Path::new(b));
        let other = one_drive(&self.root, Path::new(b), Path::new(a));
        assert_eq!(one, other, "answer depends on the order of {a} and {b}");
        one
    }
}

const NVME0: &str = "pci0/nvme/nvme0/nvme0n1";
const SDA: &str = "pci0/ata1/host0/block/sda";
const SDB: &str = "pci0/ata2/host1/block/sdb";
const SDC: &str = "pci0/ata3/host2/block/sdc";

// Drives: nvme0n1 (p2 is "/"), sda, sdb, sdc with one partition each.
fn base() -> Fake {
    let mut f = Fake::new();
    f.device(NVME0);
    f.part(NVME0, "nvme0n1p2");
    f.part(NVME0, "nvme0n1p3");
    for (disk, p) in [(SDA, "sda1"), (SDB, "sdb1"), (SDC, "sdc1")] {
        f.device(disk);
        f.part(disk, p);
    }
    f.mount("/", "ext4", "/dev/nvme0n1p2");
    f
}

#[test]
fn two_partitions_of_one_disk_share_it() {
    let mut f = base();
    f.mount("/mnt/data", "ext4", "/dev/nvme0n1p3");
    assert_eq!(f.ask("/home/u/photos", "/mnt/data/photos"), Some(true));
}

#[test]
fn two_disks_share_nothing() {
    let mut f = base();
    f.mount("/mnt/usb", "exfat", "/dev/sda1");
    assert_eq!(f.ask("/home/u/photos", "/mnt/usb/photos"), Some(false));
}

#[test]
fn two_folders_on_one_mount_share_it() {
    let f = base();
    assert_eq!(f.ask("/home/u/a", "/srv/b"), Some(true));
}

#[test]
fn mount_points_match_whole_components_only() {
    let mut f = base();
    f.mount("/mnt/a", "ext4", "/dev/sda1");
    assert_eq!(f.ask("/mnt/ab/x", "/var/x"), Some(true));
    assert_eq!(f.ask("/mnt/a/x", "/var/x"), Some(false));
    assert_eq!(f.ask("/mnt/a", "/var/x"), Some(false));
}

#[test]
fn longest_mount_point_wins_whatever_the_line_order() {
    let mut f = base();
    f.mount("/mnt/o/in", "ext4", "/dev/sdb1");
    f.mount("/mnt/o", "ext4", "/dev/sda1");
    assert_eq!(f.ask("/mnt/o/in/x", "/mnt/o/x"), Some(false));
}

#[test]
fn luks_through_a_mapper_link_reaches_its_drive() {
    let mut f = base();
    f.made_of("dm-0", &["nvme0n1p3"]);
    f.mapper("secret", "dm-0");
    f.mount("/home", "btrfs", "/dev/mapper/secret");
    f.mount("/mnt/usb", "ext4", "/dev/sda1");
    assert_eq!(f.ask("/home/u", "/var/x"), Some(true));
    assert_eq!(f.ask("/home/u", "/mnt/usb"), Some(false));
}

#[test]
fn raid_shares_each_of_its_drives() {
    let mut f = base();
    f.made_of("md0", &["sda1", "sdb1"]);
    f.mount("/mnt/raid", "ext4", "/dev/md0");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    f.mount("/mnt/c", "ext4", "/dev/sdc1");
    assert_eq!(f.ask("/mnt/raid/x", "/mnt/b/x"), Some(true));
    assert_eq!(f.ask("/mnt/raid/x", "/mnt/c/x"), Some(false));
}

#[test]
fn nvme_namespaces_are_one_drive_but_controllers_are_not() {
    let mut f = base();
    f.device("pci0/nvme/nvme0/nvme0n2");
    f.device("pci1/nvme/nvme1/nvme1n1");
    f.mount("/mnt/ns2", "ext4", "/dev/nvme0n2");
    f.mount("/mnt/other", "ext4", "/dev/nvme1n1");
    assert_eq!(f.ask("/x", "/mnt/ns2/x"), Some(true));
    assert_eq!(f.ask("/x", "/mnt/other/x"), Some(false));
}

#[test]
fn a_network_share_may_be_this_computer_itself() {
    for (fstype, source) in [
        ("nfs", "nas:/vol"),
        ("nfs4", "nas:/vol"),
        ("cifs", "//nas/share"),
        ("smb3", "//nas/share"),
        ("smbfs", "//nas/share"),
    ] {
        let mut f = base();
        f.mount("/mnt/nas", fstype, source);
        assert_eq!(f.ask("/home/u", "/mnt/nas/p"), None, "{fstype}");
    }
}

#[test]
fn two_network_shares_cannot_be_told_apart() {
    let mut f = base();
    f.mount("/mnt/n1", "nfs4", "nas:/one");
    f.mount("/mnt/n2", "cifs", "//other/two");
    assert_eq!(f.ask("/mnt/n1/p", "/mnt/n2/p"), None);
}

#[test]
fn mounts_without_a_drive_give_no_answer() {
    for (fstype, source) in [
        ("tmpfs", "tmpfs"),
        ("overlay", "overlay"),
        ("fuse.sshfs", "me@host:/p"),
        ("fuse.rclone", "remote:"),
    ] {
        let mut f = base();
        f.mount("/mnt/odd", fstype, source);
        assert_eq!(f.ask("/home/u", "/mnt/odd/p"), None, "{fstype}");
    }
}

#[test]
fn fuse_on_a_dev_source_resolves_like_a_device() {
    let mut f = base();
    f.mount("/mnt/win", "fuseblk", "/dev/sda1");
    f.mount("/mnt/a", "ext4", "/dev/sda1");
    assert_eq!(f.ask("/mnt/win/p", "/mnt/a/p"), Some(true));
    assert_eq!(f.ask("/mnt/win/p", "/p"), Some(false));
}

#[test]
fn escaped_space_in_a_mount_point() {
    let mut f = base();
    f.mount(r"/mnt/My\040Drive", "ext4", "/dev/sda1");
    assert_eq!(f.ask("/mnt/My Drive/p", "/p"), Some(false));
}

#[test]
fn the_later_of_two_mounts_on_one_point_counts() {
    let mut f = base();
    f.mount("/mnt/x", "ext4", "/dev/sda1");
    f.mount("/mnt/x", "ext4", "/dev/nvme0n1p3");
    assert_eq!(f.ask("/mnt/x/p", "/p"), Some(true));
}

#[test]
fn an_empty_tree_gives_no_answer() {
    let f = Fake::new();
    assert_eq!(one_drive(&f.root, Path::new("/a"), Path::new("/b")), None);
}
