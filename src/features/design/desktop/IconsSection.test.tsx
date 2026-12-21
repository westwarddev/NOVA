import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { RestoreCard } from "@/features/design/windows/RestoreCard";
import { useNotifications } from "@/features/notifications/store";
import { callNative } from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { DEFAULT_TILE, type DeskIcon, type DeskScan, useDraft } from "./icons";
import { IconsSection } from "./IconsSection";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn(), isDesktop: () => true }));
vi.mock("@tauri-apps/api/core", async (original) => ({ ...(await original<typeof import("@tauri-apps/api/core")>()), Channel: class { onmessage = () => {}; } }));

vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));

const native = vi.mocked(callNative);
const called = (command: string) => native.mock.calls.filter(([name]) => name === command).map(([, args]) => args as Record<string, unknown>);
const icon = (id: string, name: string, kind: DeskIcon["kind"] = "own"): DeskIcon => ({ id, name, kind, dressed: false, x: 36, y: 2 });

let desk: DeskScan;
let answers: Record<string, (args: Record<string, unknown>) => unknown>;

beforeEach(() => {
  useDraft.setState({ look: null, skipped: null, shared: null });
  useNotifications.setState({ items: [] });
  desk = { screen: { width: 1920, height: 1080, icon: 48, scale: 1 }, items: [icon("a", "Spotify"), icon("b", "Discord"), icon("c", "Steam", "shared"), icon("d", "Musik", "folder")], look: DEFAULT_TILE, skipped: [], auto: false, shared: false, applied: false, arrows: { state: "shown", pending: false }, folders: {} };
  answers = {
    windows_desktop_scan: () => desk,
    windows_desktop_pictures: ({ ids, look }) => (ids as string[]).map((id) => ({ id, url: `data:${look ? "tile" : "plain"}-${id}` })),
    windows_folders_pictures: ({ looks }) => (looks as unknown[]).map((_, index) => `data:folder-${index}`),
    windows_icons_apply: ({ skipped }) => {
      desk = { ...desk, applied: true, skipped: skipped as string[], items: desk.items.map((i) => ({ ...i, dressed: i.kind === "own" && !(skipped as string[]).includes(i.id) })) };
      return { dressed: 1, back: 0, left: [{ name: "Anki", reason: "wird gerade benutzt" }], asked: null };
    },
    windows_icons_restore: () => {
      desk = { ...desk, applied: false, items: desk.items.map((i) => ({ ...i, dressed: false })) };
      return { dressed: 0, back: 1, left: [], asked: null };
    },
    windows_arrows_set: ({ hidden }) => {
      desk = { ...desk, arrows: { state: hidden ? "hidden" : "shown", pending: true } };
      return "done";
    },
    windows_folders_apply: () => ({ dressed: 1, back: 0, left: [], asked: null }),
    windows_look_status: () => [],
  };
  native.mockReset();
  native.mockImplementation((command, args) => Promise.resolve().then(() => (answers[command] ? answers[command]!(args ?? {}) : null)) as never);
});

describe("Gestalten: glass icons", () => {
  it("changes nothing until Anwenden, then says how it went and gives the original back", async () => {
    renderWithQuery(<IconsSection />);
    expect(await screen.findByRole("slider", { name: "Vorher und nachher vergleichen" })).toBeInTheDocument();
    await userEvent.click(within(screen.getByRole("radiogroup", { name: "Glas der Icons" })).getByRole("radio", { name: /Graphit/ }));
    await userEvent.click(screen.getByRole("button", { name: /Welche Icons/ }));
    await userEvent.click(screen.getByRole("button", { name: "Discord" }));
    expect(screen.getByRole("button", { name: "Discord" })).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByRole("button", { name: "Steam" })).toBeDisabled();
    expect(called("windows_icons_apply")).toHaveLength(0);

    await userEvent.click(screen.getByRole("button", { name: "Auf 1 Icon anwenden" }));
    expect(await screen.findByText("1 Icon angepasst, 1 übersprungen.")).toBeInTheDocument();
    expect(screen.getByText("wird gerade benutzt", { exact: false })).toBeInTheDocument();
    expect(called("windows_icons_apply")[0]).toMatchObject({ look: { ...DEFAULT_TILE, style: "graphite" }, skipped: ["b"], shared: false });

    await userEvent.click(await screen.findByRole("button", { name: "Zurück auf Original" }));
    const dialog = screen.getByRole("dialog");
    expect(called("windows_icons_restore")).toHaveLength(0);
    await userEvent.click(within(dialog).getByRole("button", { name: "Zurück auf Original" }));
    expect(await screen.findByText("1 Icon wieder im Original.")).toBeInTheDocument();
  });

  it("says before Anwenden what a desktop in OneDrive means for other PCs", async () => {
    const { unmount } = renderWithQuery(<IconsSection />);
    await screen.findByRole("button", { name: "Auf 2 Icons anwenden" });
    expect(screen.queryByText(/OneDrive/)).toBeNull();
    unmount();
    desk = { ...desk, synced: true };
    renderWithQuery(<IconsSection />);
    const said = await screen.findByText(/Dein Desktop liegt in OneDrive/);
    expect(said.compareDocumentPosition(screen.getByRole("button", { name: "Auf 2 Icons anwenden" })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("moves the line between before and after with the keyboard", async () => {
    renderWithQuery(<IconsSection />);
    const line = await screen.findByRole("slider", { name: "Vorher und nachher vergleichen" });
    line.focus();
    await userEvent.keyboard("{Home}");
    expect(line).toHaveAttribute("aria-valuetext", "Nur nachher");
    await userEvent.keyboard("{ArrowRight}");
    expect(line).toHaveAttribute("aria-valuetext", "10 % vorher, 90 % nachher");
    await userEvent.keyboard("{End}");
    expect(line).toHaveAttribute("aria-valuetext", "Nur vorher");
  });

  it("switches the arrows and asks before it restarts Explorer", async () => {
    renderWithQuery(<IconsSection />);
    await userEvent.click(await screen.findByRole("switch", { name: "Pfeile auf Verknüpfungen ausblenden" }));
    expect(called("windows_arrows_set")).toEqual([{ hidden: true }]);
    await userEvent.click(await screen.findByRole("button", { name: "Jetzt neu starten …" }));
    expect(called("windows_explorer_restart")).toHaveLength(0);
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Neu starten" }));
    await waitFor(() => expect(called("windows_explorer_restart")).toHaveLength(1));
  });

  it("gives a folder a colour and a symbol", async () => {
    renderWithQuery(<IconsSection />);
    expect(await screen.findByRole("button", { name: "Musik" })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByRole("radio", { name: "Orange" }));
    await userEvent.click(screen.getByRole("button", { name: /^Symbol/ }));
    await userEvent.click(screen.getByRole("radio", { name: "Spiele" }));
    await userEvent.click(screen.getByRole("button", { name: "Auf den Ordner anwenden" }));
    await waitFor(() => expect(called("windows_folders_apply")).toEqual([{ ids: ["d"], look: { style: "color", color: "#ff7a3d", sign: "games" } }]));
    expect(await screen.findByText("1 Ordner angepasst.")).toBeInTheDocument();
  });

  it("says what is missing on an empty desktop, and when Windows doesn't answer", async () => {
    desk = { ...desk, items: [] };
    const { unmount } = renderWithQuery(<IconsSection />);
    expect(await screen.findByText(/keine Verknüpfungen/)).toBeInTheDocument();
    expect(screen.getByText(/gerade kein Ordner/)).toBeInTheDocument();
    unmount();
    answers.windows_desktop_scan = () => Promise.reject(new Error("NOVA findet deinen Desktop gerade nicht."));
    renderWithQuery(<IconsSection />);
    expect(await screen.findByRole("button", { name: "Nochmal versuchen" })).toBeInTheDocument();
  });
});

describe("Alles zurück auf Original", () => {
  it("is only there while something is changed, asks first and says how each part went", async () => {
    const { unmount } = renderWithQuery(<RestoreCard />);
    await waitFor(() => expect(called("windows_look_status")).toHaveLength(1));
    expect(screen.queryByText("Alles zurück auf Original")).toBeNull();
    unmount();

    answers.windows_look_status = () => [{ brick: "icons", count: 3, since: 1 }, { brick: "taskbar", count: 1, since: 2 }];
    answers.windows_look_restore_all = () => {
      answers.windows_look_status = () => [{ brick: "icons", count: 1, since: 1 }];
      return [{ brick: "taskbar", error: null }, { brick: "icons", error: "Noch mit Kachel: Anki." }, { brick: "folders", error: null }];
    };
    renderWithQuery(<RestoreCard />);
    await userEvent.click(await screen.findByRole("button", { name: "Alles zurück …" }));
    expect(called("windows_look_restore_all")).toHaveLength(0);
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Alles zurück" }));
    expect(await screen.findByText("Noch mit Kachel: Anki.", { exact: false })).toBeInTheDocument();
    expect(screen.getByText("Taskleiste:").parentElement).toHaveTextContent("wie vorher");
    // Folders were never changed: nothing to say about them.
    expect(screen.queryByText("Ordner:")).toBeNull();
    expect(screen.getByRole("button", { name: "Nochmal versuchen …" })).toBeInTheDocument();
  });
});
