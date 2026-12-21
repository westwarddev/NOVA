import "./pulse.css";
import { listen } from "@tauri-apps/api/event";
import { isDesktop } from "@/lib/native";
import { DEFAULT_COLORS, loadColors } from "./colors";
import type { PulseFrame } from "./motion";
import { createPulse } from "./stage";

/** What the desktop app sends: the sound about sixty times a second, and when to leave. */
const EVENT_FRAME = "pulse:frame";
const EVENT_BYE = "pulse:bye";

/** Entry of the pulse overlay (pulse.html). No React, no Tailwind: one canvas and its loop. */
const canvas = document.getElementById("pulse");
if (!(canvas instanceof HTMLCanvasElement)) throw new Error("NOVA pulse: the canvas is missing from pulse.html");

const pulse = createPulse(canvas, DEFAULT_COLORS, { calm: window.matchMedia("(prefers-reduced-motion: reduce)").matches });
void loadColors().then(pulse.recolor);

if (isDesktop()) {
  void listen<PulseFrame>(EVENT_FRAME, ({ payload }) => pulse.frame(payload));
  void listen(EVENT_BYE, () => pulse.bye());
} else if (import.meta.env.DEV && new URLSearchParams(window.location.search).has("demo")) {
  // Browser preview only (vite dev, pulse.html?demo): made-up sound to check the look.
  void import("./demo").then(({ runDemo }) => runDemo(pulse));
}
