import { test } from "node:test"
import assert from "node:assert/strict"
import { verdict, KEEP, type Checked, type Safety } from "./library.ts"

const FORBIDDEN = /delet|safe|can go|free (up )?space|remove/i

const side = (over: Partial<Checked> = {}): Checked => ({
    matched: 10,
    fromPhone: 10,
    adopted: 0,
    problems: [],
    stopped: false,
    ...over,
})
const safety = (over: Partial<Safety> = {}): Safety => ({
    library: side(),
    second: side(),
    onlyHere: 0,
    sameDisk: false,
    ...over,
})
const bad = [{ path: "2024/a.jpg", reason: "changed" }]

function check(input: Safety, level: string) {
    const v = verdict(input)
    assert.equal(v.level, level)
    assert.equal(v.good, level === "matched")
    assert.doesNotMatch(v.title, FORBIDDEN)
    assert.doesNotMatch(v.detail, FORBIDDEN)
    return v
}

test("matched: two copies on separate disks, title counts and says they match", () => {
    const v = check(
        safety({
            library: side({ matched: 1200, fromPhone: 900, adopted: 34 }),
        }),
        "matched",
    )
    assert.ok(v.title.includes("1,234 photos and videos"), v.title)
    assert.match(v.title, /both copies match/i)
})

test("one file is counted in the singular", () => {
    const one = side({ matched: 1, fromPhone: 1 })
    const v = check(safety({ library: one, second: one }), "matched")
    assert.ok(v.title.includes("1 photo or video"), v.title)
})

test("problem in either copy", () => {
    check(safety({ library: side({ problems: bad }) }), "problem")
    check(safety({ second: side({ problems: bad }) }), "problem")
})

test("stopped check in either copy", () => {
    check(safety({ library: side({ stopped: true }) }), "stopped")
    check(safety({ second: side({ stopped: true }) }), "stopped")
})

test("empty library", () => {
    const none = side({ matched: 0, fromPhone: 0 })
    check(safety({ library: none, second: none }), "empty")
})

test("no second copy", () => {
    check(safety({ second: null, sameDisk: null }), "single")
})

test("second copy behind", () => {
    check(safety({ onlyHere: 3 }), "behind")
})

test("both copies on one disk", () => {
    check(safety({ sameDisk: true }), "samedisk")
})

test("cannot tell whether the disks differ", () => {
    check(safety({ sameDisk: null }), "unsure")
})

test("the standing warning", () => {
    assert.equal(typeof KEEP, "string")
    assert.ok(KEEP.includes("Do not delete"), KEEP)
    assert.ok(KEEP.includes("iPhone"), KEEP)
    assert.ok(KEEP.includes("iCloud"), KEEP)
})
