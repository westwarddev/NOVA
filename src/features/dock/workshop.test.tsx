import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { clockLines, clockParts, DockView, magnification } from "./DockView";
import { keepInside } from "./keepInside";
import { SAMPLE_DOCK_APPS, SAMPLE_DOCK_MODULES, SAMPLE_DOCK_SYSTEM } from "./sampleApps";
import { clampDockLook, DEFAULT_DOCK_LOOK, type DockLook } from "./types";

const look = (change: Partial<DockLook>): DockLook => ({ ...DEFAULT_DOCK_LOOK, ...change });

describe("the dock workshop", () => {
  it("puts the time in two lines in a column", () => {
    expect(clockLines("16:48")).toEqual(["16:48", null]);
    expect(clockLines("16:48:33")).toEqual(["16:48", "33"]);
    expect(clockLines("09:05:33 PM")).toEqual(["09:05", "33 PM"]);
    expect(clockLines("09:05 PM")).toEqual(["09:05", "PM"]);
  });

  it("moves a popup back inside the window, in its own (zoomed) pixels", () => {
    const popup = document.createElement("div");
    Object.defineProperty(popup, "offsetWidth", { value: 200 });
    // Shown at half size, reaching 40 px past the left edge.
    popup.getBoundingClientRect = () => ({ left: -40, right: 60, top: 300, bottom: 400, width: 100, height: 100, x: -40, y: 300, toJSON: () => ({}) });
    keepInside(popup);
    expect(popup.style.getPropertyValue("--nudge-x")).toBe("96px");
    expect(popup.style.getPropertyValue("--nudge-y")).toBe("0px");
  });


  it("keeps every new value within what the dock can show", () => {
    const wild = clampDockLook(look({ tint: "red", tintStrength: 99, opacity: 3, gap: -4, padding: 40, reach: 2 }));
    expect(wild).toMatchObject({ tint: "", tintStrength: 60, opacity: 40, gap: 0, padding: 16, reach: 15 });
    expect(clampDockLook(look({ tint: "accent" })).tint).toBe("accent");
    expect(clampDockLook(look({ tint: "#3a7bff" })).tint).toBe("#3a7bff");
  });

  it("tells the time as chosen: seconds, 12 or 24 hours, a full, short or no date", () => {
    const at = new Date(2026, 11, 10, 21, 5, 9);
    expect(clockParts(at, look({}))).toEqual({ time: "21:05", day: "Do 10. Dez" });
    expect(clockParts(at, look({ seconds: true, date: "short" }))).toEqual({ time: "21:05:09", day: "10.12." });
    expect(clockParts(at, look({ hour12: true, date: "none" })).time).toMatch(/09:05\s?PM/);
    expect(clockParts(at, look({ date: "none" })).day).toBeNull();
  });

  it("spreads the growing as far as asked", () => {
    const centers = [0, 48, 96, 144];
    const narrow = magnification(centers, 0, { iconSize: 40, magnify: 40, reach: 15 });
    const wide = magnification(centers, 0, { iconSize: 40, magnify: 40, reach: 40 });
    expect(narrow[2]!.scale).toBe(1);
    expect(wide[2]!.scale).toBeGreaterThan(1);
    expect(wide[1]!.scale).toBeGreaterThan(narrow[1]!.scale);
  });

  it("paints its pane as the look says: tint, how solid, rim, shadow, icons", () => {
    const { container } = render(<DockView look={look({ tint: "#3a7bff", tintStrength: 40, opacity: 70, rim: true, shadow: "strong", monochrome: true, iconShadow: false })} apps={SAMPLE_DOCK_APPS} preview />);
    const dock = container.querySelector<HTMLElement>(".nova-dock")!;
    expect(dock).toHaveAttribute("data-rim");
    expect(dock).toHaveAttribute("data-shadow", "strong");
    expect(dock).toHaveAttribute("data-monochrome");
    expect(dock).not.toHaveAttribute("data-icon-shadow");
    expect(dock.style.getPropertyValue("--dock-opacity")).toBe("0.70");
    expect(dock.style.getPropertyValue("--dock-tint")).toBe("#3a7bff");
    expect(container.querySelector(".nova-dock-tint")).not.toBeNull();
  });

  it("stands at the left or right edge as a column, the search a symbol only", () => {
    const { container, rerender } = render(<DockView look={look({ position: "left" })} apps={SAMPLE_DOCK_APPS} onSearch={vi.fn()} />);
    const dock = container.querySelector(".nova-dock")!;
    expect(dock).toHaveAttribute("data-vertical");
    expect(dock).toHaveAttribute("data-position", "left");
    expect(screen.getByRole("button", { name: "Suchen" })).toHaveClass("nova-dock-cell");
    expect(screen.getByRole("toolbar", { name: "Apps" })).toHaveAttribute("aria-orientation", "vertical");
    rerender(<DockView look={look({ position: "bottom" })} apps={SAMPLE_DOCK_APPS} onSearch={vi.fn()} />);
    expect(container.querySelector(".nova-dock")).not.toHaveAttribute("data-vertical");
    expect(screen.getByText("Suchen")).toBeInTheDocument();
  });

  it("drags along a side edge, and away from it off the dock", () => {
    const onReorder = vi.fn();
    const onPin = vi.fn();
    render(<DockView look={look({ position: "right" })} apps={SAMPLE_DOCK_APPS} onReorder={onReorder} onPin={onPin} />);
    const files = screen.getByRole("button", { name: "Dateien" });
    fireEvent.pointerDown(files, { button: 0, clientX: 100, clientY: 100, pointerId: 1 });
    fireEvent.pointerMove(files, { clientX: 100, clientY: 200, pointerId: 1, buttons: 1 });
    fireEvent.pointerUp(files, { clientX: 100, clientY: 200, pointerId: 1 });
    expect(onReorder).toHaveBeenCalledWith(["browser", "music", "code", "files", "games", "mail", "notes"]);
    // At the right edge, away from it is to the left.
    fireEvent.pointerDown(files, { button: 0, clientX: 100, clientY: 100, pointerId: 2 });
    fireEvent.pointerMove(files, { clientX: 20, clientY: 100, pointerId: 2, buttons: 1 });
    expect(screen.getByText("Lösen")).toBeInTheDocument();
    fireEvent.pointerUp(files, { clientX: 20, clientY: 100, pointerId: 2 });
    expect(onPin).toHaveBeenCalledWith(expect.objectContaining({ id: "files" }), false);
  });

  it("shows names under the icons instead of the name on hover", () => {
    render(<DockView look={look({ labels: true })} apps={SAMPLE_DOCK_APPS} />);
    expect(screen.getAllByText("Dateien").length).toBeGreaterThan(0);
    fireEvent.pointerEnter(screen.getByRole("button", { name: "Dateien" }));
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("holds the modules that are on: music, weather, downloads, the recycle bin", () => {
    const onModule = vi.fn();
    const { rerender } = render(<DockView look={look({})} apps={SAMPLE_DOCK_APPS} modules={SAMPLE_DOCK_MODULES} onModule={onModule} />);
    expect(screen.queryByText("Nachtflug")).toBeNull();
    rerender(<DockView look={look({ music: true, weather: true, downloads: true, trash: true })} apps={SAMPLE_DOCK_APPS} modules={SAMPLE_DOCK_MODULES} onModule={onModule} />);
    expect(screen.getByText("Nachtflug")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(onModule).toHaveBeenCalledWith({ module: "music", action: "toggle" });
    fireEvent.click(screen.getByRole("button", { name: "Nächster Titel" }));
    expect(onModule).toHaveBeenCalledWith({ module: "music", action: "next" });
    expect(screen.getByRole("button", { name: /Wetter in Zuhause: 18°C, Teils bewölkt/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Papierkorb, 3 Elemente" }));
    expect(onModule).toHaveBeenCalledWith({ module: "trash", action: "open" });
    fireEvent.contextMenu(screen.getByRole("button", { name: "Papierkorb, 3 Elemente" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Leeren …" }));
    expect(onModule).toHaveBeenCalledWith({ module: "trash", action: "empty" });
    // The downloads open as a small grid with a way to the folder.
    fireEvent.click(screen.getByRole("button", { name: "Downloads" }));
    expect(screen.getByRole("dialog", { name: "Neueste Downloads" })).toBeInTheDocument();
    expect(screen.getByText("Noch keine Downloads.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ordner öffnen" }));
    expect(onModule).toHaveBeenCalledWith({ module: "downloads" });
  });

  it("asks for a place when the weather has none, and the downloads close again with their icon", () => {
    const onModule = vi.fn();
    render(<DockView look={look({ weather: true, downloads: true })} apps={SAMPLE_DOCK_APPS} modules={{ weather: { temperature: null, unit: "", code: 3, isDay: true, place: null }, downloads: { items: [{ id: "dl-1", name: "Rechnung.pdf", icon: null }] } }} onModule={onModule} />);
    const weather = screen.getByRole("button", { name: "Wetter: Ort in den Live-Infos wählen" });
    expect(weather).toHaveTextContent("Ort?");
    fireEvent.click(weather);
    expect(onModule).toHaveBeenCalledWith({ module: "weather" });
    const downloads = screen.getByRole("button", { name: "Downloads" });
    fireEvent.pointerDown(downloads);
    fireEvent.click(downloads);
    expect(screen.getByRole("dialog", { name: "Neueste Downloads" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Rechnung.pdf" }));
    expect(onModule).toHaveBeenCalledWith({ module: "download", id: "dl-1" });
    fireEvent.pointerDown(downloads);
    fireEvent.click(downloads);
    expect(screen.getByRole("dialog", { name: "Neueste Downloads" })).toBeInTheDocument();
    fireEvent.pointerDown(downloads);
    fireEvent.click(downloads);
    expect(screen.queryByRole("dialog", { name: "Neueste Downloads" })).toBeNull();
  });

  it("opens its workshop from a right-click on the bar itself", () => {
    const onCustomize = vi.fn();
    const { container } = render(<DockView look={look({})} apps={SAMPLE_DOCK_APPS} onCustomize={onCustomize} system={SAMPLE_DOCK_SYSTEM} />);
    fireEvent.contextMenu(container.querySelector(".nova-dock")!);
    fireEvent.click(screen.getByRole("menuitem", { name: "Dock gestalten …" }));
    expect(onCustomize).toHaveBeenCalledOnce();
  });

  it("doesn't hop when hopping is off", () => {
    render(<DockView look={look({ hop: false })} apps={SAMPLE_DOCK_APPS} onLaunch={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Dateien" }));
    expect(screen.getByRole("button", { name: "Dateien" })).not.toHaveAttribute("data-hopping");
  });
});
