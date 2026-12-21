import { listen } from "@tauri-apps/api/event";

/** Mirrors `ScanStatus` in src-tauri/src/scan.rs. */
export interface ScanStatus {
  state: "idle" | "running" | "clean" | "threats" | "failed" | "cancelled";
  kind: "quick" | "full" | null;
  startedAt: number;
  finishedAt: number;
  threats: string[];
  message: string | null;
}

/** Calls `onFinished` whenever a virus scan is over; returns the unsubscribe function. */
export function watchScan(onFinished: (status: ScanStatus) => void): () => void {
  const stop = listen<ScanStatus>("scan://status", ({ payload }) => {
    if (payload.state !== "running") onFinished(payload);
  });
  return () => void stop.then((unlisten) => unlisten()).catch(() => {});
}
