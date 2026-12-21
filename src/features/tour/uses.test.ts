import { describe, expect, it } from "vitest";
import { PC_USES } from "@/stores/settings";
import { thingsToTry } from "./steps/DoneStep";
import { suggestedDesigns, suggestedDesktop, suggestedWidgets, USES } from "./uses";

const ids = (uses: Parameters<typeof suggestedDesigns>[0]) => suggestedDesigns(uses).map((design) => design.id);

describe("what the setup suggests", () => {
  it("knows every use, each with designs, widgets and a desktop that exist", () => {
    expect(USES.map((use) => use.id)).toEqual([...PC_USES]);
    for (const use of USES) {
      expect(ids([use.id])[0]).toBe(use.designs[0]);
      expect(suggestedWidgets([use.id]).length).toBeGreaterThanOrEqual(4);
      expect(suggestedDesktop([use.id]).id).toBe(use.desktop);
    }
  });

  it("starts with the new look when nothing was chosen, and never suggests the old one", () => {
    expect(ids([])).toEqual(["nova2", "nebelglas", "graphit", "aurora"]);
    expect(ids([...PC_USES])).not.toContain("classic");
    expect(suggestedDesktop(["games", "study"]).id).toBe("center");
  });

  it("gives each chosen use widgets in turn, each kind once", () => {
    const kinds = suggestedWidgets(["games", "study"]).map((widget) => widget.kind);
    expect(kinds).toEqual(["steam", "focus", "discord", "todo", "gametime"]);
    // What is copied is nobody's business unless asked for.
    expect(suggestedWidgets([...PC_USES]).some((widget) => widget.kind === "clipboard")).toBe(false);
  });

  it("ends with three different things, what was asked for first", () => {
    const things = thingsToTry({ uses: ["code", "create"], update: false, icons: true, dock: true, talk: null });
    expect(things.map((thing) => thing.id)).toEqual(["icons", "find", "dock"]);
    expect(thingsToTry({ uses: [], update: true, icons: false, dock: false, talk: null }).map((thing) => thing.id)).toEqual(["news", "tidy", "design"]);
  });
});
