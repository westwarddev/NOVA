import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DockWidgetSize } from "../../types";
import { mailWidget } from "./mail";

const native = vi.hoisted(() => ({ calls: [] as [string, unknown][], glance: {} as unknown }));
vi.mock("@/lib/native", () => ({
  isDesktop: () => true,
  callNative: async (command: string, args?: unknown) => {
    native.calls.push([command, args]);
    return command === "mail_widget" ? native.glance : null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));

const row = (id: string, unread: boolean) => ({ id, account: "a", from: { name: `Person ${id}`, address: "" }, to: [], subject: `Betreff ${id}`, snippet: "", date: Date.now(), unread, starred: false, answered: false, attachments: false, bulk: false });

function show(part: "Tile" | "Card", preview = false, size: DockWidgetSize = "s") {
  const Part = mailWidget[part]!;
  const closeCard = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Part widget={{ id: "w1", kind: "mail", size, zone: "end", config: {} } as never} config={{}} setConfig={() => {}} size={size} vertical={false} preview={preview} keyboard={() => {}} closeCard={closeCard} />
    </QueryClientProvider>,
  );
  return closeCard;
}

describe("the dock's Mail", () => {
  beforeEach(() => {
    native.calls = [];
    native.glance = { ready: true, unread: 120, rows: [row("1", true), row("2", false)], troubles: [] };
  });

  it("counts what is unread and names the newest one only where there is room", async () => {
    show("Tile");
    expect(await screen.findByText("99+")).toBeInTheDocument();
    expect(screen.queryByText(/Person 1/)).toBeNull();
    show("Tile", false, "l");
    expect(await screen.findByText("Person 1: Betreff 1")).toBeInTheDocument();
  });

  it("opens the mail that was clicked in NOVA", async () => {
    const closeCard = show("Card");
    fireEvent.click(await screen.findByRole("button", { name: /Betreff 2/ }));
    expect(native.calls).toContainEqual(["mail_show", { id: "2" }]);
    expect(closeCard).toHaveBeenCalled();
  });

  it("leads to the setup, and doesn't call a silent mailbox read", async () => {
    native.glance = { ready: false, unread: 0, rows: [], troubles: [] };
    show("Card");
    expect(await screen.findByRole("button", { name: /Postfach verbinden/ })).toBeInTheDocument();
    native.glance = { ready: true, unread: 0, rows: [], troubles: [{ account: "a", address: "a@b.example", text: "Nicht erreichbar.", login: false }] };
    show("Tile", false, "m");
    await waitFor(() => expect(screen.getByText("Nicht erreichbar")).toBeInTheDocument());
    expect(screen.queryByText("Alles gelesen")).toBeNull();
  });

  it("shows a sample in the gallery and asks nobody", () => {
    show("Card", true);
    fireEvent.click(screen.getByRole("button", { name: /Termin am Freitag/ }));
    expect(native.calls).toEqual([]);
  });
});
