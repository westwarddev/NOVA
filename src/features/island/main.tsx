import "@fontsource-variable/inter";
import "./island-window.css";
import "./island.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { PageBoundary } from "@/components/PageBoundary";
import { islandDown } from "./down";
import { IslandApp } from "./IslandApp";

/** Entry of the Nova Island window (island.html). No Tailwind, no motion library: CSS does the morphing. */
const container = document.getElementById("root");
if (!container) throw new Error("Nova Island: #root element is missing from island.html");
const root = createRoot(container);
const demo = import.meta.env.DEV ? new URLSearchParams(window.location.search).get("demo") : null;
if (import.meta.env.DEV && demo) {
  // Development only: NOVA's states without the desktop app (see demo.tsx). Never in a build.
  const theme = new URLSearchParams(window.location.search).get("theme");
  void import("./demo").then(({ IslandDemo }) =>
    root.render(
      <StrictMode>
        <IslandDemo state={demo as Parameters<typeof IslandDemo>[0]["state"]} theme={theme === "glass" || theme === "white" ? theme : "black"} />
      </StrictMode>,
    ),
  );
} else {
  root.render(
    <StrictMode>
      {/* Tries again by itself too: a fullscreen app may cover the line. */}
      <PageBoundary page="island" text="Die Island klemmt gerade." retryAfter={30_000} onDown={(line) => void islandDown(line).catch((error: unknown) => console.error("Nova Island:", error))}>
        <IslandApp />
      </PageBoundary>
    </StrictMode>,
  );
}
