// What the window shows, from the facts: every screen and the one button after
// a run. Run with `pnpm test`. Most of these need a cable pulled at the right
// moment to see by hand.
import assert from "node:assert/strict"
import { describe, test } from "node:test"
import {
    EVERYTHING,
    QUIET,
    named,
    offer,
    prints,
    screen,
    summary,
    when,
    duration,
    elapsed,
    places,
    since,
    size,
    span,
    type Batch,
    type Device,
    type Takes,
    type Need,
    type Flow,
    type Report,
    type Roll,
    type Screen,
    type Source,
} from "./flow.ts"
import { folder, iphone, kinds, listed, print, waiting } from "./fixtures.ts"
import { SENT } from "./flow.sent.ts"

const batch = (files: number, bytes = files * 1e6): Batch => ({
    files,
    bytes,
    kinds: kinds(files),
    edits: 0,
    items: files,
    newest: [],
})
const phone = iphone
/// Another phone, ready while a report waits for the first.
const work: Device = { ...iphone, udid: "00008030-000B", name: "Work iPhone" }
const ready = listed(phone)
const missing: Source = { source: "missing" }

const read = (
    fresh: number,
    bytes?: number,
    undated = false,
    missed = 0,
): Extract<Roll, { roll: "done" }> => ({
    roll: "done",
    favoritesAvailable: !undated,
    all: batch(fresh + 100),
    new: batch(fresh, bytes),
    undated,
    missed,
    away: 0,
    doubtful: 0,
    incomplete: 0,
    deleted: 0,
    counts: kinds(fresh),
    hidden: 0,
})
const reading = (
    failed: Need | null = null,
): Extract<Roll, { roll: "reading" }> => ({
    roll: "reading",
    phase: "counting",
    seen: 0,
    latest: null,
    failed,
})

const known = folder()

const flow = (changes: Partial<Flow> = {}): Flow => ({
    ...QUIET,
    source: ready,
    folder: known,
    roll: read(0),
    ...changes,
})

const finished = (changes: Partial<Report> = {}): Flow["run"] =>
    ({
        run: "finished",
        imported: 140,
        bytes: 998e6,
        seconds: 94,
        trouble: null,
        end: "done",
        newest: [],
        udid: phone.udid,
        name: phone.name,
        details: "",
        range: { range: "everything" },
        away: 0,
        doubtful: 0,
        incomplete: 0,
        deleted: 0,
        hidden: 0,
        ...changes,
    }) as Flow["run"]

/// The report a flow shows, or a failure saying what it showed instead.
function done(of: Flow): Extract<Screen, { screen: "done" }> {
    const shown = screen(of)
    assert.equal(shown.screen, "done")
    return shown as Extract<Screen, { screen: "done" }>
}

describe("the report's button and the line under it", () => {
    const cases: [string, Flow, { next: string | null; after: string }][] = [
        [
            "a reconnect with unread Photos cannot continue when Hidden album is off",
            flow({
                run: finished({ end: "unplugged" }),
                roll: read(3, 300, true),
            }),
            { next: "rescan", after: "Cannot tell which photos are hidden." },
        ],
        [
            "nothing left, but edits could not be read: look again first",
            flow({ run: finished(), roll: read(0, 0, false, 2) }),
            {
                next: "rescan",
                after: "Check again. Do not delete anything from the iPhone.",
            },
        ],
        [
            "a stopped run waits for the count, with Continue shown",
            flow({ run: finished({ end: "stopped" }), roll: null }),
            {
                next: "counting",
                after: "Scanning the camera roll…",
            },
        ],
        [
            "a run that did all of it shows no button while it counts",
            flow({ run: finished(), roll: null }),
            { next: "reading", after: "Scanning the camera roll…" },
        ],
        [
            "a stopped run shows which part of the scan is still running",
            flow({
                run: finished({ end: "stopped" }),
                roll: { ...reading(), seen: 8837, phase: "reading-photos" },
            }),
            { next: "counting", after: "Reading photo details…" },
        ],
        [
            "files left: Continue",
            flow({ run: finished(), roll: read(3) }),
            {
                next: "continue",
                after: "Press Continue to import what is left.",
            },
        ],
        [
            "a run that copied nothing starts again",
            flow({
                run: finished({ end: "full", imported: 0, bytes: 0 }),
                roll: read(3),
            }),
            { next: "continue", after: "" },
        ],
        [
            "nothing left: Check again",
            flow({ run: finished(), roll: read(0) }),
            { next: "rescan", after: "You can unplug the iPhone." },
        ],
        [
            "the cable came out and the phone is gone",
            flow({ run: finished({ end: "unplugged" }), source: missing }),
            {
                next: "later",
                after: "Connect Anna’s iPhone again to continue.",
            },
        ],
        [
            "the cable came out and another phone is there",
            flow({
                run: finished({ end: "unplugged" }),
                source: { source: "listed", devices: [work], chosen: null },
            }),
            { next: "later", after: "Connect Anna’s iPhone to continue, or" },
        ],
        [
            "back, but locked",
            flow({
                run: finished({ end: "unplugged" }),
                source: waiting({ need: "unlock" }),
            }),
            { next: "later", after: "Unlock the iPhone to continue." },
        ],
        [
            "back, but asking to be trusted",
            flow({
                run: finished({ end: "stopped" }),
                source: waiting({ need: "trust" }),
            }),
            { next: "later", after: "Tap Trust on the iPhone to continue." },
        ],
        [
            "back, but its files cannot be read yet",
            flow({
                run: finished({ end: "unplugged" }),
                roll: reading({ need: "unlock" }),
            }),
            { next: "later", after: "Unlock the iPhone to continue." },
        ],
        [
            "a run that did all of it, its phone gone",
            flow({ run: finished(), source: missing }),
            { next: null, after: "Connect the iPhone to look for new photos." },
        ],
        [
            "a stopped run, its phone gone",
            flow({ run: finished({ end: "stopped" }), source: missing }),
            {
                next: "later",
                after: "Connect Anna’s iPhone again to continue.",
            },
        ],
        [
            "a run that did all of it, back but its files cannot be read yet",
            flow({ run: finished(), roll: reading({ need: "unlock" }) }),
            { next: null, after: "Unlock the iPhone to look for new photos." },
        ],
        [
            "a camera roll that fails for another reason is not a lock",
            flow({
                run: finished(),
                roll: reading({ need: "failed", reason: "timed out" }),
            }),
            {
                next: null,
                after: "Rollport cannot read the camera roll yet and keeps trying.",
            },
        ],
        [
            "a run that did all of it needs nothing from a locked phone",
            flow({ run: finished(), source: waiting({ need: "unlock" }) }),
            { next: null, after: "You can unplug the iPhone." },
        ],
    ]

    for (const [name, of, expected] of cases)
        test(name, () => {
            const { next, after } = done(of)
            assert.deepEqual({ next, after }, expected)
        })
})

describe("the report's title, badge and words", () => {
    test("a successful run separates the transfer figures from the reassurance", () => {
        const shown = done(
            flow({ run: finished(), source: missing, roll: null }),
        )
        assert.equal(shown.title, "Imported 140")
        assert.equal(
            shown.detail,
            "998\u00a0MB in 2 minutes.\nNothing was deleted from the iPhone.",
        )
        assert.equal(shown.badge, "done")
    })

    test("matching files on disk say nothing about the rest of the phone", () => {
        const shown = done(flow({ run: finished({ imported: 0, bytes: 0 }) }))
        assert.equal(shown.title, "Nothing copied")
        assert.match(shown.detail, /matching copies in this folder/)
        assert.equal(shown.badge, "done")
    })

    test("a read failure takes priority over general iCloud advice", () => {
        const shown = done(
            flow({ run: finished(), roll: read(0, 0, false, 2) }),
        )
        assert.equal(shown.badge, "trouble")
        assert.match(
            shown.detail,
            /2 edits, Live Photo videos or iCloud originals could not be read/,
        )
        assert.doesNotMatch(shown.detail, /stored only/)
        assert.match(shown.after, /Check again/)
    })

    test("a stop that also lost files carries the trouble badge", () => {
        const shown = done(
            flow({
                run: finished({
                    end: "stopped",
                    trouble: {
                        failed: 2,
                        name: "IMG_0001.HEIC",
                        reason: "gone",
                    },
                }),
            }),
        )
        assert.equal(shown.title, "Stopped after 140")
        assert.equal(shown.badge, "trouble")
    })

    test("a report waiting for its phone offers another that is ready", () => {
        const shown = done(
            flow({
                run: finished({ end: "unplugged" }),
                source: { source: "listed", devices: [work], chosen: null },
            }),
        )
        assert.deepEqual(shown.other, { udid: work.udid, name: "Work iPhone" })
    })

    test("a report offers no phone while its own is away", () => {
        const shown = done(
            flow({ run: finished({ end: "unplugged" }), source: missing }),
        )
        assert.equal(shown.other, null)
    })

    test("a full disk before the first file", () => {
        const shown = done(
            flow({
                run: finished({ end: "full", imported: 0, bytes: 0 }),
                roll: read(3, 5e9),
                folder: { ...known, free: 1e9 },
            }),
        )
        assert.equal(shown.title, "Not enough space")
        assert.equal(shown.badge, "full")
        assert.match(
            shown.detail,
            /^Your folder’s drive needs 4(\.0)? GB more to import\.$/,
        )
    })

    test("a full disk after some: what fits is in, the rest needs room", () => {
        const shown = done(
            flow({
                run: finished({ end: "full" }),
                roll: read(3, 5e9),
                folder: { ...known, free: 1e9 },
            }),
        )
        assert.equal(shown.title, "Imported 140")
        assert.equal(shown.badge, "full")
        assert.match(
            shown.detail,
            /Your folder’s drive needs 4(\.0)?\u00A0GB more to import the rest\.$/,
        )
    })

    test("one file that would not copy is named", () => {
        const shown = done(
            flow({
                run: finished({
                    trouble: {
                        failed: 1,
                        name: "IMG_0001.HEIC",
                        reason: "gone",
                    },
                }),
            }),
        )
        assert.match(
            shown.detail,
            /IMG_0001\.HEIC could not be copied and is still on the iPhone\.$/,
        )
        assert.equal(shown.reason, "gone")
    })

    test("a file lost without a name is not called one", () => {
        const shown = done(
            flow({
                run: finished({
                    trouble: {
                        failed: 2,
                        name: "",
                        reason: "the copy stopped unexpectedly",
                    },
                }),
            }),
        )
        assert.doesNotMatch(shown.detail, /The first was/)
    })

    test("a failed run passes on what the machine said", () => {
        const shown = done(
            flow({ run: finished({ end: "failed", reason: "disk gone" }) }),
        )
        assert.equal(shown.title, "Import failed")
        assert.equal(shown.reason, "disk gone")
    })

    test("another import in the folder is a wait, not a failure", () => {
        const shown = done(
            flow({
                run: finished({ end: "busy", imported: 0 }),
            }),
        )
        assert.equal(shown.title, "Another import is running")
        assert.equal(shown.badge, "stopped")
        assert.equal(shown.reason, "")
    })

    test("a camera roll that cannot be read is not said to be counted", () => {
        const shown = done(
            flow({
                run: finished({ end: "unplugged" }),
                roll: reading({ need: "unlock" }),
            }),
        )
        assert.doesNotMatch(shown.detail, /Counting/)
    })

    test("a broken folder is named in its advice", () => {
        const shown = screen(
            flow({
                folder: {
                    folder: "broken",
                    path: "~/Pictures/iPhone",
                    reason: "gone",
                },
            }),
        )
        assert.ok(shown.screen === "setup")
        assert.match(shown.said.detail, /~\/Pictures\/iPhone is there/)
    })

    test("a pulled cable says so", () => {
        const shown = done(flow({ run: finished({ end: "unplugged" }) }))
        assert.equal(shown.title, "Disconnected after 140")
        assert.equal(shown.badge, "unplugged")
    })
})

describe("the ready screen counts as the Photos app does", () => {
    test("a Live Photo's clip and an edit ride along", () => {
        const roll = read(0)
        assert.ok(roll.roll === "done")
        roll.new = {
            files: 324,
            items: 234,
            bytes: 1e9,
            // 78 Live Photo videos and 12 edits come with their photos.
            kinds: kinds(219, 15),
            edits: 0,
            newest: [],
        }
        const shown = screen(flow({ roll }))
        assert.ok(shown.screen === "ready")
        assert.equal(shown.items, 234)
        assert.equal(shown.details, "219 photos and 15 videos (324 files)")
    })

    test("edits and videos whose photos the folder has are named", () => {
        const roll = read(0)
        assert.ok(roll.roll === "done")
        roll.new = {
            files: 49,
            items: 49,
            bytes: 1e8,
            kinds: kinds(0, 0, 9),
            edits: 40,
            newest: [],
        }
        const shown = screen(flow({ roll }))
        assert.ok(shown.screen === "ready")
        assert.equal(shown.details, "9 Live Photo videos and 40 edits")
    })
})

describe("the prints", () => {
    const roll: Roll = {
        ...read(3),
        all: { ...batch(103), newest: [print("/DCIM/a.HEIC")] },
        new: { ...batch(3), newest: [print("/DCIM/new.HEIC")] },
    } as Roll
    const at = (path: string) => `${phone.udid}${path}`

    test("ready shows what is new, of this phone", () => {
        const of = flow({ roll })
        assert.deepEqual(
            prints(of, screen(of)).still.map(({ key }) => key),
            [at("/DCIM/new.HEIC")],
        )
    })

    test("a report shows what its run copied", () => {
        const of = flow({
            roll,
            run: finished({ newest: [print("/DCIM/run.HEIC")] }),
        })
        assert.deepEqual(
            prints(of, screen(of)).still.map(({ key }) => key),
            [at("/DCIM/run.HEIC")],
        )
    })

    test("a report that copied nothing shows what the folder has", () => {
        const of = flow({ roll, run: finished({ imported: 0 }) })
        assert.deepEqual(
            prints(of, screen(of)).still.map(({ key }) => key),
            [at("/DCIM/a.HEIC")],
        )
    })

    test("a copy deals the photo that landed last", () => {
        const of = flow({
            roll,
            run: {
                run: "copying",
                done: 1,
                total: 3,
                bytes: 1,
                totalBytes: 3,
                eta: null,
                latest: {
                    path: "/DCIM/landed.MOV",
                    name: "landed.MOV",
                    kind: "videos",
                    edit: false,
                },
            },
        })
        assert.deepEqual(prints(of, screen(of)).latest, {
            key: at("/DCIM/landed.MOV"),
            name: "landed.MOV",
            kind: "videos",
        })
    })
})

describe("the date ranges in words", () => {
    test("each preset, as Options lists it", () => {
        assert.equal(when({ range: "everything" }), "Any date")
        assert.equal(when({ range: "last", days: 7 }), "Last 7 days")
        assert.equal(when({ range: "last", days: 365 }), "Last 12 months")
    })

    test("the ready screen says which dates it is about to import", () => {
        const dates = (range: Flow["range"]) => {
            const shown = screen(flow({ roll: read(3), range }))
            assert.ok(shown.screen === "ready")
            return shown.dates
        }
        assert.equal(dates({ range: "everything" }), "Taken on any date")
        assert.equal(
            dates({ range: "last", days: 7 }),
            "Taken in the last 7 days",
        )
        assert.equal(
            dates({ range: "last", days: 365 }),
            "Taken in the last 12 months",
        )
        const two = { from: "2026-09-04", to: "2026-09-11" }
        assert.equal(
            dates({ range: "between", ...two }),
            `Taken ${span(two.from, two.to)}`,
        )
    })
})

describe("the media types in words", () => {
    test("short enough for one line", () => {
        assert.equal(named(EVERYTHING), "All media")
        const without = (...off: Takes) =>
            named(EVERYTHING.filter((kind) => !off.includes(kind)))
        assert.equal(without("liveVideos"), "No Live Photo videos")
        // Without the Live Photos, their videos are not a kind of their own.
        assert.equal(without("livePhotos"), "No Live Photos")
        assert.equal(without("screenshots", "screenRecordings"), "4 of 6 kinds")
        assert.equal(named(["liveVideos", "videos"]), "Videos only")
    })
})

describe("Only favorites", () => {
    test("the active filter comes before a date range that may be cut off", () => {
        assert.equal(
            summary({ range: "everything" }, EVERYTHING, true),
            "Only favorites, any date, all media",
        )
        const range = { range: "last", days: 7 } as const
        assert.equal(
            summary(range, EVERYTHING, true),
            "Only favorites, last 7 days, all media",
        )
        assert.equal(
            summary(range, EVERYTHING, false),
            "Last 7 days, all media",
        )
    })

    test("calendar dates keep their local capitalization after Favorites", () => {
        const range = {
            range: "between",
            from: "2025-03-01",
            to: "2025-04-15",
        } as const
        assert.equal(
            summary(range, EVERYTHING, true),
            `Only favorites, ${when(range)}, all media`,
        )
    })

    test("an empty selection explains that it only counted favorites", () => {
        const roll = { ...read(0), all: batch(0) }
        const shown = screen(flow({ favoritesOnly: true, roll }))
        assert.ok(shown.screen === "current")
        assert.match(shown.detail, /No favorites/)
    })

    test("unreadable favorites block a filtered import and a false Up to date", () => {
        for (const fresh of [0, 3]) {
            const roll = { ...read(fresh), favoritesAvailable: false }
            const shown = screen(flow({ favoritesOnly: true, roll }))
            assert.ok(shown.screen === "prompt")
            assert.equal(shown.said.title, "Cannot read Favorites")
            assert.equal(shown.said.again, true)
            assert.equal(
                screen(flow({ roll })).screen,
                fresh ? "ready" : "current",
            )
        }
    })

    test("Continue waits for favorite marks even when Hidden is on", () => {
        const shown = done(
            flow({
                favoritesOnly: true,
                folder: folder({ takes: [...EVERYTHING, "hidden"] }),
                roll: read(0, 0, true),
                run: finished({ end: "unplugged" }),
            }),
        )
        assert.equal(shown.next, "rescan")
        assert.equal(shown.after, "Cannot read Favorites.")
    })

    test("a rescan without favorite marks cannot say how many are left", () => {
        for (const end of ["unplugged", "stopped"] as const) {
            const shown = done(
                flow({
                    favoritesOnly: true,
                    roll: { ...read(0), favoritesAvailable: false },
                    run: finished({ end }),
                }),
            )
            assert.equal(shown.next, "rescan")
            assert.equal(shown.after, "Cannot read Favorites.")
            assert.doesNotMatch(shown.detail, /No new items|left to import/)
        }
    })
})

describe("which screen wins", () => {
    test("scan phases change while the count and hidden previews stay put", () => {
        for (const phase of [
            "counting",
            "reading-photos",
            "checking-edits",
        ] as const) {
            const of = flow({ roll: { ...reading(), phase, seen: 8800 } })
            const shown = screen(of)
            assert.deepEqual(shown, { screen: "counting", phase, found: 8800 })
            assert.equal(prints(of, shown).latest, null)
        }
    })

    test("a copy outranks the cable", () => {
        const shown = screen(
            flow({
                source: waiting({ need: "unlock" }),
                run: {
                    run: "copying",
                    done: 1,
                    total: 2,
                    bytes: 1,
                    totalBytes: 2,
                    eta: null,
                    latest: null,
                },
            }),
        )
        assert.equal(shown.screen, "importing")
    })

    test("a report outranks a missing phone", () => {
        assert.equal(
            screen(flow({ source: missing, run: finished() })).screen,
            "done",
        )
    })

    test("a phone that waits is asked for before its camera roll", () => {
        const shown = screen(
            flow({ source: waiting({ need: "trust" }), roll: null }),
        )
        assert.equal(shown.screen, "prompt")
    })

    test("a camera roll that cannot be read asks for the phone unlocked", () => {
        const shown = screen(flow({ roll: reading({ need: "unlock" }) }))
        assert.ok(shown.screen === "prompt")
        assert.equal(shown.said.title, "Unlock the iPhone")
        assert.equal(shown.said.art, "lock")
    })

    test("a camera roll that will not open for another reason is a failure", () => {
        const shown = screen(
            flow({
                roll: reading({
                    need: "failed",
                    reason: "AFC refused the connection",
                }),
            }),
        )
        assert.ok(shown.screen === "prompt")
        assert.equal(shown.said.title, "Cannot read the camera roll")
        assert.equal(shown.said.art, "trouble")
    })

    test("a full disk is said before a network drive", () => {
        const shown = screen(
            flow({
                roll: read(3, 5e9),
                folder: {
                    ...known,
                    free: 1e9,
                    network: true,
                },
            }),
        )
        assert.ok(shown.screen === "ready")
        assert.equal(shown.warning?.tone, "space")
    })

    test("undated files are said before a network drive", () => {
        const shown = screen(
            flow({
                roll: read(3, undefined, true),
                folder: {
                    ...known,
                    network: true,
                    takes: [...EVERYTHING, "hidden"],
                },
            }),
        )
        assert.ok(shown.screen === "ready")
        assert.match(shown.warning?.text ?? "", /could not read Photos/)
    })

    test("without Photos, a folder that leaves hidden photos does not import", () => {
        const shown = screen(flow({ roll: read(3, undefined, true) }))
        assert.ok(shown.screen === "prompt")
        assert.match(shown.said.title, /hidden/)
    })

    test("nothing new, but Photos unread: never Up to date", () => {
        const shown = screen(
            flow({
                roll: read(0, 0, true),
                folder: { ...known, takes: ["screenshots", "hidden"] },
            }),
        )
        assert.ok(shown.screen === "prompt")
        assert.equal(shown.said.title, "Cannot tell if everything is here")
        assert.equal(shown.said.again, true)
    })

    test("nothing new, but edits unread: never Up to date", () => {
        const shown = screen(flow({ roll: read(0, 0, false, 1) }))
        assert.ok(shown.screen === "prompt")
        assert.match(
            shown.said.detail,
            /^1 edit, Live Photo video or iCloud original could not/,
        )
    })

    test("edits that could not be read are said under Import", () => {
        const shown = screen(flow({ roll: read(3, undefined, false, 2) }))
        assert.ok(shown.screen === "ready")
        assert.equal(
            shown.warning?.text,
            "2 edits, Live Photo videos or iCloud originals could not be read.",
        )
        assert.equal(shown.warning?.again, true)
    })

    test("nothing new and never imported: no last import is named", () => {
        const shown = screen(flow({ roll: read(0) }))
        assert.ok(shown.screen === "current")
        assert.doesNotMatch(shown.detail, /The last import/)
    })

    test("Up to date describes the history, even if a copy was moved", () => {
        const shown = screen(
            flow({ folder: folder({ lastImport: Date.now() / 1000 }) }),
        )
        assert.ok(shown.screen === "current")
        assert.equal(
            shown.detail,
            "All 100 matches are in this folder’s import history.\nThe last import was today.",
        )
    })

    test("an empty selection does not mean an empty phone", () => {
        const roll = read(0)
        assert.ok(roll.roll === "done")
        roll.all = batch(0)
        const shown = screen(
            flow({
                folder: folder({ takes: ["videos"] }),
                range: { range: "last", days: 7 },
                roll,
            }),
        )
        assert.ok(shown.screen === "current")
        assert.match(shown.detail, /no matches.*dates and media types/)
        assert.doesNotMatch(shown.detail, /iCloud/)
    })

    test("no folder yet: the phone's need comes first", () => {
        const shown = screen(
            flow({
                source: waiting({ need: "trust" }),
                folder: { folder: "unset", suggested: null },
            }),
        )
        assert.ok(shown.screen === "setup")
        assert.equal(shown.said.title, "Tap Trust on the iPhone")
    })
})

describe("sizes and times, as a person says them", () => {
    test("a size is said as it rounds", () => {
        for (const [bytes, said] of [
            [0, "0 B"],
            [999, "999 B"],
            [1_000, "1.0 KB"],
            [9_940_000, "9.9 MB"],
            [9_960_000, "10 MB"],
            [999_499, "999 KB"],
            [999_950, "1.0 MB"],
            [999_600_000, "1.0 GB"],
        ] as const)
            assert.equal(size(bytes), said.replace(" ", "\u00A0"))
    })

    test("a span that has happened", () => {
        for (const [seconds, said] of [
            [0, "1 second"],
            [59, "59 seconds"],
            [60, "1 minute"],
            [89, "1 minute"],
            [3599, "1 hour"],
            [5400, "1 hour 30 minutes"],
            [7200, "2 hours"],
        ] as const)
            assert.equal(elapsed(seconds), said)
    })

    test("time left is not a number under a minute", () => {
        assert.equal(duration(44), "Less than a minute left")
        assert.equal(duration(45), "About 1 minute left")
        assert.equal(duration(150), "About 3 minutes left")
    })

    test("a day is today, yesterday, or a date with its year only if not this one", () => {
        const noon = new Date()
        noon.setHours(12, 0, 0, 0)
        const at = (date: Date) => date.getTime() / 1000
        const daysBack = (days: number) => {
            const day = new Date(noon)
            day.setDate(day.getDate() - days)
            return day
        }

        assert.equal(since(at(noon)), "today")
        assert.equal(since(at(daysBack(1))), "yesterday")

        const lastYear = new Date(noon.getFullYear() - 1, 2, 4, 12)
        assert.match(
            since(at(lastYear)),
            new RegExp(`${lastYear.getFullYear()}`),
        )

        // Three days back is this year unless today is 1 to 3 January.
        const earlier = daysBack(3)
        if (earlier.getFullYear() === noon.getFullYear())
            assert.doesNotMatch(since(at(earlier)), /\d{4}/)
    })
})

describe("a folder's path, from whole to shortest", () => {
    test("a drive keeps its name first, and the middle gives way", () => {
        assert.deepEqual(
            places(
                "/Volumes/Photo Archive 2026/Family/Anna/iPhone imports/September",
            ),
            [
                "Photo Archive 2026/Family/Anna/iPhone imports/September",
                "Photo Archive 2026/…/Anna/iPhone imports/September",
                "Photo Archive 2026/…/iPhone imports/September",
                "Photo Archive 2026/…/September",
                "…/September",
            ],
        )
    })

    test("the home folder is ~, as Rust sends it, and no other is", () => {
        assert.deepEqual(places("~/Pictures/iPhone"), [
            "~/Pictures/iPhone",
            "~/…/iPhone",
            "…/iPhone",
        ])
        assert.equal(
            places("/Users/Shared/Photos/iPhone")[0],
            "/Users/Shared/Photos/iPhone",
        )
    })

    test("a Linux drive is its name", () => {
        assert.equal(
            places("/run/media/anna/PHOTOS/iPhone")[0],
            "PHOTOS/iPhone",
        )
        assert.equal(places("/media/anna/PHOTOS/iPhone")[0], "PHOTOS/iPhone")
        assert.equal(places("/mnt/photos/iPhone")[0], "photos/iPhone")
    })

    test("a Windows drive keeps its letter", () => {
        assert.deepEqual(places("D:\\Photos\\Family\\iPhone"), [
            "D:\\Photos\\Family\\iPhone",
            "D:\\…\\Family\\iPhone",
            "D:\\…\\iPhone",
            "…\\iPhone",
        ])
    })
})

describe("the newer Rollport in the settings menu", () => {
    const at = (newer: Parameters<typeof offer>[0]) => offer(newer)

    test("an offer installs, and a download can be cancelled", () => {
        assert.equal(at({ version: "0.3.1", stage: "offered" }).act, "install")
        const downloading = at({
            version: "0.3.1",
            stage: "downloading",
            got: 5_000_000,
            total: 10_000_000,
        })
        assert.equal(downloading.act, "cancel")
        assert.equal(downloading.sub, "5.0\u00A0MB of 10\u00A0MB")
        assert.equal(
            at({ version: "0.3.1", stage: "downloading", got: 0, total: null })
                .sub,
            "0\u00A0B so far",
        )
    })

    test("an install under way takes no click", () => {
        assert.equal(at({ version: "0.3.1", stage: "installing" }).act, null)
    })

    test("a failure is said as one, and only a failure", () => {
        const retry = at({
            version: "0.3.1",
            stage: "retry",
            reason: "No connection",
        })
        assert.deepEqual(
            [retry.failed, retry.sub, retry.act],
            [true, "No connection", "install"],
        )
        const portable = at({ version: "0.3.1", stage: "manual", reason: null })
        assert.deepEqual(
            [portable.failed, portable.sub, portable.act],
            [false, "Download it from the website", "website"],
        )
        assert.equal(
            at({
                version: "0.3.1",
                stage: "manual",
                reason: "Could not install",
            }).failed,
            true,
        )
    })
})

describe("a folder being opened", () => {
    test("names the folder it opens", () => {
        const shown = screen(
            flow({ folder: { folder: "opening", path: "~/Pictures/iPhone" } }),
        )
        assert.equal(shown.screen, "setup")
        assert.equal(
            shown.screen === "setup" && shown.said.title,
            "Opening ~/Pictures/iPhone",
        )
    })
})

describe("an update that installs", () => {
    const installing: Flow["updates"] = {
        check: true,
        newer: { version: "9.9.9", stage: "installing" },
    }

    test("holds Import on the ready screen, and says why", () => {
        const shown = screen(flow({ roll: read(3), updates: installing }))
        assert.equal(shown.screen === "ready" && shown.blocked, true)
        assert.match(
            (shown.screen === "ready" && shown.warning?.text) || "",
            /updating/,
        )
    })

    test("holds Check again on a report, Up to date and the hidden prompt", () => {
        const report = screen(
            flow({ run: finished(), roll: read(0), updates: installing }),
        )
        assert.equal(report.screen === "done" && report.next, null)
        const current = screen(flow({ roll: read(0), updates: installing }))
        assert.equal(current.screen === "current" && current.blocked, true)
        const hidden = screen(
            flow({ roll: read(3, undefined, true), updates: installing }),
        )
        assert.equal(hidden.screen === "prompt" && hidden.said.again, undefined)
    })

    test("holds Continue on a report", () => {
        const shown = screen(
            flow({
                run: finished({ end: "stopped" }),
                roll: read(3),
                updates: installing,
            }),
        )
        assert.equal(shown.screen === "done" && shown.next, "later")
    })
})

test("a short disk with Photos unread says both, and offers Check again", () => {
    const shown = screen(
        flow({
            folder: folder({ free: 1e6, takes: [...EVERYTHING, "hidden"] }),
            roll: read(3, 3e9, true),
        }),
    )
    assert.ok(shown.screen === "ready" && shown.warning)
    assert.equal(shown.warning.tone, "space")
    assert.match(shown.warning.text, /drive needs .* dates may be off/)
    assert.equal(shown.warning.again, true)
})

test("a report that went wrong links to the question about it", () => {
    const section = (run: Flow["run"]) => {
        const shown = screen(flow({ run, roll: read(3) }))
        return shown.screen === "done" ? shown.links[0]?.section : "no report"
    }
    assert.equal(
        section(finished({ end: "failed", reason: "x" } as Partial<Report>)),
        "not-copied",
    )
    assert.equal(
        section(
            finished({
                trouble: { failed: 1, name: "IMG_1.HEIC", reason: "x" },
            }),
        ),
        "not-copied",
    )
    assert.equal(section(finished({ end: "busy" })), "folder-busy")
    assert.equal(section(finished({ end: "full" })), "not-enough-space")
    assert.equal(section(finished()), undefined)
})

describe("the report's button word", () => {
    test("Import after a run that copied nothing, Continue after one that did", () => {
        const word = (imported: number) => {
            const shown = screen(
                flow({
                    run: finished({ end: "stopped", imported }),
                    roll: read(3),
                }),
            )
            return shown.screen === "done" && shown.button
        }
        assert.equal(word(0), "Import")
        assert.equal(word(5), "Continue")
    })
})

describe("what Rust really sends", () => {
    test("every sample has a screen, and every screen is reached", () => {
        const shown = new Set(SENT.map((flow) => screen(flow).screen))
        for (const name of [
            "setup",
            "prompt",
            "counting",
            "current",
            "ready",
            "importing",
            "done",
        ])
            assert.ok(shown.has(name as Screen["screen"]), name)
    })
})

describe("photos whose originals are not on the iPhone", () => {
    const away = (n: number, fresh = 0) => ({ ...read(fresh), away: n })

    test("nothing new is not called up to date, and the number is said", () => {
        const shown = screen(flow({ roll: away(4120) }))
        assert.ok(shown.screen === "current")
        assert.doesNotMatch(shown.title, /up to date/i)
        assert.match(shown.away ?? "", /^4,?120 more .* are not copied/)
    })

    test("a filter that leaves photos out does not speak for the iPhone", () => {
        const shown = screen(
            flow({ roll: away(4120), range: { range: "last", days: 7 } }),
        )
        assert.ok(shown.screen === "current")
        assert.doesNotMatch(shown.title, /iPhone|up to date/i)
    })

    test("not counted is not none", () => {
        const roll = { ...read(0), away: null }
        const shown = screen(flow({ roll }))
        assert.ok(shown.screen === "current")
        assert.doesNotMatch(shown.title, /up to date/i)
        assert.match(shown.away ?? "", /may hold more in iCloud/)
    })

    test("a report says its own dates and count, also with the phone gone", () => {
        const run = finished({ range: { range: "last", days: 7 }, away: 4120 })
        const shown = done(flow({ run, source: missing, roll: null }))
        assert.equal(shown.dates, "Taken in the last 7 days")
        assert.match(shown.away ?? "", /^4,?120 more/)
    })

    test("a network folder's note does not hide it", () => {
        const shown = screen(
            flow({ roll: away(9, 3), folder: folder({ network: true }) }),
        )
        assert.ok(shown.screen === "ready")
        assert.match(shown.warning?.text ?? "", /^9 more .* network drive/)
    })

    test("with none elsewhere it is up to date", () => {
        const shown = screen(flow({ roll: away(0) }))
        assert.ok(shown.screen === "current")
        assert.equal(shown.title, "Up to date")
        assert.equal(shown.away, null)
    })

    test("what is on the iPhone but may be smaller is not called iCloud's", () => {
        const roll = { ...read(0), doubtful: 4 }
        const shown = screen(flow({ roll }))
        assert.ok(shown.screen === "current")
        assert.doesNotMatch(shown.title, /up to date/i)
        assert.match(
            shown.away ?? "",
            /^4 photos or videos on this iPhone are not copied/,
        )
        assert.doesNotMatch(shown.away ?? "", /iCloud/)

        const ready = screen(flow({ roll: { ...read(3), doubtful: 4 } }))
        assert.ok(ready.screen === "ready")
        assert.match(
            ready.warning?.text ?? "",
            /^4 photos or videos on this iPhone/,
        )

        const run = finished({ doubtful: 1 })
        const gone = done(flow({ run, source: missing, roll: null }))
        assert.match(
            gone.away ?? "",
            /^1 photo or video on this iPhone is not copied/,
        )
    })

    test("a missing Live Photo video or edit is not up to date", () => {
        const roll = { ...read(0), incomplete: 2 }
        const shown = screen(flow({ roll }))
        assert.ok(shown.screen === "current")
        assert.equal(shown.title, "Nothing new to import")
        assert.match(
            shown.away ?? "",
            /^2 photos or videos have an edit .* that part is not copied/,
        )

        const ready = screen(flow({ roll: { ...read(3), incomplete: 2 } }))
        assert.ok(ready.screen === "ready")
        assert.match(ready.warning?.text ?? "", /^2 photos or videos .* edit/)

        const run = finished({ incomplete: 1 })
        const gone = done(flow({ run, source: missing, roll: null }))
        assert.match(
            gone.away ?? "",
            /^1 photo or video has an edit .* that part is not copied/,
        )
    })

    test("a report of an import says it too", () => {
        const shown = done(flow({ run: finished(), roll: away(1) }))
        assert.match(shown.away ?? "", /^1 more .* is not copied/)
    })

    test("before Import it is a note, behind a disk that is too small", () => {
        const shown = screen(flow({ roll: away(4120, 3) }))
        assert.ok(shown.screen === "ready")
        assert.equal(shown.warning?.tone, "note")
        assert.match(shown.warning?.text ?? "", /more in Photos are not copied/)

        const full = screen(
            flow({ roll: away(4120, 3), folder: folder({ free: 1 }) }),
        )
        assert.ok(full.screen === "ready")
        assert.equal(full.warning?.tone, "space")
    })
})

describe("photos left in Recently Deleted and the Hidden album", () => {
    const held = (deleted: number | null, hidden = 0, fresh = 0) => ({
        ...read(fresh),
        deleted,
        hidden,
    })
    const said = (of: Flow) => {
        const shown = screen(of)
        assert.ok("held" in shown, shown.screen)
        return shown.held
    }

    test("the number is said before, after and without an import", () => {
        const words = /^Left out: 1,?250 in Recently Deleted\.$/
        assert.match(said(flow({ roll: held(1250) })) ?? "", words)
        assert.match(said(flow({ roll: held(1250, 0, 3) })) ?? "", words)
        assert.match(
            said(flow({ run: finished(), roll: held(1250) })) ?? "",
            words,
        )
        assert.equal(
            said(flow({ roll: held(1) })),
            "Left out: 1 in Recently Deleted.",
        )
    })

    test("none, or not known, shows no line", () => {
        for (const n of [0, null])
            for (const fresh of [0, 3])
                assert.equal(said(flow({ roll: held(n, 0, fresh) })), null)
        assert.equal(said(flow({ run: finished(), roll: held(0) })), null)
    })

    test("a disk that is too small does not hide it", () => {
        const of = flow({ roll: held(9, 0, 3), folder: folder({ free: 1 }) })
        assert.match(said(of) ?? "", /9 in Recently Deleted/)
    })

    test("a report says it with the phone gone", () => {
        const run = finished({ deleted: 9, hidden: 2 })
        assert.equal(
            said(flow({ run, source: missing, roll: null })),
            "Left out: 9 in Recently Deleted, 2 hidden.",
        )
    })

    test("hidden photos are said only while the folder leaves them", () => {
        assert.equal(
            said(flow({ roll: held(0, 12, 3) })),
            "Left out: 12 hidden.",
        )
        const takes = [...folder().takes, "hidden" as const]
        assert.equal(
            said(flow({ roll: held(0, 12, 3), folder: folder({ takes }) })),
            null,
        )
    })
})
