import { describe, expect, it } from "vitest";
import { isUnderMore, migrateNavigation, NAV_ITEMS, ORDERABLE_ROUTES, resolveSidebar, sidebarEntry } from "./navigation";
import { ROUTES } from "./routes";

describe("navigation registry", () => {
  it("has unique route ids", () => {
    const ids = NAV_ITEMS.map((item) => item.id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("has no dead links: every nav item resolves to a page component", () => {
    for (const item of NAV_ITEMS) {
      // Lazy pages are exotic component objects; wrappers are plain functions.
      expect(["function", "object"], item.id).toContain(typeof ROUTES[item.id]);
      expect(ROUTES[item.id], item.id).toBeTruthy();
    }
  });

  it("covers every section, in German", () => {
    expect(NAV_ITEMS.map((item) => item.label)).toEqual([
      "Start",
      "Gestalten",
      "Aufräumen",
      "Routinen",
      "System",
      "Apps",
      "NOVA AI",
      "Mail",
      "Aufgaben & Notizen",
      "Discord",
      "Live-Infos",
      "Medien",
      "Dateien",
      "Plugins",
      "NOVA Island",
      "Widget Studio",
      "Einstellungen",
    ]);
  });

  it("always shows Start, Gestalten, Aufräumen and Routinen, whatever the user ordered or hid", () => {
    const groups = resolveSidebar([...ORDERABLE_ROUTES].reverse(), ["home", "design", "cleanup", "routines", "settings"]);
    expect(groups.main.map((i) => i.id)).toEqual(["home", "design", "cleanup", "routines"]);
    expect(groups.footer.map((i) => i.id)).toEqual(["settings"]);
  });

  it("applies the user's order and visibility to what lies under Mehr", () => {
    const groups = resolveSidebar(["media", "system", "apps", "ai", "productivity", "files", "live"], ["apps", "plugins"]);
    expect(groups.more.map((i) => i.id)).toEqual(["media", "system", "ai", "productivity", "files", "live", "mail", "discord"]);
  });

  it("keeps the pages reached from Gestalten out of the sidebar and lights Gestalten for them", () => {
    const groups = resolveSidebar([...ORDERABLE_ROUTES], []);
    const shown = [...groups.main, ...groups.more, ...groups.footer].map((i) => i.id);
    expect(shown).not.toContain("island");
    expect(shown).not.toContain("studio");
    expect(sidebarEntry("island")).toBe("design");
    expect(sidebarEntry("studio")).toBe("design");
    expect(sidebarEntry("system")).toBe("system");
  });

  it("knows which pages unfold Mehr", () => {
    expect(isUnderMore("system")).toBe(true);
    expect(isUnderMore("plugins")).toBe(true);
    expect(isUnderMore("home")).toBe(false);
    expect(isUnderMore("island")).toBe(false);
    expect(isUnderMore("settings")).toBe(false);
  });

  it("puts Discord where Files were in settings from before 1.13, and hides Media and Files", () => {
    const next = migrateNavigation(["files", "system", "media", "apps"], ["plugins"]);
    expect(next.order.slice(0, 3)).toEqual(["discord", "system", "apps"]);
    expect(next.order).toHaveLength(ORDERABLE_ROUTES.length);
    expect(new Set(next.order).size).toBe(next.order.length);
    expect(next.hidden).toEqual(["plugins", "media", "files"]);
    // Running it twice changes nothing more.
    expect(migrateNavigation(next.order, next.hidden).hidden).toEqual(next.hidden);
  });
});
