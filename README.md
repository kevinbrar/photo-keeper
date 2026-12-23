# Photo Keeper

A desktop app for Mac and Windows that copies the photos and videos from an
iPhone over a USB cable to a folder (an external drive works), proves each copy
matches, keeps a second copy on another disk, and shows the library by month.

It is built on [Rollport](https://github.com/artificiadrian/rollport) by
artificiadrian (MIT). Rollport does the talking to the iPhone; Photo Keeper adds
the checksums, the second copy, the check and the library window. What is whose
is in [docs/ours-vs-upstream.md](docs/ours-vs-upstream.md).

![The library](docs/library.png)
![The check of the copies](docs/check-copies.png)

> **Do not delete photos from the iPhone because this app says they were
> copied.** It copies what is on the iPhone. With "Optimize iPhone Storage" on,
> some originals are only in iCloud and the app cannot see them, even when the
> import says "Up to date". And with iCloud Photos on, deleting a photo on the
> iPhone deletes it from iCloud and your other devices too. A check for this is
> not built yet.

## Using it

1. Plug the iPhone in, unlock it, tap Trust.
2. Choose the folder the photos go to (once), press **Import** and watch them
   copy. Each file is read back and compared with what the iPhone
   sent before it counts as imported.
3. Press **Photos & copies** to open the library window.
4. On **Check copies**: choose a folder on a _different physical drive_ for the
   second copy (once), press **Update second copy**, then **Check now**. It says
   how many files were copied and whether both copies match.

The app never deletes anything, on the iPhone or on the disks.

A drive used on both Mac and Windows has to be formatted exFAT.

### On Linux

Finding the iPhone needs `usbmuxd`. Showing videos needs GStreamer's "good"
plugins and an H.264/H.265 decoder; without them the app shows a video's name
instead. On Arch:

```sh
sudo pacman -S --needed usbmuxd gst-plugins-good gst-libav
```

To install it for yourself, without sudo: `scripts/install-linux.sh`. Run it again
to update; `--uninstall` uninstalls the app.

## Changing how it looks

Ask your AI assistant. It reads [AGENTS.md](AGENTS.md), which says what is safe
to change (colours, layout, wording, the grid) and what is not (the code that
copies and checks photos).

## Working on it

Rust 1.90+, Node.js 22.18+, pnpm 11 and Tauri's
[prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
pnpm install --frozen-lockfile   # also installs the git hooks
pnpm tauri dev                   # run the app
pnpm check && pnpm test          # the window: types and tests
cd src-tauri && cargo clippy --all-targets -- -D warnings && cargo test
pnpm tauri build                 # an installer for the system you are on
```

Pushing a tag like `v0.2.0` builds unsigned Mac and Windows installers onto a
draft GitHub release. The Mac app is signed without an Apple account, so the
Mac asks for "Open Anyway" in System Settings the first time, and Windows shows "More info → Run anyway".

See [MISSION.md](MISSION.md), [DECISIONS.md](DECISIONS.md) and
[STATUS.md](STATUS.md).
