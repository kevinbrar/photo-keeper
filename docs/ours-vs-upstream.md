# What is Rollport's and what is ours

Photo Keeper is [Rollport](https://github.com/artificiadrian/rollport) (MIT,
© 2026 artificiadrian; see [LICENSE](../LICENSE)) with a layer on top.
Rollport's history is in this repository, so its updates are merged.

**Based on:** Rollport 0.5.0, commit `363673b`.

## Ours

| What | Where |
| --- | --- |
| Checksums, the second copy, the check | `src-tauri/src/keeper.rs` |
| Whether two folders are on one physical drive, and whether a drive is mounted | `src-tauri/src/disks.rs` |
| A whole file gets its name, never over another | `src-tauri/src/land.rs` |
| Videos on Linux | `src-tauri/src/video.rs`, `src-tauri/tauri.linux.conf.json` |
| The library window | `library.html`, `src/library.main.ts`, `src/Library.svelte`, `src/theme.css` |
| Its parts | `src/lib/library.ts`, `src/lib/thumbs.ts`, `Safe.svelte` and `Tile.svelte` in `src/lib/components/` |
| Project rules | `AGENTS.md`, `MISSION.md`, `DECISIONS.md`, `STATUS.md`, `.github/CODEOWNERS` |

## Rollport's, changed by us

Expect a conflict here, and keep both sides' intent.

| File | Our change |
| --- | --- |
| `src-tauri/src/phone.rs` | `copy()` hashes what the phone sends and reads the file back (`landed_whole`) before naming it; names are given by `land.rs` instead of an empty file; `Proof` carries the checksum; `copy_all` records it first; what Photos shows and no import takes is counted (`gone`); originals in iCloud's store that Photos does not mark as here are looked for on the phone, and taken if their size is the original's (`look_beside`), with their Live Photo videos and edits (`companions`), and named in the log (`Beside::notes`); a Live Photo's video of a later import takes the name its still has in the folder (`Job::partners`); `gather` puts what was found together for the window |
| `src-tauri/src/library.rs` | `Imported`: the import record goes to the second copy; `there` and `writable`: a folder whose drive is away or read-only is refused |
| `src-tauri/src/lib.rs` | The library window and its commands; no import while a check runs; `UPDATES = false`; Help opens our README; zoom sets the smallest size of the window, not its size |
| `src-tauri/src/state.rs` | The name in a report's details; a folder that could not be used is tried again (`retry_folder`); a date range stays with its phone (`ranges`) and is in the report; what is possibly smaller or incomplete is counted as the folder's settings have it (`Walked::doubtful`, `incomplete`); a copy knows the files its photos already have (`Import::partners`) |
| `src-tauri/tauri.conf.json` | Name, identifier, content rules for the library window, no updater address; the import window can be any size |
| `src/lib/components/Footer.svelte` | "Photos & copies" button; no update switch |
| `src/lib/flow.ts`, `flow.test.ts` | The words about deleting from the iPhone and about iCloud; `open_library`; `Question` comes from `src/lib/help.ts`; the dates of an import and what is only in iCloud (`takenWhen`, `awayWords`) |
| `src/App.svelte`, `Sync.svelte`, `Setup.svelte` | The words in a column that suits any window size; the dates and what is only in iCloud |
| `vite.config.ts` | Two pages, and "Rollport" becomes "Photo Keeper" as the window is built, so the sentences themselves stay upstream's |
| `package.json`, `Cargo.toml`, `.github/` | Name, version, `heic-to`, `webkit2gtk`; no website, no signing; macOS and Windows jobs in CI |
| `index.html`, `tsconfig.json`, `prettier.config.ts`, `pnpm-workspace.yaml`, `lefthook.yml`, `.gitignore` | Name, second page, no website |
| `src-tauri/capabilities/default.json` | The library window |
| `README.md`, `SECURITY.md` | Ours entirely |

## Left out

Rollport's website (`site/`), its screenshot and clip scripts (`scripts/`),
`CONTRIBUTING.md`, and the workflows that publish the site.

## Taking an upstream update

```sh
git remote add upstream https://github.com/artificiadrian/rollport.git   # once
git fetch upstream --no-tags
git switch -c rollport-<version>
git merge upstream/main
```

1. Files under "Left out" come back as "deleted by us": `git rm` them.
2. New ones among them arrive silently: check `git diff --cached --stat`.
3. `src/lib/help.ts` lists the ids of Rollport's Troubleshooting questions; add
   new ones from its `site/src/help.ts` if the type check asks.
4. Read what changed around `copy()` and `Tally` in `phone.rs`: a file may be
   recorded as imported only after its checksum is.
5. Search the new sentences for "delete": nothing may hint that photos can
   leave the iPhone (DECISIONS.md, 18).
6. Check that nothing can fetch a Rollport release:
   `nothing_can_replace_this_app_with_rollport` tests it.
7. Run the checks in AGENTS.md, then the list in STATUS.md, and change "Based
   on" above.
