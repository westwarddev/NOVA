#!/usr/bin/env node
// Builds NOVA Stream's page (tools/stream-page) into one HTML file that NOVA serves itself
// (src-tauri/assets/stream-page.html, included by src-tauri/src/stream.rs). Runs before
// `tauri dev` and `tauri build`; the built file is committed, so a Rust check works without it.

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { rolldown } from "rolldown";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const source = join(root, "tools", "stream-page");
const target = join(root, "src-tauri", "assets", "stream-page.html");

const bundle = await rolldown({ input: join(source, "main.ts"), platform: "browser", logLevel: "warn" });
const { output } = await bundle.generate({ format: "iife", minify: true });
await bundle.close();
const code = output[0].code.replace(/<\/script/gi, "<\/script");
const page = readFileSync(join(source, "page.html"), "utf8").replace("<!--SCRIPT-->", () => `<script>${code}</script>`);
writeFileSync(target, page);
console.log(`✔ NOVA Stream page → src-tauri/assets/stream-page.html (${(page.length / 1024).toFixed(0)} KB)`);
