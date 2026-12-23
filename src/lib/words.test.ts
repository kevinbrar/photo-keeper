// The app must never say or hint that photos can leave the iPhone: it cannot
// see originals that are only in iCloud (DECISIONS.md, 18). This reads the
// words themselves, so a sentence added anywhere is caught, Rollport's too.
import assert from "node:assert/strict"
import { globSync, readFileSync } from "node:fs"
import { describe, test } from "node:test"

const INVITES =
    /safe to delete|safe in two places|(can|may) (now |then |safely )?(be deleted|delete)|(before|then) (you )?delet|free up|from the iphone yet|empty recently deleted|tap the bin/i

describe("no words invite anyone to delete from the iPhone", () => {
    const files = [
        ...globSync("src/**/*.{svelte,ts}"),
        "README.md",
        "STATUS.md",
        ".github/workflows/release.yml",
    ].filter((file) => !file.endsWith(".test.ts"))

    test("there are files to read", () => assert.ok(files.length > 20))

    for (const file of files)
        test(file, () => {
            // Without line breaks: a sentence may run over two.
            const text = readFileSync(file, "utf8").replace(/\s+/g, " ")
            assert.equal(INVITES.exec(text)?.[0], undefined)
        })
})
