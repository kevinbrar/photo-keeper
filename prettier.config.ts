import type { Config } from "prettier"

const config: Config = {
    semi: false,
    tabWidth: 4,
    // prettier-plugin-tailwindcss must stay last.
    plugins: ["prettier-plugin-svelte", "prettier-plugin-tailwindcss"],
    tailwindStylesheet: "./src/app.css",
    overrides: [
        { files: "*.svelte", options: { parser: "svelte" } },
        // YAML at 2 spaces, as GitHub's own workflow examples are written.
        { files: ["*.yml", "*.yaml"], options: { tabWidth: 2 } },
    ],
}

export default config
