import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/lib/native", () => ({ isDesktop: () => true, callNative: vi.fn(async () => null) }));
vi.mock("./wake", () => ({ outputDevice: vi.fn(async () => ({ name: "Lautsprecher (fifine Microphone)", headphones: false })) }));

const { BargeInSetting } = await import("./BargeInSetting");
const PREFS: import("./types").AgentPrefs = { provider: null, models: {}, effort: "medium", monthlyLimitUsd: null, speakReplies: false, voice: "", speechRate: 1, speechVolume: 1, language: "de-DE", keepListening: true, autoMode: false, memory: true };

function show(update = vi.fn(), prefs = PREFS) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <BargeInSetting prefs={prefs} update={update} />
    </QueryClientProvider>,
  );
  return update;
}

describe("Settings: talking over NOVA", () => {
  it("offers headphones, always and off, headphones first", () => {
    const update = show();
    expect(screen.getByRole("radio", { name: "Mit Kopfhörern" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("radio", { name: "Aus" }));
    expect(update).toHaveBeenCalledWith({ bargeIn: "off" });
  });

  it("lets the user say that headphones hang on an output Windows calls speakers", async () => {
    const update = show();
    const worn = await screen.findByRole("switch", { name: "Daran hängen Kopfhörer" });
    expect(screen.getByText(/hört es beim Sprechen nicht zu/)).toBeTruthy();
    fireEvent.click(worn);
    expect(update).toHaveBeenCalledWith({ wornOutputs: ["Lautsprecher (fifine Microphone)"] });
  });
});
