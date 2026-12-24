// The way of a photo from the phone to the disk, with a phone made up here.

use super::*;
use crate::{keeper, library::Library};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Files = HashMap<String, Vec<u8>>;

/// A phone that speaks AFC over a pipe. From the review of pull request 4.
fn phone(files: Files) -> AfcClient {
    let (ours, mut theirs) = tokio::io::duplex(8 << 20);
    tokio::spawn(async move {
        let mut open: HashMap<u64, (Vec<u8>, usize)> = HashMap::new();
        let mut next = 1u64;
        loop {
            let mut head = [0u8; 40];
            if theirs.read_exact(&mut head).await.is_err() { return }
            let word = |i: usize| u64::from_le_bytes(head[i * 8..i * 8 + 8].try_into().unwrap());
            let (entire, number, op) = (word(1), word(3), word(4));
            let mut body = vec![0; entire as usize - 40];
            theirs.read_exact(&mut body).await.unwrap();
            let first = u64::from_le_bytes(body[..8].try_into().unwrap());
            let (rop, hp, payload): (u64, Vec<u8>, Vec<u8>) = match op {
                0x0d => {
                    let path = String::from_utf8(body[8..].to_vec()).unwrap();
                    match files.get(path.trim_end_matches('\0')) {
                        Some(bytes) => { next += 1; open.insert(next, (bytes.clone(), 0)); (0x0e, next.to_le_bytes().to_vec(), vec![]) }
                        None => (1, 8u64.to_le_bytes().to_vec(), vec![]),
                    }
                }
                0x0f => {
                    let want = u64::from_le_bytes(body[8..16].try_into().unwrap()) as usize;
                    let (bytes, at) = open.get_mut(&first).unwrap();
                    let end = (*at + want.min(65536)).min(bytes.len());
                    let part = bytes[*at..end].to_vec();
                    *at = end;
                    (2, vec![], part)
                }
                0x14 => { open.remove(&first); (1, 0u64.to_le_bytes().to_vec(), vec![]) }
                other => panic!("op {other:#x}: the app asked the phone for something but read"),
            };
            let hl = 40 + hp.len() as u64;
            let mut out = head[..8].to_vec();
            for w in [hl + payload.len() as u64, hl, number, rop] { out.extend(w.to_le_bytes()) }
            out.extend(hp); out.extend(payload);
            theirs.write_all(&out).await.unwrap();
        }
    });
    AfcClient::new(idevice::Idevice::new(Box::new(ours), "t"))
}
fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("photo-keeper-copy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn media(path: &str, size: usize) -> Media {
    Media { size: size as u64, ..Media::at(path, "2026-11-02 10:00:00") }
}

fn job(dir: &Path) -> Job {
    Job::new("", dir, "{mtime:%Y}/{mtime:%m}/{name}", Vec::new(), Vec::new(), Arc::default())
}

fn list(dir: &Path) -> Vec<(String, u64)> {
    let mut all: Vec<_> = keeper::items(dir).unwrap().into_iter().map(|item| (item.path, item.size)).collect();
    all.sort();
    all
}

/// One photo through `copy`, and written down as `copy_all` does.
async fn import(dir: &Path, path: &str, bytes: &[u8]) -> Copied {
    let file = media(path, bytes.len());
    let mut phone = phone(HashMap::from([(file.path.clone(), bytes.to_vec())]));
    let copied = copy(&mut phone, &file, &job(dir)).await.unwrap();
    let proof = copied.proof();
    keeper::Manifest::open(dir).unwrap().record(&proof.path, file.size, &proof.sha256, keeper::Source::Phone).unwrap();
    Library::create(dir).unwrap().record(&file).unwrap();
    copied
}

fn check(dir: &Path) -> keeper::Checked {
    keeper::check(dir, &AtomicBool::new(false), |_| {}).unwrap()
}

fn mirror(from: &Path, to: &Path) -> keeper::Mirrored {
    keeper::mirror(from, to, &AtomicBool::new(false), |_| {}).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_already_on_disk_gets_the_phones_checksum() {
    let dir = dir("already");
    let bytes = vec![7u8; 3_000_000];
    let at = dir.join("2026/11/IMG_0001.HEIC");
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::write(&at, &bytes).unwrap();
    stamp(&at, media("/DCIM/100APPLE/IMG_0001.HEIC", 0).taken).unwrap();

    let copied = import(&dir, "/DCIM/100APPLE/IMG_0001.HEIC", &bytes).await;
    assert!(matches!(copied, Copied::Already(_)), "{copied:?}");
    assert_eq!(copied.proof().path, "2026/11/IMG_0001.HEIC");
    let checked = check(&dir);
    assert_eq!((checked.matched, checked.from_phone, checked.adopted, checked.problems.len()), (1, 1, 0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_taken_by_another_photo_is_never_written_over() {
    let dir = dir("collide");
    let photos = [vec![1u8; 100_000], vec![2u8; 100_000], vec![3u8; 50]];
    for (n, bytes) in photos.iter().enumerate() {
        let copied = import(&dir, &format!("/DCIM/10{n}APPLE/IMG_0001.HEIC"), bytes).await;
        assert!(matches!(copied, Copied::Fetched(_)));
    }
    for (name, bytes) in ["IMG_0001.HEIC", "IMG_0001_1.HEIC", "IMG_0001_2.HEIC"].iter().zip(&photos) {
        assert_eq!(&fs::read(dir.join("2026/11").join(name)).unwrap(), bytes);
    }
    assert_eq!(check(&dir).from_phone, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_photo_of_another_size_than_promised_leaves_nothing() {
    let dir = dir("cut");
    let bytes = vec![9u8; 5_000_000];
    for size in [bytes.len() - 1, bytes.len() + 1] {
        let file = media("/DCIM/100APPLE/IMG_0001.MOV", size);
        let mut phone = phone(HashMap::from([(file.path.clone(), bytes.clone())]));
        assert!(copy(&mut phone, &file, &job(&dir)).await.is_err());
    }
    let left: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(left, ["2026"]);
    assert_eq!(list(&dir), []);
}

/// A run killed at any moment leaves what is on the disk at that moment, so
/// there must be none at which a photo's name stands for an empty file.
#[tokio::test(flavor = "multi_thread")]
async fn no_name_ever_stands_for_an_empty_file() {
    let dir = dir("moment");
    let done = Arc::new(AtomicBool::new(false));
    let watcher = std::thread::spawn({
        let (dir, done) = (dir.join("2026/11"), done.clone());
        move || {
            let mut empty = Vec::new();
            while !done.load(Ordering::Relaxed) {
                for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
                    if entry.metadata().is_ok_and(|meta| meta.len() == 0) {
                        empty.push(entry.file_name());
                    }
                }
            }
            empty
        }
    });
    for n in 0..300 {
        import(&dir, &format!("/DCIM/100APPLE/IMG_{n:04}.JPG"), &[1u8; 2000]).await;
        // Few names in the folder keep the watcher quick.
        let _ = fs::remove_file(dir.join(format!("2026/11/IMG_{n:04}.JPG")));
    }
    done.store(true, Ordering::Relaxed);
    assert_eq!(watcher.join().unwrap(), Vec::<std::ffi::OsString>::new());
}

/// What an older version left when it was killed between the two.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_file_left_by_a_killed_run_is_not_a_photo() {
    let (library, second) = (dir("stub"), dir("stub-second"));
    fs::create_dir_all(library.join("2026/11")).unwrap();
    fs::write(library.join("2026/11/IMG_0001.MOV"), []).unwrap();
    import(&library, "/DCIM/100APPLE/IMG_0001.MOV", &[5u8; 5000]).await;

    let mirrored = mirror(&library, &second);
    assert_eq!(mirrored.copied, 1);
    let blamed = |problems: &[keeper::Problem]| problems.iter().map(|problem| problem.path.clone()).collect::<Vec<_>>();
    assert_eq!(blamed(&mirrored.problems), ["2026/11/IMG_0001.MOV"]);
    assert_eq!(list(&second), [("2026/11/IMG_0001_1.MOV".to_string(), 5000)]);

    // Twice: the first check must not have written it down as it is.
    for _ in 0..2 {
        let checked = check(&library);
        assert_eq!((checked.matched, checked.adopted), (1, 0));
        assert_eq!(blamed(&checked.problems), ["2026/11/IMG_0001.MOV"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_starts_with_a_dot_is_a_photo_like_any_other() {
    let (library, second) = (dir("dot"), dir("dot-second"));
    import(&library, "/DCIM/100APPLE/.dot.JPG", &[4u8; 10]).await;
    assert_eq!(list(&library), [("2026/11/.dot.JPG".to_string(), 10)]);
    let mirrored = mirror(&library, &second);
    assert_eq!((mirrored.copied, mirrored.problems.len()), (1, 0));
    for side in [&library, &second] {
        let checked = check(side);
        assert_eq!((checked.matched, checked.problems.len()), (1, 0));
    }
}

/// On a disk that takes IMG.HEIC and img.heic for one name: a Mac's, a
/// Windows PC's, and on Linux where PHOTO_KEEPER_FOLDING names a folder on one.
#[tokio::test(flavor = "multi_thread")]
async fn letter_case_loses_no_photo_and_blames_none() {
    let dir = |name: &str| match std::env::var_os("PHOTO_KEEPER_FOLDING") {
        Some(at) => {
            let dir = PathBuf::from(at).join(name);
            fs::create_dir_all(&dir).unwrap();
            dir
        }
        None => dir(name),
    };
    let library = dir("folding");
    fs::write(library.join("Probe"), [1]).unwrap();
    if !library.join("pROBE").exists() {
        assert!(std::env::var_os("PHOTO_KEEPER_FOLDING").is_none(), "not such a disk");
        return;
    }

    let (one, other) = (vec![1u8; 1000], vec![2u8; 1000]);
    import(&library, "/DCIM/1/IMG_0001.HEIC", &one).await;
    import(&library, "/DCIM/2/img_0001.heic", &other).await;
    let again = import(&library, "/DCIM/3/img_0001.heic", &one).await;
    assert!(matches!(again, Copied::Already(_)), "{again:?}");
    assert_eq!(fs::read(library.join("2026/11/IMG_0001.HEIC")).unwrap(), one);

    let checked = check(&library);
    assert_eq!((checked.matched, checked.problems.len()), (2, 0), "{checked:?}");
    let second = dir("folding-second");
    assert_eq!(mirror(&library, &second).problems, []);

    // An older version wrote the phone's spelling down, not the disk's.
    let manifest = keeper::Manifest::open(&library).unwrap();
    let sum = |bytes: &[u8]| keeper::hex(Sha256::digest(bytes));
    manifest.record("2026/11/Img_0001.HEIC", 1000, &sum(&one), keeper::Source::Phone).unwrap();
    assert_eq!(check(&library).problems, []);
    assert_eq!(mirror(&library, &second).problems, []);
    // But not a spelling whose bytes are others, nor a file that is gone.
    manifest.record("2026/11/Img_0001.HEIC", 1000, &sum(&other), keeper::Source::Phone).unwrap();
    assert_eq!(check(&library).problems.len(), 1);
    fs::remove_file(library.join("2026/11/IMG_0001.HEIC")).unwrap();
    assert_eq!(check(&library).problems.len(), 2);
}
