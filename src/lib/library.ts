// What the library window shows, worked out from what Rust says. Kept apart
// from the page so it can be tested without a window: `pnpm test`.

export type Item = {
    /// Inside the library folder, with `/`.
    path: string
    size: number
    /// Seconds since 1970.
    taken: number
    video: boolean
}

export type Places = {
    folder: string | null
    second: string | null
    secondThere: boolean
    /// Both on one physical drive; null when that cannot be told.
    sameDisk: boolean | null
    importing: boolean
    /// "Check now" reads from the drives. Without it the computer may answer
    /// from its memory of a file, and nothing may say otherwise.
    readsDrive: boolean
    videos: Videos
}

/// Whether a video may be put on the page at all, and the address its place
/// in the library goes after; null is the address every file has.
export type Videos = { play: boolean; base: string | null }

/// A file's place in the library as part of a web address.
export function within(base: string, path: string): string {
    return base + path.split("/").map(encodeURIComponent).join("/")
}

export type Progress = {
    done: number
    total: number
    bytes: number
    totalBytes: number
    name: string
}

export type Problem = { path: string; reason: string }

export type Checked = {
    matched: number
    fromPhone: number
    adopted: number
    problems: Problem[]
    stopped: boolean
}

export type Safety = {
    library: Checked
    second: Checked | null
    onlyHere: number
    sameDisk: boolean | null
    /// As in Places. Not said is no.
    readsDrive?: boolean
}

export type Mirrored = {
    copied: number
    already: number
    bytes: number
    problems: Problem[]
    stopped: boolean
    full: boolean
}

export type Group = { key: string; label: string; year: number; items: Item[] }

const MONTHS = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
]

/// The photos by the month they were taken, in the order given (Rust sends
/// newest first). Months are this computer's, as the folder names are.
export function byMonth(items: Item[]): Group[] {
    const groups: Group[] = []
    let last: Group | undefined

    for (const item of items) {
        const when = new Date(item.taken * 1000)
        const key = `${when.getFullYear()}-${String(when.getMonth() + 1).padStart(2, "0")}`

        if (last?.key !== key) {
            last = {
                key,
                label: `${MONTHS[when.getMonth()]} ${when.getFullYear()}`,
                year: when.getFullYear(),
                items: [],
            }
            groups.push(last)
        }

        last.items.push(item)
    }

    return groups
}

/// The years that have photos, newest first, for the jump menu.
export function years(groups: Group[]): number[] {
    return [...new Set(groups.map((group) => group.year))]
}

/// The file's own name, without its folders.
export function nameOf(path: string): string {
    return path.slice(path.lastIndexOf("/") + 1)
}

export function isHeic(path: string): boolean {
    return /\.(heic|heif)$/i.test(path)
}

/// Files a webview cannot draw at all: camera RAW and TIFF. They are in the
/// library and are checked like the rest; the grid shows their name.
export function drawable(path: string): boolean {
    return !/\.(dng|cr2|cr3|nef|arw|raf|orf|rw2|tif|tiff)$/i.test(path)
}

const plural = (n: number, one: string, many: string) =>
    `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`

const files = (n: number) => plural(n, "photo or video", "photos and videos")

export type Verdict = {
    /// matched: two matching copies on two drives. unsure: two matching
    /// copies, on drives that could not be told apart. single: one matching
    /// copy. samedisk: both on one drive. behind: the second copy lacks some.
    /// problem: something did not match. stopped: the check did not finish.
    /// empty: nothing in the library.
    level:
        | "matched"
        | "unsure"
        | "single"
        | "samedisk"
        | "behind"
        | "problem"
        | "stopped"
        | "empty"
    title: string
    detail: string
    /// Everything that was checked is as it should be. It says nothing about
    /// the iPhone.
    good: boolean
}

/// Shown with every verdict. The check compares files that were copied. It
/// cannot see an original that is only in iCloud, so it can never say that
/// the iPhone may be emptied. See DECISIONS.md, 18.
export const KEEP =
    "Do not delete anything from the iPhone because of this check. It only looks at the files that were copied, and cannot see photos whose originals are only in iCloud. With iCloud Photos on, deleting a photo on the iPhone also deletes it from iCloud and your other devices."

/// What a finished check means, in the words the window shows. It says what
/// was compared and nothing more: no words here may say or hint that photos
/// can leave the iPhone.
export function verdict(safety: Safety): Verdict {
    const { library, second, onlyHere, sameDisk } = safety
    const wrong = library.problems.length + (second?.problems.length ?? 0)
    const total = library.matched + library.adopted

    if (library.stopped || second?.stopped) {
        return {
            level: "stopped",
            title: "The check was stopped",
            detail: "Nothing was changed. Run it again to finish.",
            good: false,
        }
    }

    if (wrong > 0) {
        return {
            level: "problem",
            title: `${plural(wrong, "file needs", "files need")} a look`,
            detail: "They are missing, empty, or different from when they were copied. The list is below.",
            good: false,
        }
    }

    if (total === 0) {
        return {
            level: "empty",
            title: "No photos here yet",
            detail: "Import from the iPhone first, then run the check.",
            good: false,
        }
    }

    if (!second) {
        return {
            level: "single",
            title: `${files(total)} checked, in one place`,
            detail: "Every file matches. But there is no second copy yet, or its drive is not plugged in. One drive can fail, so keep the photos where they came from as well.",
            good: false,
        }
    }

    if (onlyHere > 0) {
        return {
            level: "behind",
            title: `${files(onlyHere)} not in the second copy yet`,
            detail: "Press Update second copy, then check again.",
            good: false,
        }
    }

    if (sameDisk === true) {
        return {
            level: "samedisk",
            title: `${files(total)} checked, but both copies are on one drive`,
            detail: "Every file matches in both folders. But they are on the same physical drive: if it fails, both copies are gone. Put the second copy on another drive.",
            good: false,
        }
    }

    if (sameDisk !== false) {
        return {
            level: "unsure",
            title: `${files(total)} match, but this computer cannot tell if both copies are on one drive`,
            detail: "Every file is the same in both folders. Make sure they are on two physical drives, because one drive that fails takes everything on it.",
            good: false,
        }
    }

    return {
        level: "matched",
        title: `${files(total)} copied, both copies match`,
        detail: safety.readsDrive
            ? "Every file was read back from two different drives and is the same as when it was copied."
            : "Every file is the same as when it was copied, and the copies are on two different drives.",
        good: true,
    }
}

/// What the second copy did, in a sentence.
export function mirrored(done: Mirrored): string {
    const parts = [
        done.copied > 0
            ? `${files(done.copied)} copied`
            : "Nothing new to copy",
    ]

    if (done.full) parts.push("the second disk is full")
    if (done.stopped) parts.push("stopped before the end")
    if (done.problems.length > 0)
        parts.push(
            `${plural(done.problems.length, "file", "files")} could not be copied`,
        )

    return `${parts.join("; ")}.`
}

/// How far along, 0 to 100, by bytes: one long video is not one file's worth.
export function percent(at: Progress | null): number {
    if (!at) return 0
    if (at.totalBytes === 0) return at.total === 0 ? 100 : 0
    return Math.min(100, Math.floor((at.bytes / at.totalBytes) * 100))
}
