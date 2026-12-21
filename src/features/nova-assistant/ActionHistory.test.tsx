import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as native from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { byDay, dayLabel } from "./ActionHistory";
import { AssistantHistoryCard } from "./AgentSettings";
import type { ActionEntry } from "./types";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}), emit: vi.fn(async () => {}), emitTo: vi.fn(async () => {}) }));

const entry = (id: number, patch: Partial<ActionEntry> = {}): ActionEntry => ({ id, at: Date.now() - id * 1000, tool: "search_files", title: `Schritt ${id}`, risk: "safe", status: "done", detail: "", ...patch });

describe("what NOVA has done", () => {
  let entries: ActionEntry[];
  let broken: boolean;
  const calls: string[] = [];

  beforeEach(() => {
    entries = [];
    broken = false;
    calls.length = 0;
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockImplementation(async (command: string) => {
      calls.push(command);
      if (command === "assistant_actions") {
        if (broken) throw new Error("Die Datenbank ist gesperrt.");
        return entries;
      }
      if (command === "assistant_clear_history") {
        entries = [];
        return null;
      }
      throw new Error(`unexpected ${command}`);
    });
  });

  it("goes by days, newest first", () => {
    const now = new Date(2026, 11, 16, 12);
    const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime();
    expect(byDay([entry(4, { at: at(16, 9) }), entry(3, { at: at(16, 0) }), entry(2, { at: at(15, 23) }), entry(1, { at: at(12, 8) })], now).map((d) => [d.day, d.entries.length])).toEqual([
      ["Heute", 2],
      ["Gestern", 1],
      ["Samstag, 12. Dezember", 1],
    ]);
    expect(dayLabel(new Date(2025, 11, 16).getTime(), now)).toContain("2025");
  });

  it("says what, when and how it went: a few at first, all on a click", async () => {
    entries = [entry(1, { title: "Papierkorb leeren", status: "declined", detail: "106 Elemente" }), entry(2, { status: "failed" }), ...[3, 4, 5, 6, 7].map((id) => entry(id))];
    renderWithQuery(<AssistantHistoryCard />);
    expect(await screen.findByText("Papierkorb leeren")).toBeInTheDocument();
    expect(screen.getByText("106 Elemente")).toBeInTheDocument();
    expect(screen.getByText("abgelehnt")).toBeInTheDocument();
    expect(screen.getByText("ging nicht")).toBeInTheDocument();
    expect(screen.queryByText("Schritt 7")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Alle zeigen" }));
    expect(screen.getByText("Schritt 7")).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Alles, was NOVA getan hat" })).toHaveAttribute("tabindex", "0");
    fireEvent.click(screen.getByRole("button", { name: "Weniger zeigen" }));
    expect(screen.queryByText("Schritt 7")).toBeNull();
  });

  it("is empty after deleting, and only after a yes", async () => {
    entries = [entry(1)];
    renderWithQuery(<AssistantHistoryCard />);
    await screen.findByText("Schritt 1");
    fireEvent.click(screen.getByRole("button", { name: "Löschen …" }));
    expect(calls).not.toContain("assistant_clear_history");
    fireEvent.click(await screen.findByRole("button", { name: "Verlauf löschen" }));
    expect(await screen.findByText(/Noch nichts/)).toBeInTheDocument();
    expect(calls).toContain("assistant_clear_history");
  });

  it("says when it can't be read, and tries again", async () => {
    broken = true;
    renderWithQuery(<AssistantHistoryCard />);
    expect(await screen.findByText("Die Datenbank ist gesperrt.")).toBeInTheDocument();
    broken = false;
    entries = [entry(1)];
    fireEvent.click(screen.getByRole("button", { name: "Nochmal versuchen" }));
    await waitFor(() => expect(screen.getByText("Schritt 1")).toBeInTheDocument());
  });
});
