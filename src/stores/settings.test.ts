import { beforeEach, describe, expect, it } from "vitest";
import { defaultSettings, pickLook, sanitizeSettings, SETTINGS_STORAGE_KEY, skipTourAfterUpdate, useSettings } from "./settings";

describe("sanitizeSettings", () => {
  it("keeps valid fields", () => {
    expect(
      sanitizeSettings({ accent: { kind: "custom", color: "#ff5d8f" }, transparency: false, motion: "reduced", refreshIntervalMs: 5000 }),
    ).toEqual({ accent: { kind: "custom", color: "#ff5d8f" }, transparency: false, motion: "reduced", refreshIntervalMs: 5000 });
  });

  it("drops malformed fields instead of failing", () => {
    expect(
      sanitizeSettings({ accent: { kind: "preset", id: "neon" }, transparency: "yes", motion: "fast", refreshIntervalMs: 1, sidebarCollapsed: 1 }),
    ).toEqual({});
    expect(sanitizeSettings("garbage")).toEqual({});
    expect(sanitizeSettings(null)).toEqual({});
  });

  it("truncates overly long display names", () => {
    expect(sanitizeSettings({ displayName: "x".repeat(100) }).displayName).toHaveLength(40);
  });

  it("repairs navigation preferences", () => {
    const sanitized = sanitizeSettings({ navOrder: ["media", "media", "bogus", "home", "system"], navHidden: ["home", "files", "settings"] });
    expect(sanitized.navOrder?.slice(0, 2)).toEqual(["media", "system"]);
    expect(sanitized.navOrder).toHaveLength(defaultSettings().navOrder.length);
    expect(sanitized.navHidden).toEqual(["files"]);
  });

  it("validates the title bar clock", () => {
    expect(defaultSettings().titleBarClock).toBe("off");
    expect(sanitizeSettings({ titleBarClock: "time-date" }).titleBarClock).toBe("time-date");
    expect(sanitizeSettings({ titleBarClock: "sundial" }).titleBarClock).toBeUndefined();
  });

  it("accepts wallpaper-following accents", () => {
    expect(sanitizeSettings({ accent: { kind: "wallpaper", color: "#3366ff" } }).accent).toEqual({ kind: "wallpaper", color: "#3366ff" });
  });
});

describe("navigation preferences", () => {
  beforeEach(() => useSettings.setState(defaultSettings()));

  it("moves sections within bounds", () => {
    useSettings.getState().moveNavItem("system", 1);
    expect(useSettings.getState().navOrder.slice(0, 2)).toEqual(["apps", "system"]);
    useSettings.getState().moveNavItem("apps", -1);
    expect(useSettings.getState().navOrder[0]).toBe("apps");
  });

  it("takes a whole new order from a dragged list, and repairs it", () => {
    useSettings.getState().setNavOrder(["media", "files", "media", "home", "system"]);
    const order = useSettings.getState().navOrder;
    // Each section once, Home never, and the ones left out keep their usual order at the end.
    expect(order.slice(0, 3)).toEqual(["media", "files", "system"]);
    expect(order).toHaveLength(defaultSettings().navOrder.length);
    expect(new Set(order).size).toBe(order.length);
    expect(order).not.toContain("home");
  });

  it("hides, shows and resets sections", () => {
    // Media and Files start hidden: NOVA Island and Discord took their places.
    expect(defaultSettings().navHidden).toEqual(["media", "files"]);
    useSettings.getState().setNavHidden("live", true);
    useSettings.getState().setNavHidden("live", true);
    expect(useSettings.getState().navHidden).toEqual(["media", "files", "live"]);
    useSettings.getState().setNavHidden("media", false);
    expect(useSettings.getState().navHidden).toEqual(["files", "live"]);
    useSettings.getState().resetNavigation();
    expect(useSettings.getState().navHidden).toEqual(["media", "files"]);
  });
});

describe("settings store persistence", () => {
  beforeEach(() => {
    useSettings.setState(defaultSettings());
  });

  it("persists changes to local storage", () => {
    useSettings.getState().setAccent({ kind: "preset", id: "amber" });
    useSettings.getState().toggleSidebar();

    const stored = JSON.parse(localStorage.getItem(SETTINGS_STORAGE_KEY) ?? "{}");
    expect(stored.state.accent).toEqual({ kind: "preset", id: "amber" });
    // Slim by default; toggled once, the names show.
    expect(stored.state.sidebarCollapsed).toBe(false);
    // Actions are never serialized.
    expect(stored.state.setAccent).toBeUndefined();
  });

  it("rehydrates only valid persisted values", async () => {
    localStorage.setItem(
      SETTINGS_STORAGE_KEY,
      JSON.stringify({ version: 1, state: { accent: { kind: "preset", id: "cyan" }, motion: "bogus" } }),
    );
    await useSettings.persist.rehydrate();

    expect(useSettings.getState().accent).toEqual({ kind: "preset", id: "cyan" });
    expect(useSettings.getState().motion).toBe("system");
  });

  it("starts everyone coming from 1.x with the slim rail, once", async () => {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 2, state: { sidebarCollapsed: false, accent: { kind: "preset", id: "cyan" } } }));
    await useSettings.persist.rehydrate();
    expect(useSettings.getState().sidebarCollapsed).toBe(true);
    expect(useSettings.getState().accent).toEqual({ kind: "preset", id: "cyan" });

    // Chosen again in 2.0, the names stay.
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 3, state: { sidebarCollapsed: false } }));
    await useSettings.persist.rehydrate();
    expect(useSettings.getState().sidebarCollapsed).toBe(false);
  });

  it("shows whoever used 1.x the setup's short variant, and nobody else", async () => {
    const rehydrate = async (version: number, state: object) => {
      useSettings.setState(defaultSettings());
      localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version, state }));
      await useSettings.persist.rehydrate();
      const { tourSeen, updateTour, accent } = useSettings.getState();
      return { tourSeen, updateTour, accent };
    };
    const accent = { kind: "preset", id: "cyan" };
    expect(await rehydrate(2, { tourSeen: true, lastSeenVersion: "1.14.0", accent })).toEqual({ tourSeen: true, updateTour: true, accent });
    expect(await rehydrate(3, { tourSeen: true, lastSeenVersion: "2.0.0", accent })).toEqual({ tourSeen: true, updateTour: false, accent });
    expect((await rehydrate(2, { tourSeen: false, lastSeenVersion: "" })).updateTour).toBe(false);
  });

  it("keeps the setup's place and answers, and drops what it doesn't know", async () => {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 3, state: { setupStep: "speak", pcUses: ["code", "mining", "games"] } }));
    await useSettings.persist.rehydrate();
    expect(useSettings.getState()).toMatchObject({ setupStep: "speak", pcUses: ["games", "code"] });
    useSettings.getState().resetSettings();
    expect(useSettings.getState()).toMatchObject({ setupStep: "speak", pcUses: ["games", "code"] });

    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 3, state: { setupStep: "../x", pcUses: "games" } }));
    useSettings.setState(defaultSettings());
    await useSettings.persist.rehydrate();
    expect(useSettings.getState()).toMatchObject({ setupStep: "", pcUses: [] });
  });

  it("keeps how the window looked before a look was tried, checked like the settings themselves", async () => {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 3, state: { setupLook: { cornerScale: 120, glassOpacity: "much", tourSeen: true } } }));
    await useSettings.persist.rehydrate();
    const { setupLook } = useSettings.getState();
    expect(setupLook).toEqual({ ...pickLook(defaultSettings()), cornerScale: 120 });
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 3, state: { setupLook: "kiln" } }));
    useSettings.setState(defaultSettings());
    await useSettings.persist.rehydrate();
    expect(useSettings.getState().setupLook).toBeNull();
  });

  it("resets to defaults", () => {
    useSettings.getState().setTransparency(false);
    useSettings.getState().resetSettings();
    expect(useSettings.getState().transparency).toBe(true);
  });

  it("skips the tour when starting after an update, and remembers that", async () => {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 1, state: { lastSeenVersion: "0.0.1", tourSeen: false } }));
    await useSettings.persist.rehydrate();
    expect(useSettings.getState().tourSeen).toBe(true);

    useSettings.getState().setLastSeenVersion(__NOVA_VERSION__);
    expect(JSON.parse(localStorage.getItem(SETTINGS_STORAGE_KEY) ?? "{}").state.tourSeen).toBe(true);
  });

  it("keeps the tour for a new installation, also on its second start", async () => {
    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 1, state: { lastSeenVersion: "", tourSeen: false } }));
    await useSettings.persist.rehydrate();
    expect(useSettings.getState().tourSeen).toBe(false);

    localStorage.setItem(SETTINGS_STORAGE_KEY, JSON.stringify({ version: 1, state: { lastSeenVersion: __NOVA_VERSION__, tourSeen: false } }));
    await useSettings.persist.rehydrate();
    expect(useSettings.getState().tourSeen).toBe(false);
  });
});

describe("skipTourAfterUpdate", () => {
  const settings = (lastSeenVersion: string, tourSeen = false) => ({ ...defaultSettings(), lastSeenVersion, tourSeen });

  it("tells an update from a new installation", () => {
    expect(skipTourAfterUpdate(settings("1.10.1"), "1.10.2").tourSeen).toBe(true);
    expect(skipTourAfterUpdate(settings(""), "1.10.2").tourSeen).toBe(false);
    expect(skipTourAfterUpdate(settings("1.10.2"), "1.10.2").tourSeen).toBe(false);
    expect(skipTourAfterUpdate(settings("", true), "1.10.2").tourSeen).toBe(true);
  });
});
