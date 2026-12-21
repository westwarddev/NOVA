import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { useDashboard } from "@/features/dashboard/store";
import { DESIGN_KEY, useStartDesign } from "@/features/home/start/design";
import { START_DESIGNS } from "@/features/home/start/model";
import { defaultSettings, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { renderWithQuery } from "@/test/render";
import { useRecentSettings } from "./recent";
import SettingsPage, { SEARCHABLE } from "./SettingsPage";

beforeEach(() => {
  useSettings.setState(defaultSettings());
  useRecentSettings.setState({ recent: [] });
  useUi.setState({ settingsSection: "dashboard" });
  useStartDesign.setState({ design: "lounge" });
  useDashboard.setState({ editing: false });
});

describe("Startseite in Settings", () => {
  it("offers every Start design and keeps the choice where Start reads it", async () => {
    const user = userEvent.setup();
    renderWithQuery(<SettingsPage />);
    const group = await screen.findByRole("radiogroup", { name: "Startseite" });
    expect(within(group).getAllByRole("radio").map((radio) => radio.getAttribute("aria-label"))).toEqual(START_DESIGNS.map((design) => design.label));
    expect(within(group).getByRole("radio", { name: "Lounge" })).toBeChecked();

    await user.click(within(group).getByRole("radio", { name: "Karussell" }));
    expect(useStartDesign.getState().design).toBe("karussell");
    expect(localStorage.getItem(DESIGN_KEY)).toBe("karussell");
    expect(within(group).getByRole("radio", { name: "Karussell" })).toBeChecked();
    // "Zuletzt geändert" on the Settings home knows it too.
    expect(useRecentSettings.getState().recent[0]).toMatchObject({ section: "dashboard", label: "Startseite" });
  });

  it("is found by Settings' search, also by a design's name", () => {
    const entry = SEARCHABLE.find((item) => item.label === "Startseite");
    expect(entry).toMatchObject({ section: "dashboard" });
    for (const design of START_DESIGNS) expect(entry!.words).toContain(design.label.toLowerCase());
  });
});
