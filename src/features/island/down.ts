import { islandReady, islandResize, islandShown } from "./api";

/** The window's transparent edge around the pill (`PAD` in src-tauri/src/island.rs). */
const PAD = 10;

/**
 * The island's page failed twice and shows one line instead (PageBoundary.tsx). It takes the
 * pill's place: where the user has the island, and big enough for Rust to let the click on
 * "Neu laden" through.
 */
export async function islandDown(line: HTMLElement | null): Promise<void> {
  if (!line) return;
  // Also tells Rust that there is something to show, if the page failed before it could.
  const { prefs } = await islandReady();
  Object.assign(line.style, { top: `${PAD}px` });
  if (prefs.anchor === "left") Object.assign(line.style, { left: `${PAD}px`, translate: "none" });
  if (prefs.anchor === "right") Object.assign(line.style, { left: "auto", right: `${PAD}px`, translate: "none" });
  const { width, height } = line.getBoundingClientRect();
  // Rust counts in the island's own size setting; the line doesn't grow with it.
  const scale = prefs.look.scale / 100;
  await islandResize(width / scale, height / scale);
  // Switched off, this page is only there because NOVA was called: that mustn't look like nothing.
  if (!prefs.enabled) await islandShown(true);
}
