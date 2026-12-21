import { render } from "@testing-library/react";
import { createRef } from "react";
import { describe, expect, it } from "vitest";
import { NAV_ITEMS } from "@/app/navigation";
import { SECTION_LOOKS } from "@/features/settings/sections";
import { lineWidth, penFor } from "./base";
import { BatteryLevel, DesignIcon, IconTile, NovaGlyph, StartIcon, VolumeLevel, volumeWaves, WifiLevel, wifiArcs, WiredLevel } from ".";
import * as symbols from "./symbols";

const svgOf = (ui: React.ReactElement) => render(ui).container.querySelector("svg")!;
const lit = (svg: Element) => svg.querySelectorAll('[data-lit="true"]').length;

describe("NOVA's symbols", () => {
  it("all draw, decorative unless they are given a name", () => {
    for (const [name, Icon] of Object.entries(symbols)) {
      const svg = svgOf(<Icon size={16} />);
      expect(svg.childElementCount, name).toBeGreaterThan(0);
      expect(svg, name).toHaveAttribute("aria-hidden", "true");
    }
    expect(svgOf(<StartIcon aria-label="Start" />)).not.toHaveAttribute("aria-hidden");
  });

  it("take what lucide's take", () => {
    const ref = createRef<SVGSVGElement>();
    const svg = svgOf(<DesignIcon ref={ref} size="1.25em" strokeWidth={2} color="red" className="icon-on text-accent-text" />);
    expect(ref.current).toBe(svg);
    expect(svg).toHaveAttribute("width", "1.25em");
    expect(svg).toHaveAttribute("stroke-width", "2");
    expect(svg).toHaveAttribute("stroke", "red");
    expect(svg).toHaveClass("nova-icon", "icon-on", "text-accent-text");
  });

  it("keep their line nearly as wide on screen at every size", () => {
    for (const size of [14, 16, 18, 20]) {
      const onScreen = (Number(svgOf(<StartIcon size={size} />).getAttribute("stroke-width")) * size) / 24;
      expect(onScreen).toBeCloseTo(lineWidth(size), 2);
    }
    expect(Number(svgOf(<StartIcon size={22} strokeWidth={1.5} absoluteStrokeWidth />).getAttribute("stroke-width"))).toBeCloseTo((1.5 * 24) / 22, 2);
  });

  it("put the outside of a box on whole pixels, also on a scaled display", () => {
    for (const ratio of [1, 1.25, 1.5, 2])
      for (const size of [14, 16, 18, 20, 24]) {
        const { w, box } = penFor(size, (lineWidth(size) * 24) / size, ratio);
        const { x, y, width, height } = box(2.8, 4.2, 18.4, 15.6, 4.2);
        const k = (size * ratio) / 24;
        for (const edge of [x - w / 2, y - w / 2, x + width + w / 2, y + height + w / 2]) expect(Math.abs(edge * k - Math.round(edge * k))).toBeLessThan(0.02);
      }
  });

  it("give every area of NOVA its own", () => {
    const icons = NAV_ITEMS.map((item) => item.icon);
    expect(new Set(icons).size).toBe(icons.length);
    expect(NAV_ITEMS.find((item) => item.id === "ai")!.icon).toBe(NovaGlyph);
    const looks = Object.values(SECTION_LOOKS).map((look) => look.icon);
    expect(new Set(looks).size).toBe(looks.length);
  });

  it("sit in the middle of their tile", () => {
    for (const size of [22, 26, 28, 30, 36, 42, 56]) {
      const { container, unmount } = render(<IconTile icon={StartIcon} tone="cool" size={size} />);
      const tile = container.firstElementChild!;
      expect(tile).toHaveAttribute("aria-hidden", "true");
      expect(tile).toHaveAttribute("data-tone", "cool");
      expect((size - Number(tile.querySelector("svg")!.getAttribute("width"))) % 2).toBe(0);
      unmount();
    }
  });
});

describe("symbols with a level", () => {
  it("light as many arcs as the signal is strong", () => {
    expect([null, 0, 1, 2, 3, 4, 5, 9].map(wifiArcs)).toEqual([3, 0, 1, 2, 2, 3, 3, 3]);
    expect(lit(svgOf(<WifiLevel arcs={2} />))).toBe(3); // The dot and two arcs.
    expect(lit(svgOf(<WifiLevel arcs={3} off />))).toBe(0);
  });

  it("mark a network without the internet", () => {
    const amber = (ui: React.ReactElement) => svgOf(ui).querySelectorAll('circle[fill="#fbbf24"]').length;
    expect(amber(<WifiLevel arcs={3} />)).toBe(0);
    expect(amber(<WifiLevel arcs={3} internet={false} />)).toBe(1);
    expect(amber(<WiredLevel />)).toBe(0);
    expect(amber(<WiredLevel internet={false} />)).toBe(1);
  });

  it("light a wave per third of the volume, none when muted", () => {
    expect([0, 0.01, 0.33, 0.34, 0.66, 0.67, 1].map(volumeWaves)).toEqual([0, 1, 1, 2, 2, 3, 3]);
    expect(lit(svgOf(<VolumeLevel level={0.5} />))).toBe(2);
    expect(svgOf(<VolumeLevel level={0.5} muted />).querySelectorAll("[data-lit]")).toHaveLength(0);
  });

  it("fill the battery as far as it is charged", () => {
    const fill = (percent: number, charging = false) => svgOf(<BatteryLevel percent={percent} charging={charging} />).querySelector("[data-fill]")!;
    expect(fill(100)).toHaveAttribute("width", "16.00");
    expect(fill(50)).toHaveAttribute("width", "8.00");
    expect(fill(0)).toHaveAttribute("width", "3.00");
    expect(fill(Number.NaN)).toHaveAttribute("width", "3.00");
    expect(fill(50)).toHaveAttribute("fill", "currentColor");
    expect(fill(15)).toHaveAttribute("fill", "#ff6b6b");
    expect(fill(10, true)).toHaveAttribute("fill", "#4ade80");
  });

  it("grow with the size they are given, also in em", () => {
    const svg = svgOf(<BatteryLevel percent={40} size="2em" />);
    expect(svg).toHaveAttribute("height", "2em");
    expect(svg).toHaveAttribute("width", "3em");
  });
});
