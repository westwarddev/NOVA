import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNotifications } from "@/features/notifications/store";
import { callNative } from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { BarPanel } from "./BarPanel";
import { type TaskbarState, type TaskbarValues, WINDOWS_DEFAULTS } from "./taskbar";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn(), isDesktop: () => true }));
vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));

const native = vi.mocked(callNative);
let windows: TaskbarState;
let answers: Record<string, (args: Record<string, unknown>) => unknown>;

const called = (command: string) => native.mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const open = async () => {
  renderWithQuery(<BarPanel dock={<p>Das Dock</p>} />);
  await userEvent.click(screen.getByRole("radio", { name: "Windows-Taskleiste" }));
};
const more = async () => userEvent.click(await screen.findByRole("button", { name: "Mehr einstellen" }));

beforeEach(() => {
  localStorage.clear();
  useNotifications.setState({ items: [] });
  windows = { values: { ...WINDOWS_DEFAULTS, light: false }, changed: [], locked: {}, pending: [], dock: false, displays: 1, accent: "#0078d4", refused: [] };
  answers = {
    windows_taskbar_state: () => windows,
    windows_taskbar_set: ({ changes }) => {
      for (const { id, value } of changes as { id: keyof TaskbarValues; value: never }[]) {
        windows = { ...windows, values: { ...windows.values, [id]: value }, changed: [...new Set([...windows.changed, id])] };
      }
      return windows;
    },
    windows_taskbar_restore: () => (windows = { ...windows, values: { ...WINDOWS_DEFAULTS, light: false }, changed: [] }),
    windows_taskbar_restart: () => (windows = { ...windows, pending: [] }),
    dock_apps: () => [],
  };
  native.mockReset();
  native.mockImplementation((command, args) => Promise.resolve().then(() => answers[command]?.(args ?? {})) as never);
});

describe("Gestalten: Windows' own taskbar", () => {
  it("changes a setting, shows it in the picture at once and brings back the original", async () => {
    await open();
    expect(await screen.findByRole("img", { name: /mit Suchfeld/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Zurück auf Original" })).toBeNull();
    await userEvent.click(within(screen.getByRole("radiogroup", { name: "Suche" })).getByRole("radio", { name: "Symbol" }));
    expect(screen.getByRole("img", { name: /mit Suchsymbol/ })).toBeInTheDocument();
    expect(called("windows_taskbar_set")).toEqual([{ changes: [{ id: "search", value: "icon" }] }]);
    expect(await screen.findByText("Eine Einstellung ist anders als vor NOVA.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Zurück auf Original" }));
    await userEvent.click(screen.getByRole("button", { name: "Wirklich zurück" }));
    expect(await screen.findByRole("img", { name: /mit Suchfeld/ })).toBeInTheDocument();
    expect(called("windows_taskbar_restore")).toHaveLength(1);
  });

  it("puts a ready-made look on with one click", async () => {
    await open();
    const classic = await screen.findByRole("button", { name: /Klassisch links/ });
    await userEvent.click(classic);
    expect(called("windows_taskbar_set")).toEqual([{ changes: expect.arrayContaining([{ id: "align", value: "left" }, { id: "labels", value: "show" }]) }]);
    await waitFor(() => expect(classic).toHaveAttribute("aria-pressed", "true"));
    expect(screen.getByRole("button", { name: /^Standard/ })).toHaveAttribute("aria-pressed", "false");
  });

  it("switches colours as one choice", async () => {
    await open();
    await userEvent.click(await screen.findByRole("radio", { name: "Akzent" }));
    expect(called("windows_taskbar_set")).toEqual([{ changes: [{ id: "accent", value: true }] }]);
    await userEvent.click(screen.getByRole("radio", { name: "Hell" }));
    await waitFor(() => expect(called("windows_taskbar_set")[1]).toEqual({ changes: [{ id: "light", value: true }, { id: "accent", value: false }] }));
  });

  it("sends the user to Windows for what only Windows may change", async () => {
    windows = { ...windows, locked: { widgets: "windows", position: "notYet" } };
    await open();
    await more();
    expect(screen.queryByRole("switch", { name: "Widgets" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Ausschalten" }));
    expect(called("windows_taskbar_open")).toEqual([{ page: "taskbar" }]);
    expect(within(screen.getByRole("radiogroup", { name: "Position" })).getByRole("radio", { name: "Oben" })).toBeDisabled();
    expect(screen.getByText(/Microsoft schaltet es nach und nach frei/)).toBeInTheDocument();
  });

  it("says what Windows refused and shows what it really has", async () => {
    answers.windows_taskbar_set = () => ({ ...windows, refused: [{ id: "align", why: "failed", detail: "Windows hat es gleich wieder zurückgestellt." }] });
    await open();
    await userEvent.click(await screen.findByRole("radio", { name: "Links" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Ausrichtung: Windows hat es gleich wieder zurückgestellt.");
    expect(within(screen.getByRole("radiogroup", { name: "Ausrichtung" })).getByRole("radio", { name: "Mitte" })).toBeChecked();
  });

  it("restarts the bar only after asking", async () => {
    windows = { ...windows, pending: ["position"] };
    await open();
    await userEvent.click(await screen.findByRole("button", { name: "Neu starten …" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog).toHaveTextContent("Offene Ordnerfenster schließen sich");
    await userEvent.click(within(dialog).getByRole("button", { name: "Abbrechen" }));
    expect(called("windows_taskbar_restart")).toHaveLength(0);
    await userEvent.click(screen.getByRole("button", { name: "Neu starten …" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Neu starten" }));
    await waitFor(() => expect(called("windows_taskbar_restart")).toHaveLength(1));
    await waitFor(() => expect(screen.queryByText(/Die neue Position zeigt sich erst/)).toBeNull());
  });

  it("says that the dock is in its place, and leads there", async () => {
    windows = { ...windows, dock: true, locked: { autoHide: "dock", position: "dock" } };
    await open();
    expect(await screen.findByText(/sobald es aus ist/)).toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Automatisch ausblenden" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: /Viel Platz/ })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Zum Dock" }));
    expect(screen.getByText("Das Dock")).toBeInTheDocument();
  });

  it("shows NOVA's dock for a moment, and the tools' pages by name", async () => {
    await open();
    await userEvent.click(await screen.findByRole("button", { name: "So sieht es mit dem NOVA-Dock aus" }));
    expect(native.mock.calls.some(([name]) => name === "dock_preview")).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: /Windhawk/ }));
    expect(called("windows_taskbar_open")).toEqual([{ page: "windhawk" }]);
  });

  it("explains when the settings can't be read, and tries again", async () => {
    answers.windows_taskbar_state = () => Promise.reject(new Error("kaputt"));
    await open();
    const again = await screen.findByRole("button", { name: /Erneut|Nochmal/ });
    answers.windows_taskbar_state = () => windows;
    await userEvent.click(again);
    expect(await screen.findByRole("img", { name: /So sieht deine Taskleiste aus/ })).toBeInTheDocument();
  });
});
