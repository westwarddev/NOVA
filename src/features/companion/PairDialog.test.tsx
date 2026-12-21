import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { callNative } from "@/lib/native";
import { PairDialog } from "./PairDialog";

const heard = vi.hoisted(() => ({ handler: null as ((event: { payload: unknown }) => void) | null }));
vi.mock("@tauri-apps/api/core", async (original) => ({ ...(await original<typeof import("@tauri-apps/api/core")>()), isTauri: () => true }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (_name: string, handler: (event: { payload: unknown }) => void) => {
    heard.handler = handler;
    return () => undefined;
  }),
}));
vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn(async () => undefined) }));

beforeEach(() => vi.mocked(callNative).mockClear());

it("asks in NOVA's own window before a phone gets in, with No as the first answer", async () => {
  render(<PairDialog />);
  expect(screen.queryByRole("dialog")).toBeNull();
  await act(async () => heard.handler!({ payload: { deviceName: "Pixel", platform: "android" } }));
  expect(screen.getByText("„Pixel“ koppeln?")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Nicht koppeln" }).hasAttribute("data-autofocus")).toBe(true);
  expect(callNative).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Koppeln" }));
  expect(callNative).toHaveBeenCalledWith("companion_pair_decide", { approved: true });
});
