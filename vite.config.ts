import { svelte } from "@sveltejs/vite-plugin-svelte"
import tailwindcss from "@tailwindcss/vite"
import process from "node:process"
import { defineConfig, type Plugin } from "vite"

const host = process.env["TAURI_DEV_HOST"]

/// The import window is Rollport's and names itself in its sentences. The
/// name is changed as the window is built, not in those files, so that
/// Rollport's updates to them merge without conflict.
const ourName: Plugin = {
    name: "our-name",
    enforce: "pre",
    transform(code, id) {
        if (!/\/src\/.*\.(ts|svelte)$/.test(id)) return
        return {
            code: code.replace(/\bRollport\b/g, "Photo Keeper"),
            map: null,
        }
    },
}

// https://vite.dev/config/
export default defineConfig({
    plugins: [ourName, tailwindcss(), svelte()],
    base: "./",

    // Two pages: Rollport's import window, and the library window.
    build: { rolldownOptions: { input: ["index.html", "library.html"] } },

    // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
    //
    // 1. prevent Vite from obscuring rust errors
    clearScreen: false,
    // 2. tauri expects a fixed port, fail if that port is not available
    server: {
        port: 1420,
        strictPort: true,
        host: host ?? false,
        ...(host ? { hmr: { protocol: "ws", host, port: 1421 } } : {}),
        watch: {
            // 3. tell Vite to ignore watching `src-tauri`
            ignored: ["**/src-tauri/**"],
        },
    },
})
