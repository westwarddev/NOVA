import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DESIGN_PRESETS } from "@/design/design";
import { useNotifications } from "@/features/notifications/store";
import { callNative } from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import cases from "./frames-colors.json";
import { type FramesLook, type FramesState, wearOf } from "./frames";
import { WindowsOf } from "./WindowsOf";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn(), isDesktop: () => true }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));

const native = vi.mocked(callNative);
const DESIGN = DESIGN_PRESETS.find((preset) => preset.id === "nova2")!.design;
const LOOK: FramesLook = { on: false, border: "accent", borderColor: "#8fb6ff", others: "windows", corners: "windows", titleBar: "windows", titleColor: "#1d2433", except: [] };
let windows: FramesState;
let answers: Record<string, (args: Record<string, unknown>) => unknown>;

const called = (command: string) => native.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const saved = () => called("windows_frames_set").map((args) => (args as { look: FramesLook }).look);
const open = async () => {
  renderWithQuery(<WindowsOf design={DESIGN} nova={<p>NOVAs Fenster</p>} />);
  await userEvent.click(screen.getByRole("radio", { name: "Alle Programme" }));
  return screen.findByRole("switch", { name: "Look für alle Programme" });
};
const choice = (group: string, name: string | RegExp) => within(screen.getByRole("radiogroup", { name: group })).getByRole("radio", { name });

beforeEach(() => {
  localStorage.clear();
  useNotifications.setState({ items: [] });
  windows = {
    look: LOOK,
    wearing: 0,
    programs: [
      { id: "discord", name: "Discord", icon: null },
      { id: "winword", name: "Word", icon: null },
    ],
    windhawk: { installed: false, version: null, dots: null, rivals: [] },
    build: "26200.9974",
  };
  answers = {
    windows_frames_state: () => windows,
    windows_frames_set: ({ look }) => (windows = { ...windows, look: look as FramesLook, wearing: (look as FramesLook).on ? 3 : 0 }),
    windows_frames_restore: () => (windows = { ...windows, look: LOOK, wearing: 0 }),
    windows_frames_open: () => null,
  };
  native.mockReset();
  native.mockImplementation((command, args) => {
    const answer = answers[command];
    return answer ? Promise.resolve().then(() => answer((args ?? {}) as Record<string, unknown>)) : Promise.reject(new Error(`not answered: ${command}`));
  });
});

describe("the colours windows get", () => {
  it.each(cases.map((given) => [`${given.look.border}/${given.look.others}/${given.look.corners}/${given.look.titleBar}`, given] as const))("shows in the preview what Rust puts on: %s", (_, given) => {
    const look = { ...LOOK, ...given.look } as FramesLook;
    expect(wearOf(look, given.accent, true)).toEqual(given.front);
    expect(wearOf(look, given.accent, false)).toEqual(given.behind);
  });
});

describe("Gestalten → Fenster → Alle Programme", () => {
  it("opens on NOVA's window and finds the other choice again", async () => {
    const { unmount } = renderWithQuery(<WindowsOf design={DESIGN} nova={<p>NOVAs Fenster</p>} />);
    expect(screen.getByText("NOVAs Fenster")).toBeInTheDocument();
    expect(native).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("radio", { name: "Alle Programme" }));
    expect(screen.queryByText("NOVAs Fenster")).toBeNull();
    unmount();
    renderWithQuery(<WindowsOf design={DESIGN} nova={<p>NOVAs Fenster</p>} />);
    expect(await screen.findByRole("switch", { name: "Look für alle Programme" })).not.toBeChecked();
  });

  it("shows a choice in the preview and touches windows only once it is on", async () => {
    const power = await open();
    expect(screen.getByText("Noch aus: Du siehst nur die Vorschau.")).toBeInTheDocument();
    await userEvent.click(choice("Ecken", /^Eckig/));
    expect(screen.getByRole("group", { name: "Vorschau: Rahmen im Akzent, eckige Ecken, Titelleiste wie Windows" })).toBeInTheDocument();
    await waitFor(() => expect(saved()).toEqual([{ ...LOOK, corners: "square" }]));
    expect(saved()[0]!.on).toBe(false);
    await userEvent.click(power);
    expect(await screen.findByText("3 Fenster tragen ihn. Aus stellt sofort alles zurück.")).toBeInTheDocument();
    expect(saved().at(-1)).toEqual({ ...LOOK, corners: "square", on: true });
  });

  it("says where to look when no window wears it yet", async () => {
    answers.windows_frames_set = ({ look }) => (windows = { ...windows, look: look as FramesLook, wearing: 0 });
    await userEvent.click(await open());
    expect(await screen.findByText("Geh in ein anderes Programm, dann siehst du ihn.")).toBeInTheDocument();
    await userEvent.click(choice("Rahmen vorn", "Wie Windows"));
    expect(await screen.findByText("Gerade steht alles auf „Wie Windows“.")).toBeInTheDocument();
  });

  it("brings the other sample window to the front, with the front's frame", async () => {
    await open();
    const [notes, browser] = [screen.getByRole("button", { name: "Notizen nach vorn holen" }), screen.getByRole("button", { name: "Browser nach vorn holen" })];
    expect(notes.style.getPropertyValue("--aw-border")).not.toBe("");
    expect(browser.style.getPropertyValue("--aw-border")).toBe("");
    await userEvent.click(browser);
    expect(browser).toHaveAttribute("aria-pressed", "true");
    expect(browser.style.getPropertyValue("--aw-border")).not.toBe("");
    expect(notes.style.getPropertyValue("--aw-border")).toBe("");
  });

  it("saves the last of many colours, not every one on the way", async () => {
    await open();
    await userEvent.click(choice("Titelleiste", "Eigene"));
    await waitFor(() => expect(saved()).toHaveLength(1));
    const field = screen.getByLabelText("Farbe der Titelleiste: eigene Farbe");
    for (const value of ["#101010", "#202020", "#303030"]) fireEvent.change(field, { target: { value } });
    await waitFor(() => expect(saved()).toHaveLength(2));
    expect(saved()[1]).toMatchObject({ titleBar: "own", titleColor: "#303030" });
  });

  it("keeps the last colour when the page is left right away", async () => {
    const { unmount } = renderWithQuery(<WindowsOf design={DESIGN} nova={null} />);
    await userEvent.click(screen.getByRole("radio", { name: "Alle Programme" }));
    await screen.findByRole("switch", { name: "Look für alle Programme" });
    await userEvent.click(choice("Rahmen vorn", "Eigene"));
    await waitFor(() => expect(saved()).toHaveLength(1));
    await userEvent.click(screen.getByRole("radio", { name: "Limette" }));
    unmount();
    await waitFor(() => expect(saved().at(-1)).toMatchObject({ border: "own", borderColor: "#9cf06a" }));
  });

  it("leaves programs out and takes them back in", async () => {
    await open();
    await userEvent.click(screen.getByRole("button", { name: "Programm ausnehmen" }));
    const list = await screen.findByRole("group", { name: "Offene Programme" });
    await userEvent.click(within(list).getByRole("button", { name: "Word ausnehmen" }));
    await waitFor(() => expect(saved().at(-1)!.except).toEqual(["winword"]));
    expect(within(list).queryByRole("button", { name: "Word ausnehmen" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Word nicht mehr ausnehmen" }));
    await waitFor(() => expect(saved().at(-1)!.except).toEqual([]));
  });

  it("says when nothing else is open", async () => {
    windows = { ...windows, programs: [] };
    await open();
    await userEvent.click(screen.getByRole("button", { name: "Programm ausnehmen" }));
    expect(await screen.findByText(/Gerade ist kein anderes Programm offen/)).toBeInTheDocument();
  });

  it("goes back to the original on the second click", async () => {
    windows = { ...windows, look: { ...LOOK, on: true, titleBar: "dark" }, wearing: 4 };
    const power = await open();
    await userEvent.click(screen.getByRole("button", { name: "Zurück auf Original" }));
    expect(called("windows_frames_restore")).toHaveLength(0);
    await userEvent.click(screen.getByRole("button", { name: "Wirklich zurück" }));
    await waitFor(() => expect(power).not.toBeChecked());
    expect(called("windows_frames_restore")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /Zurück auf Original/ })).toBeNull();
  });

  it("shows what Windows really has after a change failed", async () => {
    answers.windows_frames_set = () => Promise.reject(new Error("Windows hat dafür zu lange gebraucht."));
    const power = await open();
    await userEvent.click(power);
    await waitFor(() => expect(useNotifications.getState().items).toHaveLength(1));
    await waitFor(() => expect(power).not.toBeChecked());
  });

  it("is honest about the Mac dots and opens their page by name", async () => {
    await open();
    const card = screen.getByRole("region", { name: "Mac-Punkte in allen Programmen" });
    expect(card).toHaveTextContent("nicht von NOVA");
    expect(card).toHaveTextContent("Nach einem Windows-Update kann der Mod ausfallen");
    expect(card).toHaveTextContent("Getestet hat er ihn mit Windows 26200.9457. Du hast 26200.9974.");
    expect(card).toHaveTextContent("Windhawk ist noch nicht auf deinem PC.");
    await userEvent.click(within(card).getByRole("button", { name: /Mod ansehen/ }));
    await userEvent.click(within(card).getByRole("button", { name: /Windhawk ansehen/ }));
    expect(called("windows_frames_open")).toEqual([{ page: "dots" }, { page: "windhawk" }]);
    await userEvent.click(within(card).getByRole("button", { name: "So richtest du es ein" }));
    expect(within(card).getAllByRole("listitem").some((step) => step.textContent?.includes("dwm.exe"))).toBe(true);
  });

  it("knows Windhawk when it is there, and who does the same as NOVA", async () => {
    windows = { ...windows, look: { ...LOOK, on: true }, windhawk: { installed: true, version: "1.7.3", dots: null, rivals: ["Translucent Windows"] } };
    await open();
    expect(screen.getByText("Windhawk 1.7.3 hast du schon, der Mod fehlt noch.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Windhawk ansehen/ })).toBeNull();
    expect(screen.getByRole("alert")).toHaveTextContent("Translucent Windows");
  });

  it("explains when the windows can't be read, and tries again", async () => {
    answers.windows_frames_state = () => Promise.reject(new Error("kaputt"));
    renderWithQuery(<WindowsOf design={DESIGN} nova={null} />);
    await userEvent.click(screen.getByRole("radio", { name: "Alle Programme" }));
    const again = await screen.findByRole("button", { name: "Nochmal versuchen" });
    answers.windows_frames_state = () => windows;
    await userEvent.click(again);
    expect(await screen.findByRole("switch", { name: "Look für alle Programme" })).toBeInTheDocument();
  });
});
