import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { accentOf, cornersOf, DESIGN_PRESETS, type NovaDesign } from "@/design/design";
import type { DockWidget } from "@/features/dock/types";
import { DEFAULT_ISLAND_PREFS } from "@/features/island/types";
import { callNative } from "@/lib/native";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { AskDesign, type DesignAnswer } from "./AskDesign";

vi.mock("@/lib/native", async (original) => ({ ...(await original<typeof import("@/lib/native")>()), callNative: vi.fn(), isDesktop: () => true }));

vi.mock("@tauri-apps/api/event", () => ({ listen: () => Promise.resolve(() => {}) }));

const native = vi.mocked(callNative);
let answer: () => Promise<DesignAnswer>;
let provider: string | null = "anthropic";
let waiting: string | null = null;
let peeked: (string | undefined)[] = [];
let now: { design: NovaDesign; widgets: readonly DockWidget[] };

function Studio() {
  const [design, setDesign] = useState(DESIGN_PRESETS[0]!.design);
  const [widgets, setWidgets] = useState<readonly DockWidget[]>([]);
  now = { design, widgets };
  return <AskDesign ready design={design} widgets={widgets} islandBase={DEFAULT_ISLAND_PREFS} wallpaper={null} apps={[]} onApply={setDesign} onWidgets={setWidgets} onPeek={(look, name) => peeked.push(look ? name : undefined)} />;
}

const say = async (text: string) => userEvent.type(await screen.findByRole("textbox", { name: "Was soll sich ändern?" }), `${text}{Enter}`);

beforeEach(() => {
  provider = "anthropic";
  peeked = [];
  waiting = null;
  native.mockReset();
  native.mockImplementation((command) => (command === "design_ask" ? answer() : command === "design_wish_take" ? Promise.resolve(waiting) : Promise.resolve({ activeProvider: provider })) as never);
});

describe("Gestalten: telling NOVA what to change", () => {
  it("puts a clear wish on at once and takes it back", async () => {
    answer = () => Promise.resolve({ say: "Jetzt ist alles runder.", options: [{ name: "Runder", change: { corners: 140, dockWidgets: { add: ["timer"] } } }] });
    renderWithQuery(<Studio />);
    const before = cornersOf(now.design);
    await say("runder bitte");
    expect(await screen.findByText("Jetzt ist alles runder.")).toBeInTheDocument();
    expect(cornersOf(now.design)).toBe(140);
    expect(now.widgets.map((w) => w.kind)).toEqual(["timer"]);
    await userEvent.click(screen.getByRole("button", { name: "Zurücknehmen" }));
    expect(cornersOf(now.design)).toBe(before);
    expect(now.widgets).toEqual([]);
    expect(screen.queryByRole("button", { name: "Zurücknehmen" })).not.toBeInTheDocument();
  });

  it("offers looks for a mood: shown while pointed at, put on with a click, each from the same start", async () => {
    answer = () => Promise.resolve({ say: "Drei Richtungen.", options: [{ name: "Kamin", change: { accent: "#ffaa66", corners: 130 } }, { name: "Kerze", change: { accent: "#ffcc88" } }] });
    renderWithQuery(<Studio />);
    const before = now.design;
    await say("gemütlich");
    const looks = within(await screen.findByRole("list", { name: "Vorschläge" }));
    expect(now.design).toBe(before);
    await userEvent.hover(looks.getByRole("button", { name: "Vorschlag Kamin übernehmen" }));
    expect(peeked.at(-1)).toBe("Kamin");
    await userEvent.click(looks.getByRole("button", { name: "Vorschlag Kamin übernehmen" }));
    expect([accentOf(now.design), cornersOf(now.design)]).toEqual(["#ffaa66", 130]);
    await userEvent.click(looks.getByRole("button", { name: "Vorschlag Kerze übernehmen" }));
    expect([accentOf(now.design), cornersOf(now.design)]).toEqual(["#ffcc88", cornersOf(before)]);
    expect(looks.getByRole("button", { name: "Vorschlag Kerze, aktiv" })).toHaveAttribute("aria-pressed", "true");
    // The next wish knows what was said and chosen.
    await say("etwas dunkler");
    expect(native.mock.lastCall?.[1]).toMatchObject({ wish: "etwas dunkler", past: [{ wish: "gemütlich", answer: "Drei Richtungen. (gewählt: Kerze)" }] });
  });

  it("says what went wrong and tries again", async () => {
    answer = () => Promise.reject(new Error("Keine Verbindung zur KI. Bist du online?"));
    renderWithQuery(<Studio />);
    await say("blau");
    expect(await screen.findByText("Keine Verbindung zur KI. Bist du online?")).toBeInTheDocument();
    answer = () => Promise.resolve({ say: "Blau.", options: [{ name: "Blau", change: { accent: "#3366ff" } }] });
    await userEvent.click(screen.getByRole("button", { name: "Nochmal" }));
    expect(await screen.findByText("Blau.")).toBeInTheDocument();
    expect(accentOf(now.design)).toBe("#3366ff");
  });

  it("answers a question without touching the design, and says when nothing had to change", async () => {
    answer = () => Promise.resolve({ say: "Das Dock ist die Leiste unten.", options: [] });
    renderWithQuery(<Studio />);
    const before = now.design;
    await say("Was ist das Dock?");
    expect(await screen.findByText("Das Dock ist die Leiste unten.")).toBeInTheDocument();
    answer = () => Promise.resolve({ say: "Erledigt.", options: [{ name: "Gleich", change: { corners: cornersOf(before) } }] });
    await say("Ecken wie jetzt");
    expect(await screen.findByText("Genau so ist es schon.")).toBeInTheDocument();
    expect(now.design).toBe(before);
  });

  it("does a wish that was said to the assistant", async () => {
    waiting = "Dock kleiner";
    answer = () => Promise.resolve({ say: "Ein Stück kleiner.", options: [{ name: "Kleiner", change: { dock: { iconSize: 32 } } }] });
    renderWithQuery(<Studio />);
    expect(await screen.findByText("Ein Stück kleiner.")).toBeInTheDocument();
    expect(now.design.dock.iconSize).toBe(32);
    expect(native).toHaveBeenCalledWith("design_ask", expect.objectContaining({ wish: "Dock kleiner" }));
  });

  it("leads to the AI's settings when there is none yet", async () => {
    provider = null;
    renderWithQuery(<Studio />);
    await userEvent.click(await screen.findByRole("button", { name: "KI einrichten" }));
    await waitFor(() => expect(useUi.getState()).toMatchObject({ route: "settings", settingsSection: "ai" }));
  });
});
