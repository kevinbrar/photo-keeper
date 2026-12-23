// What the library window says. The verdict, the part that matters, has its
// tests in verdict.test.ts.
import assert from "node:assert/strict"
import { describe, test } from "node:test"
import {
    byMonth,
    drawable,
    isHeic,
    mirrored,
    nameOf,
    percent,
    within,
    years,
    type Item,
} from "./library.ts"

const at = (year: number, month: number, day = 15): number =>
    new Date(year, month - 1, day, 12).getTime() / 1000

const item = (path: string, taken: number): Item => ({
    path,
    size: 1,
    taken,
    video: false,
})

describe("the grid", () => {
    test("groups by month, in the order given", () => {
        const groups = byMonth([
            item("c.jpg", at(2025, 1)),
            item("b.jpg", at(2024, 5, 20)),
            item("a.jpg", at(2024, 5, 2)),
        ])

        assert.deepEqual(
            groups.map((group) => [group.label, group.items.length]),
            [
                ["January 2025", 1],
                ["May 2024", 2],
            ],
        )
        assert.deepEqual(years(groups), [2025, 2024])
    })

    test("has nothing to show for nothing", () => {
        assert.deepEqual(byMonth([]), [])
    })

    test("knows a file by its name and kind", () => {
        assert.equal(nameOf("2024/05/IMG_0001.HEIC"), "IMG_0001.HEIC")
        assert.equal(nameOf("IMG_0001.HEIC"), "IMG_0001.HEIC")
        assert.equal(isHeic("2024/05/IMG_0001.HEIC"), true)
        assert.equal(isHeic("IMG_0001.jpg"), false)
        assert.equal(drawable("IMG_0001.DNG"), false)
        assert.equal(drawable("IMG_0001.mov"), true)
    })
})

describe("a video's address", () => {
    test("is its place in the library, safe in a web address", () => {
        assert.equal(
            within("http://127.0.0.1:1/s/", "2024/05/IMG 1#?%.MOV"),
            "http://127.0.0.1:1/s/2024/05/IMG%201%23%3F%25.MOV",
        )
    })
})

describe("progress", () => {
    test("is by bytes", () => {
        const half = {
            done: 1,
            total: 10,
            bytes: 50,
            totalBytes: 100,
            name: "",
        }

        assert.equal(percent(half), 50)
        assert.equal(percent(null), 0)
        assert.equal(percent({ ...half, total: 0, totalBytes: 0 }), 100)
    })

    test("of a second copy is one sentence", () => {
        const none = {
            copied: 0,
            already: 5,
            bytes: 0,
            problems: [],
            stopped: false,
            full: false,
        }

        assert.equal(mirrored(none), "Nothing new to copy.")
        assert.equal(
            mirrored({ ...none, copied: 2, full: true }),
            "2 photos and videos copied; the second disk is full.",
        )
    })
})
