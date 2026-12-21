import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { callNative } from "@/lib/native";
import { useWallpaperBackdrop } from "./wallpaper";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn() }));

const live = new Set<string>();
let made = 0;

function Picture({ name, on = true }: { name: string; on?: boolean }) {
  return <i data-testid={name} data-url={useWallpaperBackdrop(on) ?? ""} />;
}

beforeEach(() => {
  live.clear();
  made = 0;
  vi.mocked(callNative).mockImplementation((command: string) => Promise.resolve(command === "wallpaper_info" ? { fileName: "berg.jpg", modifiedMs: 1, sizeBytes: 2 } : new ArrayBuffer(8)) as never);
  vi.stubGlobal("createImageBitmap", () => Promise.resolve({ width: 960, height: 540, close() {} }));
  vi.stubGlobal(
    "OffscreenCanvas",
    class {
      getContext() {
        return { drawImage() {} };
      }
      convertToBlob() {
        return Promise.resolve(new Blob(["x"], { type: "image/jpeg" }));
      }
    },
  );
  URL.createObjectURL = () => {
    const url = `blob:${++made}`;
    live.add(url);
    return url;
  };
  URL.revokeObjectURL = (url: string) => void live.delete(url);
});

afterEach(() => vi.unstubAllGlobals());

it("keeps the wallpaper for one page when another that showed it closes, and frees what nobody shows", async () => {
  const client = new QueryClient();
  const page = (both: boolean, on = true) => (
    <QueryClientProvider client={client}>
      <Picture name="window" on={on} />
      {both && <Picture name="design" />}
    </QueryClientProvider>
  );
  const view = render(page(true));
  const url = (name: string) => view.getByTestId(name).dataset.url ?? "";
  await waitFor(() => expect(url("design")).not.toBe(""));
  expect(live).toContain(url("window"));

  view.rerender(page(false));
  expect(live).toContain(url("window"));
  // Back again: shown at once, from the same picture.
  view.rerender(page(true));
  expect(live).toContain(url("design"));

  view.rerender(page(false, false));
  expect(url("window")).toBe("");
  expect(live.size).toBe(0);
});
