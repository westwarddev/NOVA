import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import * as native from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { ScreenshotCard } from "./ScreenshotCard";
import type { RelayCheck, Shot, ShotOptions, ShotSent } from "./shot";

const SHOT: Shot = { id: "abc", label: "Bildschirm 1", width: 2560, height: 1440, preview: "data:image/jpeg;base64,AAAA", small: "data:image/jpeg;base64,AAAA" };
const OPTIONS: ShotOptions = {
  targets: {
    screens: [
      { index: 0, primary: true, width: 2560, height: 1440, current: true },
      { index: 1, primary: false, width: 1920, height: 1080, current: false },
    ],
    window: "Blender",
  },
  newest: { name: "Screenshot 1", at: Date.now() - 180_000, thumb: null },
  places: [
    { id: "relay:111111111111111111", name: "die Jungs", detail: "#allgemein · Zocken", relay: true },
    { id: "chat", name: "Familie", detail: "über deinen Webhook", relay: false },
  ],
  pause: null,
};

describe("ScreenshotCard", () => {
  let call: ReturnType<typeof vi.spyOn>;
  let options: ShotOptions;
  let waiting: Shot | null;
  let check: RelayCheck;
  let pause: number;
  let answer: ShotSent | Error;

  beforeEach(() => {
    localStorage.clear();
    options = OPTIONS;
    waiting = null;
    check = { takesPictures: true, detours: [] };
    pause = 0;
    answer = { state: "sent", place: "allgemein (Zocken)", detour: false };
    // jsdom measures nothing: the picture is 1000 by 500 pixels on the page.
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue({ left: 0, top: 0, width: 1000, height: 500, right: 1000, bottom: 500, x: 0, y: 0, toJSON: () => ({}) });
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    call = vi.spyOn(native, "callNative").mockImplementation(async (command: string) => {
      if (command === "discord_shot_options") return options;
      if (command === "discord_shot_current") return waiting;
      if (command === "discord_shot_check") return check;
      if (command === "discord_shot_take") return SHOT;
      if (command === "relay_check") return { name: "Luca", shownAs: "Luca · via Nova", cooldowns: { text: pause, voice: 0 } };
      if (command === "discord_shot_send") {
        if (answer instanceof Error) throw answer;
        return answer;
      }
      return undefined;
    });
  });

  const sent = () => call.mock.calls.filter(([command]: unknown[]) => command === "discord_shot_send");
  const draw = (from: [number, number], to: [number, number]) => {
    const stage = screen.getByTestId("shot-stage");
    const at = ([clientX, clientY]: [number, number]) => ({ clientX, clientY, button: 0, pointerId: 1 });
    fireEvent.pointerDown(stage, at(from));
    fireEvent.pointerMove(stage, at(to));
    fireEvent.pointerUp(stage, at(to));
  };

  it("takes a picture, blacks out, crops, and sends exactly that where the user said", async () => {
    const user = userEvent.setup();
    renderWithQuery(<ScreenshotCard />);
    await user.click(await screen.findByRole("button", { name: /Bildschirm 1/ }));
    expect(call).toHaveBeenCalledWith("discord_shot_take", { wanted: { kind: "screen", index: 0 } });
    expect(await screen.findByRole("img", { name: "Dein Bild: Bildschirm 1" })).toBeInTheDocument();
    // Looking at it sends nothing.
    expect(sent()).toHaveLength(0);

    draw([100, 50], [400, 100]);
    expect(screen.getByRole("button", { name: /^Schwarzer Balken 1/ })).toBeInTheDocument();
    draw([700, 400], [702, 401]);
    expect(screen.queryByRole("button", { name: /^Schwarzer Balken 2/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "Zuschneiden" }));
    draw([0, 0], [500, 500]);
    expect(screen.getByText("1280 × 1440 · 1 Stelle geschwärzt")).toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: /Familie/ }));
    await user.type(screen.getByLabelText(/Ein Satz dazu/), "Schaut mal!");
    await user.click(screen.getByRole("button", { name: "An Familie senden" }));
    expect(await screen.findByText("Ist raus!")).toBeInTheDocument();
    expect(sent()).toEqual([
      ["discord_shot_send", { id: "abc", edit: { crop: { x: 0, y: 0, width: 0.5, height: 1 }, black: [{ x: 0.1, y: 0.1, width: 0.30000000000000004, height: 0.1 }] }, place: "chat", text: "Schaut mal!" }],
    ]);

    await user.click(screen.getByRole("button", { name: "Nochmal" }));
    expect(await screen.findByRole("group", { name: "Was soll aufs Bild?" })).toBeInTheDocument();
  });

  it("works with the keyboard alone: insert a bar, move and size it, delete it, take it back", async () => {
    const user = userEvent.setup();
    waiting = SHOT;
    renderWithQuery(<ScreenshotCard />);
    await user.click(await screen.findByRole("button", { name: "Schwarzen Balken einfügen" }));
    const bar = screen.getByRole("button", { name: /^Schwarzer Balken 1/ });
    bar.focus();
    await user.keyboard("{ArrowLeft}{Shift>}{ArrowDown}{/Shift}");
    const box = screen.getByRole("button", { name: /^Schwarzer Balken 1/ }).parentElement!;
    expect(box.style.left).toBe("34%");
    expect(parseFloat(box.style.height)).toBeCloseTo(9);
    await user.keyboard("{Delete}");
    expect(screen.queryByRole("button", { name: /^Schwarzer Balken 1/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Rückgängig" }));
    expect(screen.getByRole("button", { name: /^Schwarzer Balken 1/ })).toBeInTheDocument();
  });

  it("shows the picture the dock handed over, and forgets it on request", async () => {
    const user = userEvent.setup();
    waiting = { ...SHOT, label: "Screenshot 2026-12-16" };
    renderWithQuery(<ScreenshotCard />);
    expect(await screen.findByRole("img", { name: "Dein Bild: Screenshot 2026-12-16" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Verwerfen" }));
    expect(call).toHaveBeenCalledWith("discord_shot_drop", { id: "abc" });
    expect(await screen.findByRole("button", { name: /Alle Bildschirme/ })).toBeInTheDocument();
  });

  it("says what to do while nothing is set up", async () => {
    options = { ...OPTIONS, places: [] };
    renderWithQuery(<ScreenshotCard hint="Richte oben NOVA-Relay ein." />);
    expect(await screen.findByText("Noch kein Kanal, in den das Bild könnte")).toBeInTheDocument();
    expect(screen.getByText("Richte oben NOVA-Relay ein.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Bildschirm 1/ })).not.toBeInTheDocument();
  });

  it("counts the relay's pause down and lets the webhook go right away", async () => {
    const user = userEvent.setup();
    waiting = SHOT;
    pause = 700;
    renderWithQuery(<ScreenshotCard />);
    expect(await screen.findByRole("button", { name: "Geht in 12 Min" })).toBeDisabled();
    await user.click(screen.getByRole("radio", { name: /Familie/ }));
    expect(screen.getByRole("button", { name: "An Familie senden" })).toBeEnabled();
  });

  it("notices a relay from before pictures, unless the channel has another way in", async () => {
    const user = userEvent.setup();
    waiting = SHOT;
    check = { takesPictures: false, detours: [] };
    renderWithQuery(<ScreenshotCard />);
    expect(await screen.findByText(/Dein NOVA-Relay kennt noch keine Bilder/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "An die Jungs senden" })).toBeDisabled();
    check = { takesPictures: false, detours: ["relay:111111111111111111"] };
    await user.click(screen.getByRole("button", { name: "Nochmal nachsehen" }));
    expect(await screen.findByText(/Geht über den Webhook dieses Kanals/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "An die Jungs senden" })).toBeEnabled();
  });

  it("keeps the picture when sending fails, and offers a new one when it is gone", async () => {
    const user = userEvent.setup();
    waiting = SHOT;
    answer = { state: "failed", message: "Discord ist nicht erreichbar." };
    renderWithQuery(<ScreenshotCard />);
    await waitFor(() => expect(screen.getByRole("button", { name: "An die Jungs senden" })).toBeEnabled());
    await user.click(screen.getByRole("button", { name: "An die Jungs senden" }));
    expect(await screen.findByText("Discord ist nicht erreichbar.")).toBeInTheDocument();
    answer = new Error("Das Bild ist nicht mehr da (nach 10 Minuten wirft NOVA es weg). Mach einfach ein neues.");
    await user.click(screen.getByRole("button", { name: "Nochmal versuchen" }));
    await user.click(await screen.findByRole("button", { name: "Neues Bild" }));
    expect(await screen.findByRole("button", { name: /Alle Bildschirme/ })).toBeInTheDocument();
  });
});
