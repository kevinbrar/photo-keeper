# Status

## Works (checked by tests and by hand on Linux, with sample files)

- Import over USB (Rollport's, with its tests) now hashes each file and reads
  it back before it counts as imported.
- Checksums database, safety check, second copy: 16 Rust tests covering
  bit flips, missing files, damaged originals, conflicting files and stopping.
- The second copy can take over as the library: once it holds every photo,
  "Update second copy" adds what the library has imported to the second
  copy's `rollport-library.db` (11 Rust tests).
- What the check says, and that nothing in the window, in Rust or in the README
  invites deleting from the iPhone (`verdict*.test.ts`, `words.test.ts`).
- Two folders on one physical drive are noticed on Linux: partitions,
  encryption, LVM, RAID, btrfs, disk images (`src-tauri/src/disks/`).
- Library window: photos by month, year jump, full-size view; JPEG, PNG, WebP
  and HEIC; a damaged or empty file shows its name.
- Videos on Linux with the packages in the README: H.264, HEVC, and a
  generated 4K 10-bit portrait clip like an iPhone's play and have small
  pictures. Without the packages: the name and "Cannot preview", no crash. A
  page that is killed comes back.
- 2,011 files: first pictures in about half a second; the small pictures after
  a jump past 2,000 photos in about 3 seconds.

- Read-backs and "Check now" read from the drive, not from memory (Linux; the
  bytes are counted in a test).
- An import killed at any moment leaves no empty file under a photo's name.

- On a real Hyprland desktop with an NVIDIA card (22 December 2026, generated
  files): photos by month, HEIC, H.264 and 4K 10-bit HEVC playing to the end
  with sound, and the check with only a library.
- A library on NTFS through Linux's `ntfs3`, tested in a virtual machine with
  this computer's kernel and the mount options udisks uses: a taken name is
  refused, read-backs come from the drive, a 4.5 GB file, the databases, names
  as iPhones give them, and nearly all Rust tests (the few that cannot run
  there make file names with a colon or need this folder). Names there keep
  their letter case and two that differ only in case are two files.
- A drive that is not mounted, or only for reading, is said at once and nothing
  is written (DECISIONS.md, 22).

- The import window tiles on Hyprland, and both windows were looked at from
  400x600 (the library's from 800x1030) to 2536x1030 (22 December 2026).
- A first real import on Linux: an iPhone with iOS 26.6, 307 files to NTFS, all
  matching their checksums afterwards.
- Photos that Photos shows and no import takes, most likely because they are only
  in iCloud, are counted and said. Whether a file is there is asked of the
  iPhone, not taken from Photos' record, which does not mark every file it has.
  A file it does not mark is imported if its size is the original's. If not,
  it may be a smaller version: it is not copied, and counted apart from
  iCloud's. Tested with made-up databases and a made-up iPhone; not yet with a
  real one, nor the number compared with its Photos app. The log has them,
  under "Photos shows" and "left out from iCloud's store", with the paths of
  those left out.
- A Live Photo's video and an edit are copied for photos of iCloud's store too.
  If Photos lists one that is not found, the photo is copied without it, and the
  window counts it and does not say "Up to date"; the log names it. Tested with
  a made-up iPhone only: where a real one keeps these files is assumed.
- The import window says how many photos and videos on the iPhone an import
  does not take because they are in Recently Deleted, or hidden while Hidden
  album is off.
  Recently Deleted includes those imported before they were deleted. Tested with
  made-up databases.

## Installed on Linux

`scripts/install-linux.sh` builds this folder and installs it for the current
user: `~/.local/bin/photo-keeper` and an entry in the app launcher. Run it again
to update, after `git pull`. `scripts/install-linux.sh --uninstall` uninstalls it;
photos and settings stay. Settings are in
`~/.config/com.kevinbrar.photokeeper/`, the log in
`~/.local/share/com.kevinbrar.photokeeper/logs/`.

## Do not hand out v0.1.0

The draft release v0.1.0 on GitHub was built before all of this. Its old
wording tells people their photos are safe to take off the iPhone, which can
lose them. It is not published. Nobody should be given its installers.

## Not yet checked

- Whether read-backs on macOS come from the drive (`F_NOCACHE`, untested), and
  on Windows, where nothing is done about it. The app does not claim it there.

- A real iPhone on a real Mac and a real Windows PC (see below).
- The Mac and Windows installers (built by pushing a version tag).
- Video thumbnails and HEIC display on Windows and macOS webviews.
- What an iPhone does on Linux: `usbmuxd` is started by its udev rule when one
  is plugged in, and the app then finds its socket. Seen with one iPhone.
- Whether two folders share a drive on macOS and Windows: not built. The app
  says it cannot tell. `src-tauri/src/disks.rs` says what to ask there.
- What is only in iCloud: counted, not copied, and which ones is not listed. The
  app never says photos can leave the iPhone.
- A library of 100–200 GB: speed of the check and of scrolling.

## Known gaps

- A Live Photo's video that arrives in a later import than its still is named
  after it (`IMG_0001_1.HEIC`, `IMG_0001_1.MOV`), found by where the still is in
  the folder. If the still was moved, renamed or changed there since, or the
  folder layout was, the video takes the first free name, which can be that of
  another photo. Nothing is lost.
- An edited Live Photo of iCloud's store with an edited photo but no edited
  video is taken as complete, and only the log says so: Live may have been
  turned off in Photos.
- The counts of possibly smaller and incomplete photos follow what the folder
  takes, not its date range, Favorites only or what it already has.
- A photo that arrives while the iPhone is being read can be counted as not
  copied, until Check again.
- Closing the library window during a check, or its page dying, loses the
  progress and the Stop button; the check runs on. Press Check now again once
  it has ended.
- An import and a check started in the same instant can overlap. The check may
  then name a file as missing that has just arrived; it cannot call a wrong
  file right.
- The test that an import's checksum is written for a file already on the disk
  needs a real iPhone (`cargo test -- --ignored`).

## First run with the real iPhone

1. Format the external drive exFAT. Install the app on the Mac.
2. Import with a date range of the last 7 days first (Options). Confirm the
   count matches the phone and open a few photos and a video from the folder.
3. Import everything. Note the time, and any files listed as not copied.
4. Choose a second-copy folder on another disk, Update second copy, Check now.
   Expect the file count to equal the import's. On a Mac or Windows PC the
   title adds that it cannot tell if both copies are on one drive.
5. Unplug the drive, plug it back in, Check now again. On a Mac or Windows PC
   only this read is from the drive for certain.
6. Independent check: in a terminal, `shasum -a 256` (Mac) or
   `Get-FileHash` (Windows) on three files, compared with their rows in
   `photo-keeper-checksums.db`.

Delete nothing from the iPhone in this test, whatever the app says.

## Next

- Get the originals that are only in iCloud. Until then the iPhone keeps
  everything.
- The same-drive question on macOS.
- Albums or favourites, if she asks.

## Known advisories in dependencies

- JavaScript, 5 (1 high, 1 moderate, 3 low): SvelteKit and its `cookie`,
  which pnpm installs as an optional part of `runed` (through `bits-ui`). They
  are about SvelteKit's web server. This app has none, and nothing of SvelteKit
  is in the built window.
- Rust, 1: `rsa` (RUSTSEC-2023-0071, a timing leak), which `idevice` uses to
  pair with the iPhone. The fix is in `rsa` 0.10, which `idevice` does not take
  yet. It **is** in the app; using it would take someone timing the pairing on
  this computer or its cable. `chrono` is marked unmaintained, without a known
  hole.

## Do the tests catch bugs?

Checked by breaking the code on purpose and running the tests against each
break. Run it again after any change under `src-tauri/`:

```sh
cd src-tauri
cargo mutants -f src/keeper.rs
cargo mutants -f src/phone.rs -F landed_whole
```

Last run: 120 breaks of `keeper.rs`, 112 caught, 3 would not compile, 5 not
caught. Of `verdict()`, 25 hand-made breaks, 24 caught; the other one changes
nothing. `disks.rs` and `video.rs`: what is not caught is the Windows-only
half, the wiring of `plays()` and `same_drive()` (checked in the running app),
and exact limits.

That was before files were read from the drive, named by `land.rs` and matched
whatever their letter case. Of those parts, what is not caught here needs
another disk: one that folds case (a Mac's and a Windows PC's do, in CI; on
Linux set `PHOTO_KEEPER_FOLDING` to a folder on one) or one that cannot refuse
a taken name.

The 5 of `keeper.rs`, and why:

- The disk-full test in the second copy (2): nothing fills a disk in a test.
- A second copy stopped in the middle of one file being reported as a failed
  file instead of "stopped" (1). Stopping between files is tested.
- The byte count shown while one file is half read (2): corrected when the
  file ends, so only the progress bar would be off for a moment.

The first run caught 73 of 104. The 28 misses were closed with real tests:
progress counts, a stopped check, an unreadable file, a second copy whose
record differs, two real filesystems, and the "Open in viewer" path guard.

The import record in the second copy (`cargo mutants -f src/keeper.rs -f
src/library.rs -F 'mirror|Imported'`): 51 breaks, 46 caught, 1 would not
compile, 4 not caught, all four among the six listed above.
