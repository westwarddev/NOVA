import { beforeEach, describe, expect, it } from "vitest";
import { openingSpot } from "@/app/opening";
import { useUi } from "./ui";

describe("opening a page at one of its parts", () => {
  beforeEach(() => useUi.setState({ route: "home", spot: null, designTab: null, settingsSection: null, moreOpen: true }));

  it("hands the part to the page that knows it", () => {
    const { openAt } = useUi.getState();
    openAt("cleanup", "duplicates");
    expect(useUi.getState()).toMatchObject({ route: "cleanup", spot: "duplicates", moreOpen: false });
    openAt("design", "taskbar");
    expect(useUi.getState()).toMatchObject({ route: "design", designTab: "taskbar" });
    openAt("settings", "appearance");
    expect(useUi.getState()).toMatchObject({ route: "settings", settingsSection: "appearance" });
  });

  it("opens the page itself without one, also from Rust's empty words", () => {
    useUi.getState().openAt("settings", "");
    expect(useUi.getState()).toMatchObject({ route: "settings", settingsSection: null, spot: null });
    useUi.getState().openAt("cleanup", "space");
    useUi.getState().navigate("system");
    expect(useUi.getState().spot).toBeNull();
  });

  it("reads the part a window that came back should open on", () => {
    expect(openingSpot({ reopened: true, route: "cleanup", section: "space" })).toBe("space");
    expect(openingSpot({ reopened: true, route: "cleanup", section: "" })).toBeNull();
    expect(openingSpot({ reopened: true, route: "settings", section: "ai" })).toBeNull();
    expect(openingSpot({ reopened: true, route: "nowhere", section: "space" })).toBeNull();
    expect(openingSpot(undefined)).toBeNull();
  });
});
