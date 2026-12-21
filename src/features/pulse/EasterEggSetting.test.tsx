import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useNotifications } from "@/features/notifications/store";
import { searchSettings } from "@/features/settings/SettingsPage";
import * as native from "@/lib/native";
import { renderWithQuery } from "@/test/render";
import { EasterEggSetting } from "./EasterEggSetting";

/** Answers like the desktop app: it knows whether the Easter egg is on and takes a new answer. */
function desktop(enabled: boolean) {
  vi.spyOn(native, "isDesktop").mockReturnValue(true);
  return vi.spyOn(native, "callNative").mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === "pulse_get_enabled") return enabled;
    if (command === "pulse_set_enabled") return args?.enabled;
    throw new Error(`unexpected ${command}`);
  });
}

describe("the Easter egg's switch", () => {
  beforeEach(() => useNotifications.setState({ items: [], toasts: [] }));

  it("shows what the desktop app says", async () => {
    desktop(true);
    renderWithQuery(<EasterEggSetting />);
    expect(await screen.findByRole("switch", { name: "Easter Egg" })).toBeChecked();
  });

  it("switches it off and on again", async () => {
    const calls = desktop(true);
    renderWithQuery(<EasterEggSetting />);

    await userEvent.click(await screen.findByRole("switch", { name: "Easter Egg" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Easter Egg" })).not.toBeChecked());
    expect(calls).toHaveBeenCalledWith("pulse_set_enabled", { enabled: false });

    await userEvent.click(screen.getByRole("switch", { name: "Easter Egg" }));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Easter Egg" })).toBeChecked());
    expect(calls).toHaveBeenLastCalledWith("pulse_set_enabled", { enabled: true });
  });

  it("shows what the desktop app answered, not what was clicked", async () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockImplementation(async (command: string) => command === "pulse_get_enabled");
    renderWithQuery(<EasterEggSetting />);

    await userEvent.click(await screen.findByRole("switch", { name: "Easter Egg" }));
    // The app said "still off" to the set command (false): the switch follows the app.
    await waitFor(() => expect(screen.getByRole("switch", { name: "Easter Egg" })).not.toBeChecked());
  });

  it("says so when switching failed and stays as it was", async () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockImplementation(async (command: string) => {
      if (command === "pulse_get_enabled") return true;
      throw new Error("nope");
    });
    renderWithQuery(<EasterEggSetting />);

    await userEvent.click(await screen.findByRole("switch", { name: "Easter Egg" }));
    await waitFor(() => expect(useNotifications.getState().items[0]).toMatchObject({ title: "Das Easter Egg ließ sich nicht umschalten", kind: "error" }));
    expect(screen.getByRole("switch", { name: "Easter Egg" })).toBeChecked();
    expect(screen.getByRole("switch", { name: "Easter Egg" })).toBeEnabled();
  });

  it("isn't there in the browser, where NOVA has no Easter egg", async () => {
    const calls = vi.spyOn(native, "callNative");
    const { container } = renderWithQuery(<EasterEggSetting />);
    await new Promise((done) => setTimeout(done, 20));
    expect(container).toBeEmptyDOMElement();
    expect(calls).not.toHaveBeenCalled();
  });

  it("isn't there in a NOVA that doesn't know the question", async () => {
    vi.spyOn(native, "isDesktop").mockReturnValue(true);
    vi.spyOn(native, "callNative").mockRejectedValue(new Error("unknown command"));
    const { container } = renderWithQuery(<EasterEggSetting />);
    await new Promise((done) => setTimeout(done, 20));
    expect(container).toBeEmptyDOMElement();
  });

  it("gives nothing away", async () => {
    desktop(true);
    const { container } = renderWithQuery(<EasterEggSetting />);
    await screen.findByRole("switch", { name: "Easter Egg" });
    const said = container.textContent!.toLowerCase();
    for (const hint of ["bass", "musik", "ton", "taste", "desktop", "zacken", "sound", "puls", "pulse", "viermal", "drück"]) {
      expect(said.split(/[^\p{L}]+/u), hint).not.toContain(hint);
    }
    expect(said).toContain("easter egg");
  });

  it("is found by the search in Settings, under names people would try", () => {
    for (const term of ["easter", "Easter Egg", "osterei", "versteckt", "geheim"]) {
      expect(searchSettings(term).map((setting) => setting.label), term).toContain("Easter Egg");
    }
  });
});
