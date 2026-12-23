// Small pictures for the grid, made in the window from the files in the
// library and kept in the webview's own storage so each is made once. Only
// reads: nothing here writes to the library folder.
import { convertFileSrc, invoke } from "@tauri-apps/api/core"
import {
    drawable,
    isHeic,
    within,
    type Item,
    type Places,
    type Videos,
} from "./library"

/// The longest side of a small picture, in pixels.
const SIDE = 360

/// How many are made at once. Decoding a HEIC is slow; more than a few and
/// the window stops answering.
const AT_ONCE = 3

let folder: string | null = null
let videos: Videos = { play: false, base: null }

/// The folder the items are in, and how its videos are shown. Asked of Rust
/// once per load of the grid.
export async function useFolder(): Promise<Places> {
    const places = await invoke<Places>("library_places")
    folder = places.folder
    videos = places.videos
    return places
}

/// Whether the page may try to show this file. On Linux a video can end the
/// page where a part of the system is missing, so it is not even tried then.
export function showable(item: Item): boolean {
    return drawable(item.path) && (!item.video || videos.play)
}

/// The address the webview loads a library file from.
export function address(item: Item): string {
    if (item.video && videos.base) return within(videos.base, item.path)

    const separator = folder?.includes("\\") ? "\\" : "/"
    const path = [folder ?? "", ...item.path.split("/")].join(separator)
    return convertFileSrc(path)
}

// With the folder: two libraries can hold different photos of one name.
const keyOf = (item: Item) =>
    `${folder}|${item.path}|${item.size}|${item.taken}`

let store: Promise<IDBDatabase | null> | null = null

function open(): Promise<IDBDatabase | null> {
    store ??= new Promise((resolve) => {
        const asked = indexedDB.open("photo-keeper-thumbs", 1)
        asked.onupgradeneeded = () => asked.result.createObjectStore("thumbs")
        asked.onsuccess = () => resolve(asked.result)
        // Without storage every picture is made again each time; it still works.
        asked.onerror = () => resolve(null)
    })
    return store
}

async function kept(key: string): Promise<Blob | null> {
    const db = await open()
    if (!db) return null

    return new Promise((resolve) => {
        const asked = db.transaction("thumbs").objectStore("thumbs").get(key)
        asked.onsuccess = () => resolve((asked.result as Blob) ?? null)
        asked.onerror = () => resolve(null)
    })
}

async function keep(key: string, blob: Blob) {
    const db = await open()
    db?.transaction("thumbs", "readwrite").objectStore("thumbs").put(blob, key)
}

function shrink(
    source: CanvasImageSource,
    width: number,
    height: number,
): Promise<Blob | null> {
    const scale = Math.min(1, SIDE / Math.max(width, height))
    const canvas = document.createElement("canvas")
    canvas.width = Math.max(1, Math.round(width * scale))
    canvas.height = Math.max(1, Math.round(height * scale))
    canvas
        .getContext("2d")
        ?.drawImage(source, 0, 0, canvas.width, canvas.height)

    return new Promise((resolve) => canvas.toBlob(resolve, "image/jpeg", 0.8))
}

function picture(url: string): Promise<HTMLImageElement> {
    return new Promise((resolve, reject) => {
        const image = new Image()
        image.crossOrigin = "anonymous"
        image.onload = () => resolve(image)
        image.onerror = () => reject(new Error("cannot draw the picture"))
        image.src = url
    })
}

/// A video's first picture. `video` is let go of by whoever made it, also
/// when it cannot be played.
function frame(
    video: HTMLVideoElement,
    url: string,
): Promise<HTMLVideoElement> {
    return new Promise((resolve, reject) => {
        video.crossOrigin = "anonymous"
        video.muted = true
        video.preload = "metadata"
        video.onloadeddata = () => resolve(video)
        video.onerror = () => reject(new Error("cannot play the video"))
        setTimeout(() => reject(new Error("the video took too long")), 15000)
        video.src = `${url}#t=0.1`
    })
}

/// Wait until the picture can be drawn. WebKitGTK says it has one a moment
/// before a canvas gets anything but black. A video that does begin black
/// is taken as it is after three seconds, and not kept.
async function drawn(video: HTMLVideoElement): Promise<boolean> {
    const canvas = document.createElement("canvas")
    canvas.width = canvas.height = 16
    const small = canvas.getContext("2d", { willReadFrequently: true })
    if (!small) return false

    for (let tries = 0; tries < 60; tries++) {
        small.drawImage(video, 0, 0, 16, 16)
        const { data } = small.getImageData(0, 0, 16, 16)
        if (data.some((value, at) => at % 4 !== 3 && value > 8)) return true
        await new Promise((go) => setTimeout(go, 50))
    }
    return false
}

/// A HEIC as a JPEG the webview can draw. Safari on a Mac draws HEIC itself;
/// the webviews on Windows and Linux do not. The `csp` build is the one that
/// works under the rules the app sets for its pages; the plain one does not.
export async function heic(url: string): Promise<Blob> {
    const { heicTo } = await import("heic-to/csp")
    const blob = await (await fetch(url)).blob()
    return heicTo({ blob, type: "image/jpeg", quality: 0.9 })
}

/// `sure` is false for a picture that may be better another time.
type Made = { blob: Blob; sure: boolean }

async function still(image: HTMLImageElement): Promise<Made | null> {
    const blob = await shrink(image, image.naturalWidth, image.naturalHeight)
    return blob && { blob, sure: true }
}

async function make(item: Item): Promise<Made | null> {
    const url = address(item)

    if (item.video) {
        const video = document.createElement("video")
        // On the page, though nobody can see it: WebKitGTK draws a canvas only
        // black from a video that is not.
        video.style.cssText =
            "position:fixed;left:0;bottom:0;width:32px;opacity:0.01;pointer-events:none"
        document.body.append(video)
        try {
            await frame(video, url)
            const sure = await drawn(video)
            const blob = await shrink(
                video,
                video.videoWidth,
                video.videoHeight,
            )
            return blob && { blob, sure }
        } finally {
            video.removeAttribute("src")
            video.load()
            video.remove()
        }
    }

    try {
        const image = await picture(url)
        return await still(image)
    } catch (e) {
        if (!isHeic(item.path)) throw e
    }

    const local = URL.createObjectURL(await heic(url))
    try {
        const image = await picture(local)
        return await still(image)
    } finally {
        URL.revokeObjectURL(local)
    }
}

let running = 0
const waiting: (() => void)[] = []

async function turn<T>(job: () => Promise<T>): Promise<T> {
    if (running >= AT_ONCE) await new Promise<void>((go) => waiting.push(go))
    running++
    try {
        return await job()
    } finally {
        running--
        // The latest asked for is what is on the screen now: after a jump to
        // another year it must not wait for everything scrolled past.
        waiting.pop()?.()
    }
}

/// The small picture of an item, as an address an <img> can show, or null
/// for a file the webview cannot draw: the grid shows its name instead.
export async function thumb(item: Item): Promise<string | null> {
    if (!showable(item)) return null

    // The look in storage waits its turn too: it is as slow as a picture when
    // thousands are asked for at once.
    return turn(async () => {
        const key = keyOf(item)
        const had = await kept(key)
        if (had) return URL.createObjectURL(had)

        const made = await make(item)
        if (!made) return null
        if (made.sure) void keep(key, made.blob)
        return URL.createObjectURL(made.blob)
    }).catch(() => null)
}
