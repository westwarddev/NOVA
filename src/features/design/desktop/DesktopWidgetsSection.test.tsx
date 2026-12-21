import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DESIGN_PRESETS } from "@/design/design";
import { forgetDesktop, layoutOf, reload, useDesktopLayer } from "@/features/desktop/store";
import type { DesktopStatus } from "@/features/desktop/types";
import { DeskOnStage } from "./DeskOnStage";
import { DesktopWidgetsSection } from "./DesktopWidgetsSection";
import { onStage, setDeskStage, useDeskStage } from "./stage";

const around = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const status = (): DesktopStatus => useDesktopLayer.getState().status;
const kinds = (display = "main") => layoutOf(status(), display).widgets.map((w) => w.kind);
const Studio = ({ editing = true }: { editing?: boolean }) => (
  <>
    <DeskOnStage ground="#1b2940" design={DESIGN_PRESETS[0]!.design} editing={editing} />
    <DesktopWidgetsSection />
  </>
);

beforeEach(() => {
  forgetDesktop();
  setDeskStage({ display: "main", picked: null, peek: null, room: null, heights: {} });
});

describe("the desktop's widgets in the studio", () => {
  it("is off at first; an arrangement goes on with one click and can be taken back", async () => {
    render(<DesktopWidgetsSection />, { wrapper: around });
    const power = await screen.findByRole("switch", { name: "Widgets auf dem Desktop" });
    expect(power).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText(/Noch ist dein Desktop leer/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /^Rechts der Tag/ }));
    await waitFor(() => expect(power).toHaveAttribute("aria-checked", "true"));
    expect(kinds()).toEqual(["wall-clock", "wall-day", "wall-month"]);
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => expect(kinds()).toEqual([]));
    await userEvent.click(screen.getByRole("button", { name: "Desktop: wiederholen" }));
    await waitFor(() => expect(kinds()).toHaveLength(3));
  });

  it("takes Strg+Z before the design does, but only while there is something to take back", async () => {
    const design = vi.fn();
    window.addEventListener("keydown", design);
    render(<DesktopWidgetsSection />, { wrapper: around });
    await screen.findByRole("switch", { name: "Widgets auf dem Desktop" });
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(design).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole("button", { name: /^Punktmatrix/ }));
    design.mockClear();
    fireEvent.keyDown(document.body, { key: "z", ctrlKey: true });
    expect(design).not.toHaveBeenCalled();
    window.removeEventListener("keydown", design);
  });

  it("shows a pointed-at arrangement on the stage, and leaves what is there", async () => {
    const { container } = render(<Studio />, { wrapper: around });
    expect(await screen.findByText("Hier ist noch Platz")).toBeInTheDocument();
    const stage = () => container.querySelector("[data-desk]")!.querySelectorAll(".nd-widget").length;
    const card = screen.getByRole("button", { name: /^Schreibtisch/ });
    await userEvent.hover(card);
    expect(stage()).toBe(4);
    await userEvent.unhover(card);
    expect(stage()).toBe(0);
    expect(kinds()).toEqual([]);
  });

  it("adds from the gallery, sets a widget and takes it off", async () => {
    render(<Studio />, { wrapper: around });
    await userEvent.click(await screen.findByRole("button", { name: "Hinzufügen" }));
    const gallery = await screen.findByRole("dialog", { name: "Widgets für den Desktop" });
    await userEvent.click(within(gallery).getByRole("button", { name: "Große Uhr auf den Desktop" }));
    await userEvent.click(within(gallery).getByRole("button", { name: "Galerie schließen" }));
    expect(kinds()).toEqual(["wall-clock"]);
    // The new one is picked: what can be set about it lies open.
    await userEvent.click(await screen.findByRole("radio", { name: "Klappzahlen" }));
    expect(layoutOf(status(), "main").widgets[0]!.config).toMatchObject({ face: "klappen" });
    await userEvent.click(screen.getByRole("radio", { name: "Kiln" }));
    expect(layoutOf(status(), "main").widgets[0]!.style).toBe("kiln");
    await userEvent.click(screen.getByRole("button", { name: "Große Uhr vom Desktop nehmen" }));
    expect(kinds()).toEqual([]);
    expect(useDeskStage.getState().picked).toBeNull();
  });

  it("each display has its own widgets", async () => {
    const first = status().displays[0]!;
    useDesktopLayer.setState((s) => ({ status: { ...s.status, displays: [first, { ...first, key: "d-2", name: "Bildschirm 2", primary: false, width: 2560, height: 1440, free: { x: 0, y: 0, w: 2560, h: 1392 } }] } }));
    render(<DesktopWidgetsSection />, { wrapper: around });
    await userEvent.click(await screen.findByRole("radio", { name: "Bildschirm 2" }));
    await userEvent.click(screen.getByRole("button", { name: /^Nur eine Zeile/ }));
    await waitFor(() => expect(kinds("d-2")).toEqual(["wall-clock"]));
    expect(kinds("main")).toEqual([]);
  });

  it("on the other tabs the stage shows them only while they are on, and can't be used there", async () => {
    await reload();
    const { container, rerender } = render(<Studio />, { wrapper: around });
    await userEvent.click(await screen.findByRole("button", { name: /^Feierabend/ }));
    rerender(<DeskOnStage ground="#1b2940" design={DESIGN_PRESETS[0]!.design} editing={false} />);
    const stage = container.querySelector("[data-desk]")!;
    expect(stage.querySelectorAll(".nd-widget")).toHaveLength(2);
    expect(stage).toHaveAttribute("inert");
    useDesktopLayer.setState((s) => ({ status: { ...s.status, prefs: { ...s.status.prefs, enabled: false } } }));
    await waitFor(() => expect(container.querySelector("[data-desk]")).toBeNull());
  });

  it("keeps the display's free edges on a stage of another shape", () => {
    const wide = onStage({ key: "x", name: "", primary: true, width: 3440, height: 1440, free: { x: 0, y: 0, w: 3440, h: 1392 } });
    expect(wide).toMatchObject({ width: 3440, height: 1935, room: { w: 3440, h: 1887 } });
    const plain = onStage({ key: "x", name: "", primary: true, width: 1920, height: 1080, free: { x: 64, y: 0, w: 1856, h: 1080 } });
    expect(plain).toMatchObject({ height: 1080, free: { x: 64, y: 0 }, room: { w: 1856, h: 1080 } });
    // The stage's dock is drawn larger than the taskbar: nothing lies under it there either.
    const dock = { ...DESIGN_PRESETS[0]!.design.dock, position: "bottom", form: "floating", iconSize: 50, padding: 10, gap: 10, labels: false } as const;
    const taskbar = { key: "main", name: "", primary: true, width: 2560, height: 1440, free: { x: 0, y: 0, w: 2560, h: 1392 } };
    expect(onStage(taskbar, dock).room).toEqual({ w: 2560, h: 1440 - 2 * 84 });
    expect(onStage({ ...taskbar, primary: false }, dock).room.h).toBe(1392);
  });
});
