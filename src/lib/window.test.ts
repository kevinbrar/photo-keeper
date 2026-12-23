import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { describe, test } from "node:test"

const { app } = JSON.parse(
    readFileSync(
        new URL("../../src-tauri/tauri.conf.json", import.meta.url),
        "utf8",
    ),
)

describe("the import window", () => {
    // A tiling desktop (Hyprland, Sway) floats a window of one fixed size, and
    // refuses to tile it.
    test("can be any size from its smallest up", () => {
        const [main] = app.windows
        assert.notEqual(main.resizable, false)
        assert.equal(main.maxWidth, undefined)
        assert.equal(main.maxHeight, undefined)
        assert.ok(main.minWidth <= main.width)
        assert.ok(main.minHeight <= main.height)
    })
})
