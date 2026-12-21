import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { PageBoundary } from "@/components/PageBoundary";
import { PanelApp } from "./PanelApp";

// Entry of NOVA's engine page (assistant.html). Its window is never shown, so it has no styles.
const container = document.getElementById("root");
if (!container) throw new Error("NOVA panel: #root element is missing from assistant.html");
createRoot(container).render(
  <StrictMode>
    {/* Nobody sees this page (NOVA shows in the Island): it tries again by itself. */}
    <PageBoundary page="assistant" retryAfter={30_000}>
      <PanelApp />
    </PageBoundary>
  </StrictMode>,
);
