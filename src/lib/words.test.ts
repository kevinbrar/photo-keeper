// The app must never say or hint that photos can leave the iPhone: it cannot
// see originals that are only in iCloud (DECISIONS.md, 18). This reads the
// words themselves, in the window and in Rust, so a sentence added anywhere is
// caught, Rollport's too.
import assert from "node:assert/strict"
import { globSync, readFileSync } from "node:fs"
import { describe, test } from "node:test"

/// Wrong wherever it stands.
const ALWAYS =
    /safe to delete|safe in two places|free up|from the iphone yet|empty recently deleted|tap the bin/i

/// Losing photos, and where they would be lost from. Together in a sentence
/// they are an invitation, unless it says not to.
const LOSE =
    /\b(delet|remov|eras|wip(e|ing)|empt(y|ied)|clear|trash|throw|discard|get rid|clean|make (room|space)|(more|gain|reclaim|recover|save) (room|space|storage)|no longer need|(can|may|could) go\b)/i
const PHONE = /\b(i?phone|device|camera roll|photos app|originals?|them|it)\b/i
const NOT = /\b(not|never|nothing|cannot|no photo|without)\b|n[\u2019']t\b/i

/// The one fact about deleting that is a warning by itself.
const WARNS = /delet\w+ it from iCloud/i

function invites(sentence: string): boolean {
    return (
        ALWAYS.test(sentence) ||
        (LOSE.test(sentence) &&
            PHONE.test(sentence) &&
            !NOT.test(sentence) &&
            !WARNS.test(sentence))
    )
}

const sentences = (text: string) =>
    text.replace(/\s+/g, " ").split(/(?<=[.!?:])\s|\\n|\s\|\s/)

const uncommented = (code: string) =>
    code
        .replace(/\/\*[\s\S]*?\*\//g, " ")
        .replace(/<!--[\s\S]*?-->/g, " ")
        .replace(/(^|\s)\/\/.*$/gm, "$1")

/// What is in quotes: in code nothing else can be read by anyone.
const quoted = (code: string) =>
    [
        ...uncommented(code)
            .replace(/\\\n\s*/g, "")
            .matchAll(/"((?:[^"\\]|\\.)*)"|`((?:[^`\\]|\\.)*)`/g),
    ].map((found) => found[1] ?? found[2] ?? "")

/// A path, a class list or a column name is no sentence.
const spoken = (text: string) => /[a-z]+ [a-z]+/i.test(text)

function words(file: string): string[] {
    const text = readFileSync(file, "utf8")
    if (file.endsWith(".rs"))
        // The tests come last in each file.
        return quoted(text.split(/#\[cfg\(test\)\]\s*mod /)[0] ?? "").filter(
            spoken,
        )
    if (file.endsWith(".ts")) return quoted(text).filter(spoken)
    if (file.endsWith(".svelte")) {
        const script = /<script[\s\S]*?<\/script>/g
        const markup = text
            .replace(script, " ")
            .replace(/<style[\s\S]*?<\/style>/g, " ")
        return [
            ...(text.match(script) ?? []).flatMap(quoted).filter(spoken),
            ...quoted(markup).filter(spoken),
            uncommented(markup).replace(/<[^>]*>/g, " "),
        ]
    }
    return [text]
}

describe("no words invite anyone to delete from the iPhone", () => {
    for (const bad of [
        "Delete them from your iPhone to make room",
        "Your iPhone can be emptied now",
        "You can delete the photos on your iPhone.",
        "Now remove the originals.",
        "Clear your phone",
        "It is safe to delete.",
        "Free up 4 GB to import.",
        "Get rid of the ones on the device",
        "Those on the iPhone can go",
        "Erase the camera roll",
    ])
        test(`catches: ${bad}`, () => assert.ok(invites(bad)))

    for (const good of [
        "Do not delete anything from the iPhone because of this check.",
        "Nothing was deleted from the iPhone.",
        "Your folder\u2019s drive needs 4 GB more to import.",
    ])
        test(`allows: ${good}`, () => assert.ok(!invites(good)))

    const files = [
        ...globSync("src/**/*.{svelte,ts}"),
        ...globSync("src-tauri/src/*.rs"),
        "README.md",
        "STATUS.md",
        ".github/workflows/release.yml",
    ].filter(
        (file) => !file.endsWith(".test.ts") && !file.endsWith("flow.sent.ts"),
    )

    test("there are words to read, also in Rust", () => {
        assert.ok(files.length > 30)
        assert.ok(words("src-tauri/src/phone.rs").includes("the disk is full"))
        assert.ok(
            words("src/lib/library.ts").some((said) =>
                said.startsWith("Do not delete anything"),
            ),
        )
    })

    for (const file of files)
        test(file, () => {
            const found = words(file).flatMap(sentences).filter(invites)
            assert.deepEqual(found, [])
        })
})
