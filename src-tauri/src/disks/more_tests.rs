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
            "pk-disks-held-{}-{}-{}",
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
fn btrfs_over_two_drives_counts_both() {
    let mut f = base();
    let devices = f.root.join("sys/fs/btrfs/1111-2222/devices");
    fs::create_dir_all(&devices).unwrap();
    for name in ["sda1", "sdb1"] {
        symlink(
            format!("../../../../class/block/{name}"),
            devices.join(name),
        )
        .unwrap();
    }
    f.mounts
        .push_str("90 1 0:31 /@pool /mnt/pool rw shared:9 - btrfs /dev/sda1 rw,subvol=/@pool\n");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    f.mount("/mnt/c", "ext4", "/dev/sdc1");
    assert_eq!(f.ask("/mnt/pool/x", "/mnt/b/x"), Some(true));
    assert_eq!(f.ask("/mnt/pool/x", "/mnt/c/x"), Some(false));
}

#[test]
fn lvm_over_luks_partitions_is_followed_to_the_drives() {
    let mut f = base();
    f.made_of("dm-0", &["sda1"]);
    f.made_of("dm-1", &["sdb1"]);
    f.made_of("dm-2", &["dm-0", "dm-1"]);
    f.mapper("vg-data", "dm-2");
    f.mount("/mnt/lv", "ext4", "/dev/mapper/vg-data");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    f.mount("/mnt/c", "ext4", "/dev/sdc1");
    assert_eq!(f.ask("/mnt/lv", "/mnt/b"), Some(true));
    assert_eq!(f.ask("/mnt/lv", "/mnt/c"), Some(false));
}

#[test]
fn a_loop_device_is_on_the_drive_of_its_backing_file() {
    let mut f = base();
    f.device("virtual/block/loop0");
    f.file(
        "sys/devices/virtual/block/loop0/loop/backing_file",
        "/mnt/b/images/disk.img\n",
    );
    f.mount("/mnt/loop", "ext4", "/dev/loop0");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    assert_eq!(f.ask("/mnt/loop/p", "/mnt/b/p"), Some(true));
    assert_eq!(f.ask("/mnt/loop/p", "/p"), Some(false));
}

#[test]
fn a_loop_file_held_in_memory_gives_no_answer() {
    let mut f = base();
    f.device("virtual/block/loop1");
    f.file(
        "sys/devices/virtual/block/loop1/loop/backing_file",
        "/run/ram/disk.img\n",
    );
    f.mount("/run/ram", "tmpfs", "tmpfs");
    f.mount("/mnt/loop", "ext4", "/dev/loop1");
    assert_eq!(f.ask("/mnt/loop/p", "/p"), None);
}

#[test]
fn major_minor_is_used_when_the_source_is_not_there() {
    let mut f = base();
    symlink(
        format!("../../devices/{SDA}/sda1"),
        f.root.join("sys/dev/block/8:1"),
    )
    .unwrap();
    f.mounts
        .push_str("91 1 8:1 / /mnt/r rw - ext4 /dev/root rw\n");
    f.mount("/mnt/a", "ext4", "/dev/sda1");
    assert_eq!(f.ask("/mnt/r/p", "/mnt/a/p"), Some(true));
    assert_eq!(f.ask("/mnt/r/p", "/p"), Some(false));
}

#[test]
fn an_unknown_device_is_never_called_separate() {
    let mut f = base();
    f.mount("/mnt/gone", "ext4", "/dev/sdz1");
    assert_eq!(f.ask("/mnt/gone/p", "/p"), None);

    f.made_of("md1", &["sda1", "sdy1"]);
    f.mount("/mnt/half", "ext4", "/dev/md1");
    assert_eq!(f.ask("/mnt/half/p", "/p"), None);
}

#[test]
fn a_slaves_cycle_ends() {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut f = base();
        f.made_of("dm-0", &["dm-1"]);
        f.made_of("dm-1", &["dm-0"]);
        f.mount("/mnt/loopy", "ext4", "/dev/dm-0");
        f.ask("/mnt/loopy/p", "/p");
        drop(f);
        let _ = send.send(());
    });
    receive
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("panicked or never ended");
}

#[test]
fn broken_lines_are_passed_over() {
    let mut f = base();
    f.mounts.insert_str(0, "\ngarbage\n1 2 3\n92 1 8:1 / /mnt/a rw\n93 1 8:1 / /mnt/a rw -\n94 1 x / /mnt/a rw - ext4\n- - - - -\n");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    f.mounts.push_str("95 1 8:1 / /mnt/b/cut");
    assert_eq!(f.ask("/mnt/b/p", "/p"), Some(false));
}

#[test]
fn optional_fields_may_be_absent_or_many() {
    let mut f = base();
    f.mounts
        .push_str("96 1 8:1 / /mnt/a rw - ext4 /dev/sda1 rw\n");
    f.mounts.push_str(
        "97 1 8:17 / /mnt/b rw shared:1 master:2 propagate_from:3 unbindable - ext4 /dev/sdb1 rw\n",
    );
    assert_eq!(f.ask("/mnt/a/p", "/mnt/b/p"), Some(false));
    assert_eq!(f.ask("/mnt/a/p", "/p"), Some(false));
}

#[test]
fn escaped_tab_newline_backslash_and_source() {
    let mut f = base();
    f.mount(r"/mnt/t\011n\012b\134e", "ext4", "/dev/sda1");
    f.file("dev/disk dir/x", "");
    symlink("../sdb1", f.root.join("dev/disk dir/link")).unwrap();
    f.mount("/mnt/s", "ext4", r"/dev/disk\040dir/link");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    assert_eq!(f.ask("/mnt/t\tn\nb\\e/p", "/p"), Some(false));
    assert_eq!(f.ask("/mnt/s/p", "/mnt/b/p"), Some(true));
}

// The rest was added after cargo-mutants changed the code and no test failed.

#[test]
fn btrfs_over_two_drives_counts_the_one_its_mount_does_not_name() {
    let mut f = base();
    f.part(SDB, "sdb2");
    let devices = f.root.join("sys/fs/btrfs/1111-2222/devices");
    fs::create_dir_all(&devices).unwrap();
    for name in ["sda1", "sdb1"] {
        symlink(
            format!("../../../../class/block/{name}"),
            devices.join(name),
        )
        .unwrap();
    }
    f.mount("/mnt/pool", "btrfs", "/dev/sda1");
    f.mount("/mnt/b", "ext4", "/dev/sdb2");
    assert_eq!(f.ask("/mnt/pool", "/mnt/b"), Some(true));
}

#[test]
fn an_image_partly_on_an_unknown_drive_is_never_called_separate() {
    let mut f = base();
    f.made_of("dm-0", &["sda1", "gone"]);
    f.device("virtual/block/loop0");
    f.file(
        "sys/devices/virtual/block/loop0/loop/backing_file",
        "/mnt/a/disk.img\n",
    );
    f.mount("/mnt/a", "ext4", "/dev/dm-0");
    f.mount("/mnt/loop", "ext4", "/dev/loop0");
    f.mount("/mnt/b", "ext4", "/dev/sdb1");
    assert_eq!(f.ask("/mnt/loop", "/mnt/b"), None);
}

#[test]
fn an_image_said_to_be_on_itself_ends() {
    let mut f = base();
    f.device("virtual/block/loop0");
    f.file(
        "sys/devices/virtual/block/loop0/loop/backing_file",
        "/mnt/loop/disk.img\n",
    );
    f.mount("/mnt/loop", "ext4", "/dev/loop0");
    assert_eq!(f.ask("/mnt/loop", "/"), None);
}

// These were found by a review: each was called two drives.

#[test]
fn a_device_made_by_software_is_never_called_a_drive() {
    for name in ["nbd0", "zd0", "zram0"] {
        let mut f = base();
        f.device(&format!("virtual/block/{name}"));
        f.mount("/mnt/v", "ext4", &format!("/dev/{name}"));
        assert_eq!(f.ask("/mnt/v", "/"), None, "{name}");
    }
}

#[test]
fn nvme_with_several_paths_is_a_drive() {
    let mut f = base();
    f.device("virtual/nvme-subsystem/nvme-subsys7/nvme7n1");
    f.mount("/mnt/n", "ext4", "/dev/nvme7n1");
    assert_eq!(f.ask("/mnt/n", "/"), Some(false));
}

#[test]
fn two_disks_of_one_box_cannot_be_told_apart() {
    let mut f = base();
    f.device("usb/host8/target8:0:0/8:0:0:0/block/sdx");
    f.device("usb/host8/target8:0:0/8:0:0:1/block/sdy");
    f.device("usb/host9/target9:0:0/9:0:0:0/block/sdz");
    for name in ["sdx", "sdy", "sdz"] {
        f.mount(&format!("/mnt/{name}"), "exfat", &format!("/dev/{name}"));
    }
    assert_eq!(f.ask("/mnt/sdx", "/mnt/sdy"), None);
    assert_eq!(f.ask("/mnt/sdx", "/mnt/sdz"), Some(false));
}

#[test]
fn a_drives_place_without_its_drive_is_noticed() {
    use super::nothing_mounted;
    let mut f = base();
    f.mount("/run", "tmpfs", "tmpfs");
    f.mount("/run/media", "tmpfs", "tmpfs");
    let away = |f: &Fake, folder: &str| {
        fs::write(f.root.join("proc/self/mountinfo"), &f.mounts).unwrap();
        nothing_mounted(&f.root, Path::new(folder))
    };
    for folder in [
        "/run/media/me/Slow",
        "/run/media/me/Slow/Photos",
        "/media/me/Slow",
        "/mnt/slow/Photos",
    ] {
        assert!(away(&f, folder), "{folder}");
    }
    // A home folder needs no drive, and neither does a name that only looks so.
    for folder in ["/home/me/Pictures", "/mntx/Photos", "/"] {
        assert!(!away(&f, folder), "{folder}");
    }

    f.mount("/run/media/me/Slow", "ntfs3", "/dev/sda1");
    f.mount("/mnt", "ext4", "/dev/sda1");
    assert!(!away(&f, "/run/media/me/Slow/Photos"));
    assert!(!away(&f, "/run/media/me/Slow"));
    assert!(!away(&f, "/mnt/slow/Photos"));
    // Another drive beside it is not this one.
    assert!(away(&f, "/run/media/me/Slow2/Photos"));
}
