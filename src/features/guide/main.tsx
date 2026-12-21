import "@fontsource-variable/inter";
import "./guide.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { PageBoundary } from "@/components/PageBoundary";
import { GuideApp } from "./GuideApp";

/** Entry of NOVA's guide overlay (guide.html). No Tailwind: plain CSS keeps the layer light. */
const container = document.getElementById("root");
if (!container) throw new Error("NOVA guide: #root element is missing from guide.html");
createRoot(container).render(
  <StrictMode>
    {/* Clicks pass through it: nothing to press, so it tries again by itself. */}
    <PageBoundary page="guide" retryAfter={10_000}>
      <GuideApp />
    </PageBoundary>
  </StrictMode>,
);
