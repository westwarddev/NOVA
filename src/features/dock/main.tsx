import "@fontsource-variable/inter";
import "./dock-window.css";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { PageBoundary } from "@/components/PageBoundary";
import { installArrowKeys } from "@/lib/arrowKeys";
import { callNative } from "@/lib/native";
import { DockWindow } from "./DockWindow";

/** Entry of NOVA's dock window (dock.html): a transparent page that holds only the bar. */
const container = document.getElementById("root");
if (!container) throw new Error("NOVA Dock: #root element is missing from dock.html");
installArrowKeys();
const queries = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });

/** Without its page the dock is nothing, and the taskbar is hidden behind it: that comes back
 * first, then the line about it can be clicked. */
async function down(line: HTMLElement | null) {
  await callNative<void>("dock_recover", { restart: false });
  if (!line) return;
  const { left, top, width, height } = line.getBoundingClientRect();
  await callNative<void>("dock_bounds", { x: left, y: top, width, height });
}

createRoot(container).render(
  <StrictMode>
    <PageBoundary
      page="dock"
      at="bottom"
      text="Das Dock klemmt gerade. Deine Taskleiste ist solange wieder da."
      onDown={(line) => void down(line).catch(() => {})}
      onRetry={() => void callNative<void>("dock_recover", { restart: true }).catch(() => window.location.reload())}
    >
      <QueryClientProvider client={queries}>
        <DockWindow />
      </QueryClientProvider>
    </PageBoundary>
  </StrictMode>,
);
