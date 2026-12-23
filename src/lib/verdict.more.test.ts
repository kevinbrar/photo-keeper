import { test } from "node:test"
import assert from "node:assert/strict"
import { verdict, type Checked, type Safety } from "./library.ts"

const FORBIDDEN = /delet|safe|can go|free (up )?space|remove/i

const side = (over: Partial<Checked> = {}): Checked => ({
    matched: 10,
    fromPhone: 10,
    adopted: 0,
    problems: [],
    stopped: false,
    ...over,
})
const none = side({ matched: 0, fromPhone: 0 })
const bad = [{ path: "a.jpg", reason: "missing" }]
const level = (s: Safety) => verdict(s).level

test("stopped outranks everything", () => {
    const library = side({
        matched: 0,
        fromPhone: 0,
        stopped: true,
        problems: bad,
    })
    assert.equal(
        level({ library, second: null, onlyHere: 4, sameDisk: true }),
        "stopped",
    )
    assert.equal(
        level({
            library: side({ problems: bad }),
            second: side({ stopped: true }),
            onlyHere: 4,
            sameDisk: null,
        }),
        "stopped",
    )
})

test("problem outranks empty, single, behind and the disk answers", () => {
    assert.equal(
        level({
            library: side({ matched: 0, fromPhone: 0, problems: bad }),
            second: null,
            onlyHere: 0,
            sameDisk: null,
        }),
        "problem",
    )
    assert.equal(
        level({
            library: side(),
            second: side({ problems: bad }),
            onlyHere: 2,
            sameDisk: true,
        }),
        "problem",
    )
})

test("empty outranks single and the disk answers; single and behind outrank them too", () => {
    assert.equal(
        level({ library: none, second: null, onlyHere: 0, sameDisk: null }),
        "empty",
    )
    assert.equal(
        level({ library: none, second: none, onlyHere: 0, sameDisk: true }),
        "empty",
    )
    assert.equal(
        level({ library: side(), second: null, onlyHere: 10, sameDisk: true }),
        "single",
    )
    assert.equal(
        level({ library: side(), second: side(), onlyHere: 1, sameDisk: true }),
        "behind",
    )
    assert.equal(
        level({ library: side(), second: side(), onlyHere: 1, sameDisk: null }),
        "behind",
    )
})

test("adopted files count, in the title too", () => {
    const library = side({ matched: 0, fromPhone: 0, adopted: 2500000 })
    const v = verdict({
        library,
        second: library,
        onlyHere: 0,
        sameDisk: false,
    })
    assert.equal(v.level, "matched")
    assert.ok(v.title.includes("2,500,000 photos and videos"), v.title)
})

test("over every combination: good only when all is well, and never an invitation to delete", () => {
    const sides = [
        side(),
        side({ matched: 1, fromPhone: 1 }),
        side({ matched: 100000, adopted: 7 }),
        none,
        side({ problems: bad }),
        side({ stopped: true }),
        side({ stopped: true, problems: bad }),
    ]
    for (const library of sides)
        for (const second of [null, ...sides])
            for (const onlyHere of [0, 1, 5000])
                for (const sameDisk of [true, false, null]) {
                    const input = { library, second, onlyHere, sameDisk }
                    const v = verdict(input)
                    const what = JSON.stringify(input)
                    const fine = (c: Checked) =>
                        !c.stopped && c.problems.length === 0
                    const good =
                        second !== null &&
                        fine(library) &&
                        fine(second) &&
                        library.matched + library.adopted > 0 &&
                        onlyHere === 0 &&
                        sameDisk === false
                    // an empty second copy beside a full library with nothing "only here" cannot happen
                    const impossible =
                        second !== null &&
                        second.matched + second.adopted === 0 &&
                        library.matched > 0 &&
                        onlyHere === 0
                    if (!impossible) {
                        assert.equal(v.good, good, what)
                        assert.equal(v.level === "matched", good, what)
                    }
                    assert.doesNotMatch(v.title, FORBIDDEN, what)
                    assert.doesNotMatch(v.detail, FORBIDDEN, what)
                }
})
