import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import * as native from "@/lib/native";
import { GuideApp } from "./GuideApp";
import { type GuideMark, layoutMark, numberSpot } from "./layout";

const MARK: GuideMark = { x: 600, y: 400, radius: 40, label: "Hier klicken, um den Baum zu fällen.", step: "Schritt 1 von 3", kind: "guide" };

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => undefined) }));

describe("guide layout", () => {
  it("puts the label above right of the circle when there is room", () => {
    const { bubble, arrow } = layoutMark(MARK, 1920, 1080);
    expect(bubble.side).toBe("right");
    expect(bubble.vertical).toBe("above");
    expect(bubble.x).toBeGreaterThan(MARK.x + MARK.radius);
    // The arrow ends on the ring, not inside it.
    expect(Math.hypot(arrow.to[0] - MARK.x, arrow.to[1] - MARK.y)).toBeCloseTo(MARK.radius + 6, 5);
  });

  it("flips near the right and top edges", () => {
    const { bubble } = layoutMark({ ...MARK, x: 1880, y: 30 }, 1920, 1080);
    expect(bubble.side).toBe("left");
    expect(bubble.vertical).toBe("below");
    expect(bubble.x).toBeLessThanOrEqual(1912);
  });
});

describe("numbers", () => {
  const NUMBER: GuideMark = { x: 600, y: 400, radius: 0, label: "12", step: null, kind: "number" };

  it("sit on the corner of what they mark, and never leave the screen", () => {
    expect(numberSpot(NUMBER, 1920, 1080)).toEqual({ x: 592, y: 392 });
    expect(numberSpot({ ...NUMBER, x: 2, y: 3 }, 1920, 1080)).toEqual({ x: 0, y: 0 });
    expect(numberSpot({ ...NUMBER, x: 1918, y: 1079 }, 1920, 1080)).toEqual({ x: 1884, y: 1060 });
  });

  it("are drawn as numbers, without circles, arrows or labels", async () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockResolvedValue({ marks: [NUMBER, { ...NUMBER, x: 700, label: "13" }], banner: null });
    const { container } = render(<GuideApp />);
    const list = await screen.findByRole("list", { name: "Nummern zum Anklicken" });
    expect(list).toHaveTextContent("1213");
    expect(container.querySelectorAll("circle")).toHaveLength(0);
    expect(screen.queryByRole("note")).toBeNull();
  });
});

describe("GuideApp", () => {
  it("draws the marker, its label and the banner it is told to", async () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockResolvedValue({ marks: [MARK], banner: "NOVA steuert Maus und Tastatur" });
    render(<GuideApp />);
    expect(await screen.findByText("Hier klicken, um den Baum zu fällen.")).toBeInTheDocument();
    expect(screen.getByText("Schritt 1 von 3")).toBeInTheDocument();
    expect(screen.getAllByRole("status")[0]).toHaveTextContent("NOVA steuert Maus und Tastatur");
  });

  it("shows NOVA's state and questions in a game", async () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockResolvedValue({ marks: [], banner: null, status: "NOVA fragt: Datei löschen — F9 = Ja, F10 = Nein" });
    render(<GuideApp />);
    expect(await screen.findByRole("status", { name: "NOVA im Spiel" })).toHaveTextContent("F9 = Ja");
  });

  it("shows nothing without markers", () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(false);
    render(<GuideApp />);
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("note")).toBeNull();
  });
});
