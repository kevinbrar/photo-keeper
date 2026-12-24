# Decisions

Newest at the bottom. Each one says what was decided and why, so nobody has to
guess later. Add to it; do not rewrite history.

1. **Built on Rollport, not from scratch.** Rollport (MIT) already imports from
   an iPhone over USB on Mac and Windows, copies to a scratch file, syncs,
   checks the size and renames into place, and has its own tests. The upstream
   history is kept (remote `upstream`) so its fixes can be merged.

2. **Cable only, nothing always on.** She wants to see the photos move. No
   server, no Wi-Fi backup.

3. **The app never deletes from the iPhone.** Removing files from the phone's
   DCIM folder over USB leaves the Photos database pointing at files that are
   gone. Deleting is done by her, in the Photos app.

4. **Every imported file is hashed twice.** SHA-256 of the bytes as the iPhone
   sends them, then SHA-256 of the file read back before it gets its name. A mismatch fails that file and it is tried again. The hash is kept
   in `photo-keeper-checksums.db` in the library folder, marked `phone`.
   On Linux both this read-back and "Check now" have the computer drop its
   memory of the file first, so the bytes come from the drive; a test counts
   them. On macOS the same is asked for but nobody has measured it, and on
   Windows it is not, so there an answer can come from memory, also from
   "Check now" soon after an import. The app says "read back from the drives"
   only on Linux, and elsewhere says to unplug the drive first.
   A file gets its name only when it is whole, synced and checked, in one step
   that refuses a taken name (`src-tauri/src/land.rs`). An empty file without
   a checksum is a problem to report, never a photo.

5. **A checksum is never replaced by the file it describes.** A file found
   with no checksum is given one marked `disk` (the app says it cannot vouch
   that these match the iPhone). After that a file that differs from its
   checksum is a problem to report, never a reason to update the checksum.

6. **The second copy only adds.** It copies what is missing, verifies each file
   by reading it back, and never replaces or removes a file already there. A
   file that differs is reported and left alone. It must be a different folder,
   not inside the library.

7. **"Safe to delete" is decided in one function**, `verdict()` in
   `src/lib/library.ts`, and only when both copies matched in full and the
   second copy holds everything. One copy is never "safe".

8. **Separate checksum database.** Rollport's `rollport-library.db` is left
   exactly as upstream writes it, so upstream changes merge cleanly.

9. **The library window reads the folder, not a database.** The gallery lists
   the media files on disk and groups them by the file date (which the import
   sets to when the photo was taken). Nothing to get out of sync, and it works
   on either computer the drive is plugged into.

10. **Thumbnails are made in the window and cached in the webview's storage**,
    never written to the library. HEIC photos are decoded with `heic-to`
    (libheif, LGPL-3.0, loaded as its own module) where the webview cannot
    draw them (Windows).

11. **Guard rails for the assistant are in the repository**: AGENTS.md says
    what may change; `.github/CODEOWNERS` makes changes to the copy and check
    code need Kevin's review; CI runs every test on every pull request.

12. **Real-iPhone testing is manual.** CI has no iPhone. Before the first real
    use, and after any change under `src-tauri/`, run the checklist in
    STATUS.md with a real phone.

13. **Installers are unsigned.** Signing needs Apple's and Microsoft's paid
    certificates. For one household the first-open warning is acceptable.

14. **Two folders on one disk are not two copies.** The check refuses to say
    "safe" when the library and the second copy are on the same disk, and the
    library cannot be its own second copy. On Windows this compares drive
    letters, so two partitions of one physical disk still count as two.

15. **A result is thrown away when anything changes.** A new import, another
    folder, a disk plugged in or pulled out, or a check that fails all clear
    the last verdict, so an old "safe" is never left on screen.

16. **`main` requires CI, not Kevin's approval.** The `Rust` and `Window`
    checks must pass before a merge. Kevin chose not to be a required
    reviewer, so CODEOWNERS only asks him for a review; decision 11's "need
    Kevin's review" rests on AGENTS.md, not on GitHub. The repository is
    public because GitHub's free plan has no branch protection for private
    ones; it holds code only, never photos.

17. **The second copy carries the import record.** "Update second copy" adds
    the rows of the library's `rollport-library.db` to the second copy's, but
    only after a run in which every photo arrived: a second copy that claimed
    a photo it lacks would never fetch it from the phone. A run does not
    count if the library itself has lost a photo it has a checksum for, or a
    file in the second copy is no longer the size written down. A file changed
    without changing size is found by "Check now", not here: reading every
    byte on each update would make it as slow as the check. Rows are added,
    never changed or removed, so decision 8 holds for both databases. The
    safety verdict does not depend on this record.

18. **The app never says photos can be deleted from the iPhone** (replaces the
    last step of 7). It did, once both copies matched and the import said "Up
    to date". Both can be true while originals are only in iCloud, where the
    app cannot see them; and with iCloud Photos on, deleting on the iPhone
    deletes from iCloud too. The check now says what it compared, and `KEEP`
    in `src/lib/library.ts` stands beside every result. This stays until there
    is a real check of what is only in iCloud.

19. **"Another drive" means another physical drive** (replaces 14's test).
    On Linux the kernel is asked what each folder's mount is made of, through
    encryption, LVM, RAID, btrfs and loop files, down to the drive
    (`src-tauri/src/disks.rs`). A network share, two disks in one box and a disk
    made by software count as "cannot tell". Where that is not built yet (macOS, Windows) or
    cannot be told, the app says so instead of saying "two drives".

20. **Rollport 0.5.0 underneath, and its self-update off.** Upstream is merged,
    not copied, so `git merge upstream/main` keeps working. Its update check
    would have replaced this app with Rollport.
    [docs/ours-vs-upstream.md](docs/ours-vs-upstream.md) lists what is ours.

21. **Videos on Linux come from a small server in the app.** WebKitGTK cannot
    play Tauri's own addresses. The server listens on this computer only, on a
    random port behind a random secret, and gives out only photos and videos of
    the library folder. No video is put on the page if GStreamer lacks a part
    WebKitGTK ends the page over, and a page that dies anyway is opened again
    without videos. macOS and Windows are not affected.
    With an NVIDIA card, two things are set before the window opens: frames go
    through memory (`WEBKIT_GST_DISABLE_GL_SINK`), because the driver crashed
    the page, and gst-libav decodes before NVIDIA's decoder, which stopped at
    the first frame of HEVC. Both can be overruled from outside.

22. **A library whose drive is not there is refused, not made anew.** On Linux
    drives are mounted under `/run/media`, `/media` or `/mnt`. If the library or
    the second copy is under one of those and nothing is mounted there, the app
    says so and writes nothing, even if a folder of that name exists: it would
    be on the system disk. A plain folder under `/mnt` is therefore refused
    too. A folder on a drive mounted read-only is refused when it is chosen,
    not at the first photo. Both are looked at again when the window is
    clicked.

23. **The import window is any size, from 400 by 600 up.** Rollport's has one
    fixed size, and a tiling desktop (Hyprland) floats such a window and will
    not tile it. The words stay in a column in the middle, and zoom changes the
    page and the smallest size, not the window.

24. **What an import leaves out is said beside its number.** The dates it takes
    stand above Import, because the date range goes back to any date each time
    the app opens; it survives a loose cable and a phone still locked. And what
    Photos shows and no import takes is counted: rows of Photos.sqlite whose
    file is not there, or that Photos marks as iCloud's.
    With any, the app does not say "Up to date".

25. **The iPhone says whether a file is on it, not Photos' record.** Photos does
    not mark every original from iCloud's store that is on the phone, as
    a real one showed. So the phone is asked, and only what it
    does not have is counted as iCloud's. An unmarked file is imported if its
    size is the one Photos gives for the original. If the size differs or is
    not given, it may be a smaller version: it is not copied, and the window
    says so apart from what is in iCloud. A Live Photo's video or an edit that
    Photos lists and the phone does not have makes the photo incomplete: it is
    copied, and the window says what is missing instead of "Up to date". An edited
    video without its edited photo is such a missing edit. An edited photo
    without its edited video is not: Live may have been turned off in Photos,
    so only the log says it.
