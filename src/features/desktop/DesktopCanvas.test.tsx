import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";
import { ARRANGEMENTS } from "./arrangements";
import { DESKTOP_KINDS, makeDesktopWidget } from "./catalog";
import { DesktopCanvas } from "./DesktopCanvas";
import { DesktopGallery } from "./DesktopGallery";
import { PLAIN_DRESS } from "./DesktopWidgetView";
import type { DesktopLayout, DesktopWidget } from "./types";
import { WidgetSettings } from "./WidgetSettings";

const ROOM = { w: 1536, h: 816 };
const WHOLE = { x: 0, y: 0, w: 1536, h: 864 };
const around = ({ children }: { children: ReactNode }) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{children}</QueryClientProvider>;
const draw = (layout: DesktopLayout, props: Partial<Parameters<typeof DesktopCanvas>[0]> = {}) => render(<DesktopCanvas layout={layout} room={ROOM} display={WHOLE} wall={null} dress={PLAIN_DRESS} preview {...props} />, { wrapper: around });

describe("the widgets on a desktop", () => {
  it("draws every ready-made arrangement", () => {
    for (const arrangement of ARRANGEMENTS) {
      const layout = arrangement.build();
      const { container, unmount } = draw(layout);
      expect(container.querySelectorAll(".nd-widget"), arrangement.name).toHaveLength(layout.widgets.length);
      unmount();
    }
  });

  it("draws every widget there is, in every surface", () => {
    const widgets = DESKTOP_KINDS.flatMap((kind, i) => (["glass", "bare", "kiln"] as const).filter((_, s) => kind.wall || s === i % 3).map((style) => makeDesktopWidget(kind.kind, { x: 0, y: 0, w: 300, h: 200 }, { style })));
    const { container } = draw({ area: ROOM, widgets: widgets.map((w, i) => ({ ...w, id: `${w.id}-${i}` })) });
    expect(container.querySelectorAll(".nd-widget").length).toBe(widgets.length);
    expect(DESKTOP_KINDS.length).toBeGreaterThan(60);
  });

  it("is dragged, and lands on a line with its neighbour", () => {
    const clock = makeDesktopWidget("wall-clock", { x: 24, y: 24, w: 352, h: 226 });
    const month = makeDesktopWidget("wall-month", { x: 900, y: 400, w: 352, h: 296 });
    const onChange = vi.fn();
    const onPick = vi.fn();
    const { container } = draw({ area: ROOM, widgets: [clock, month] }, { editing: true, onChange, onPick });
    const widget = screen.getByRole("button", { name: /^Große Uhr,/ });
    fireEvent.pointerDown(widget, { button: 0, pointerId: 1, clientX: 100, clientY: 100 });
    expect(onPick).toHaveBeenCalledWith(clock.id);
    // The month's left edge is at 900: four pixels beside it the clock is pulled onto the line.
    fireEvent.pointerMove(widget, { pointerId: 1, clientX: 100 + 880, clientY: 100 + 76 });
    expect(container.querySelectorAll(".nd-guide").length).toBeGreaterThan(0);
    fireEvent.pointerUp(widget, { pointerId: 1 });
    const { widgets } = onChange.mock.calls[0]![0] as DesktopLayout;
    expect(widgets[0]).toMatchObject({ x: 900, w: 352 });
    expect(widgets[1]).toMatchObject({ x: 900, y: 400 });
  });

  it("a click alone moves nothing; × and Entf take it off", async () => {
    const clock = makeDesktopWidget("wall-clock", { x: 24, y: 24, w: 352, h: 226 });
    const onChange = vi.fn();
    draw({ area: ROOM, widgets: [clock] }, { editing: true, onChange });
    const widget = screen.getByRole("button", { name: /^Große Uhr,/ });
    fireEvent.pointerDown(widget, { button: 0, pointerId: 1, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(widget, { pointerId: 1, clientX: 102, clientY: 101 });
    fireEvent.pointerUp(widget, { pointerId: 1 });
    expect(onChange).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Große Uhr entfernen" }));
    fireEvent.keyDown(widget, { key: "Delete" });
    expect(onChange.mock.calls.map(([layout]) => (layout as DesktopLayout).widgets.length)).toEqual([0, 0]);
  });
});

describe("the gallery and a widget's settings", () => {
  it("finds widgets by word and adds them; the dock's only once", async () => {
    const onAdd = vi.fn(() => true);
    render(<DesktopGallery dress={PLAIN_DRESS} wall={null} placed={["note", "wall-clock"]} onAdd={onAdd} onClose={() => {}} />, { wrapper: around });
    // The big ones come first, and there may be two clocks.
    await userEvent.click(screen.getByRole("button", { name: "Große Uhr auf den Desktop" }));
    expect(onAdd).toHaveBeenCalledWith("wall-clock");
    await userEvent.type(screen.getByRole("textbox", { name: "Widget suchen" }), "notiz");
    expect(screen.getByRole("button", { name: /Notiz.* liegt schon auf dem Desktop/ })).toBeDisabled();
    await userEvent.clear(screen.getByRole("textbox", { name: "Widget suchen" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Widget suchen" }), "qqqq");
    expect(screen.getByText(/Kein Widget passt/)).toBeInTheDocument();
  });

  it("says when there is no room left", async () => {
    render(<DesktopGallery dress={PLAIN_DRESS} wall={null} placed={[]} onAdd={() => false} onClose={() => {}} />, { wrapper: around });
    await userEvent.click(screen.getByRole("button", { name: "Monat auf den Desktop" }));
    expect(screen.getByRole("status")).toHaveTextContent("kein Platz mehr");
  });

  it("offers a clock its faces and only what the face can do", async () => {
    const on = { style: vi.fn(), size: vi.fn(), config: vi.fn(), remove: vi.fn() };
    const set = (widget: DesktopWidget) => <WidgetSettings widget={widget} onStyle={on.style} onSize={on.size} onConfig={on.config} onRemove={on.remove} />;
    const clock = makeDesktopWidget("wall-clock", { x: 0, y: 0, w: 352, h: 226 });
    const { rerender } = render(set(clock));
    expect(screen.getAllByRole("radio", { name: /Fein|Punkte|Zeile|Hochkant|Wortuhr|Klappzahlen|Zeiger|Tagesring/ })).toHaveLength(8);
    await userEvent.click(screen.getByRole("switch", { name: "Sekunden" }));
    expect(on.config).toHaveBeenCalledWith({ seconds: true });
    await userEvent.click(screen.getByRole("radio", { name: "Kiln" }));
    expect(on.style).toHaveBeenCalledWith("kiln");
    await userEvent.click(screen.getByRole("radio", { name: "Riesig" }));
    expect(on.size).toHaveBeenCalledWith("xl");
    rerender(set({ ...clock, config: { face: "worte" } }));
    expect(screen.queryByRole("switch", { name: "Sekunden" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Vom Desktop nehmen" }));
    expect(on.remove).toHaveBeenCalledOnce();
  });
});
