import "@fontsource-variable/inter";
import "./desktop-window.css";
import { QueryClientProvider } from "@tanstack/react-query";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { createRoot } from "react-dom/client";
import { PageBoundary } from "@/components/PageBoundary";
import { setWidgetHost } from "@/features/dock/widgets/runtime";
import { installArrowKeys } from "@/lib/arrowKeys";
import { callNative, isDesktop } from "@/lib/native";
import { calmQueries } from "./calm";
import { DesktopWindow } from "./DesktopWindow";

/** Entry of a desktop window (desktop.html): a transparent page behind every app that holds one
 * display's widgets. Which display it is, its window's name says. */
const container = document.getElementById("root");
if (!container) throw new Error("NOVA Desktop: #root element is missing from desktop.html");
const label = isDesktop() ? getCurrentWebviewWindow().label : "desktop";
setWidgetHost(label);
installArrowKeys();

/** Only where the line about it is are clicks taken; the rest of the desktop stays the icons'. */
function down(line: HTMLElement | null) {
  if (!line) return;
  const { left, top, width, height } = line.getBoundingClientRect();
  void callNative<void>("desktop_layer_bounds", { widgets: [{ x: left, y: top, w: width, h: height }], rings: false }).catch(() => {});
}

createRoot(container).render(
  <PageBoundary page={label} text="Die Widgets auf dem Desktop klemmen gerade." onDown={down}>
    <QueryClientProvider client={calmQueries()}>
      <DesktopWindow label={label} />
    </QueryClientProvider>
  </PageBoundary>,
);
