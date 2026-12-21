import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DockWidget, DockWidgetSize } from "../../types";
import { forgetWidgetData } from "../runtime";
import {
  claudeWidget,
  dayStarts,
  discordWidget,
  diskSize,
  hoursMinutes,
  longTokens,
  normalizePhone,
  parseDiscordLink,
  playedWhen,
  playtime,
  sampleLibrary,
  sampleUsage,
  shortTokens,
  spanWords,
  steamWidget,
  whatsappWidget,
} from "./apps";

const wrap = (node: ReactNode) => <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{node}</QueryClientProvider>;
const widget = (kind: string, size: DockWidgetSize = "s"): DockWidget => ({ id: `${kind}-test`, kind, size, zone: "tail", index: 0, config: {} });
const props = (kind: string, size: DockWidgetSize, keyboard = vi.fn()) => ({ widget: widget(kind, size), config: {}, setConfig: () => {}, size, vertical: false, preview: true, keyboard, closeCard: () => {} });

afterEach(() => forgetWidgetData());

describe("the apps widgets' numbers", () => {
  it("say token counts short in a tile and in words in a card", () => {
    expect(shortTokens(0)).toBe("0");
    expect(shortTokens(950)).toBe("950");
    expect(shortTokens(1_240)).toBe("1,2k");
    expect(shortTokens(12_400)).toBe("12k");
    expect(shortTokens(999_700)).toBe("1M");
    expect(shortTokens(1_240_000)).toBe("1,2M");
    expect(shortTokens(104_853_303)).toBe("105M");
    expect(shortTokens(1_400_000_000)).toBe("1,4Mrd");
    expect(shortTokens(Number.NaN)).toBe("0");
    expect(longTokens(12_400)).toBe("12.400");
    expect(longTokens(450_000)).toBe("450 Tsd.");
    expect(longTokens(4_563_000)).toBe("4,56 Mio.");
    expect(longTokens(104_853_303)).toBe("104,9 Mio.");
    expect(longTokens(1_240_000_000)).toBe("1,24 Mrd.");
  });

  it("count down to the reset in hours and minutes", () => {
    expect(hoursMinutes(2 * 3_600_000 + 12.5 * 60_000)).toBe("2:13");
    expect(hoursMinutes(30_000)).toBe("0:01");
    expect(hoursMinutes(-5)).toBe("0:00");
    expect(spanWords(47 * 60_000)).toBe("47 Min.");
    expect(spanWords(2 * 3_600_000 + 13 * 60_000)).toBe("2 Std. 13 Min.");
    expect(spanWords(3 * 3_600_000)).toBe("3 Std.");
    expect(spanWords(0)).toBe("unter 1 Min.");
  });

  it("ask Rust for seven local midnights, today last", () => {
    const now = new Date(2026, 11, 14, 17, 30).getTime();
    const days = dayStarts(now);
    expect(days).toHaveLength(7);
    expect(days.at(-1)).toBe(new Date(2026, 11, 14).getTime());
    expect(days[0]).toBe(new Date(2026, 11, 8).getTime());
    expect(days.every((d, i) => i === 0 || d > days[i - 1]!)).toBe(true);
  });

  it("show a believable sample: a window that runs, sums that add up", () => {
    const now = Date.now();
    const usage = sampleUsage(now);
    expect(usage.window!.start).toBeLessThan(now);
    expect(usage.window!.end).toBeGreaterThan(now);
    expect(usage.window!.end - usage.window!.start).toBe(5 * 3_600_000);
    expect(usage.window!.models.reduce((s, m) => s + m.tokens, 0)).toBe(usage.window!.total);
    const parts = usage.window!.tokens;
    expect(Math.round(parts.input + parts.output + parts.cacheWrite + parts.cacheRead)).toBe(Math.round(usage.window!.total));
    expect(usage.days).toHaveLength(7);
  });
});

describe("WhatsApp", () => {
  it("takes numbers the way people type them, with the country code", () => {
    expect(normalizePhone("+49 170 1234567")).toEqual({ phone: "491701234567" });
    expect(normalizePhone("0049 (170) 123-45-67")).toEqual({ phone: "491701234567" });
    // The (0) a German number often carries isn't dialled with the country code.
    expect(normalizePhone("+49 (0)170 1234567")).toEqual({ phone: "491701234567" });
    expect(normalizePhone("43 664 1234567")).toEqual({ phone: "436641234567" });
    expect(normalizePhone("0170 1234567")).toHaveProperty("error");
    expect(normalizePhone("+49 170 12a")).toHaveProperty("error");
    expect(normalizePhone("+12345")).toHaveProperty("error");
    expect(normalizePhone("+1234567890123456")).toHaveProperty("error");
    expect(normalizePhone("   ")).toHaveProperty("error");
  });

  it("adds a favourite only with a valid number and takes the keyboard while typing", () => {
    const keyboard = vi.fn();
    const Card = whatsappWidget.Card!;
    const { unmount } = render(wrap(<Card {...props("whatsapp", "s", keyboard)} />));
    // The gallery shows sample favourites; "Bearbeiten" opens the form.
    expect(screen.getByText("Mama")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Bearbeiten" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Paul" } });
    fireEvent.change(screen.getByLabelText("Telefonnummer"), { target: { value: "0170 555" } });
    fireEvent.click(screen.getByRole("button", { name: "Favorit hinzufügen" }));
    expect(screen.getByText(/Mit Ländervorwahl bitte/)).toBeInTheDocument();
    // A picture never takes the keyboard.
    fireEvent.focus(screen.getByLabelText("Name"));
    expect(keyboard).not.toHaveBeenCalledWith(true);
    unmount();
  });
});

describe("Steam", () => {
  it("says when a game was played and for how long", () => {
    const now = new Date(2026, 11, 14, 18, 0).getTime();
    const at = (date: Date) => Math.round(date.getTime() / 1000);
    expect(playedWhen(null, now)).toBe("noch nie gespielt");
    expect(playedWhen(at(new Date(2026, 11, 14, 9)), now)).toBe("heute");
    expect(playedWhen(at(new Date(2026, 11, 13, 23)), now)).toBe("gestern");
    expect(playedWhen(at(new Date(2026, 11, 10, 12)), now)).toBe("vor 4 Tagen");
    expect(playedWhen(at(new Date(2026, 10, 20)), now)).toBe("vor 3 Wochen");
    expect(playedWhen(at(new Date(2026, 6, 1)), now)).toBe("vor 5 Monaten");
    expect(playedWhen(at(new Date(2024, 0, 1)), now)).toBe("vor über einem Jahr");
    expect(playtime(null)).toBeNull();
    expect(playtime(47)).toBe("47 Min.");
    expect(playtime(527)).toBe("8 Std. 47 Min.");
    expect(playtime(2606)).toBe("43 Std.");
    expect(diskSize(71_783_308_697)).toBe("71,8 GB");
    expect(diskSize(220_693_400)).toBe("221 MB");
    expect(diskSize(1_240_000_000_000)).toBe("1,2 TB");
  });

  it("shows the sample library played-last first", () => {
    const library = sampleLibrary(Date.now());
    const played = library.games.filter((g) => g.lastPlayed).map((g) => g.lastPlayed!);
    expect(played).toEqual([...played].sort((a, b) => b - a));
    expect(library.totalSize).toBe(library.games.reduce((s, g) => s + g.size, 0));
  });
});

describe("Discord", () => {
  it("understands the channel links Discord copies, and nothing else", () => {
    expect(parseDiscordLink("https://discord.com/channels/112233445566778899/998877665544332211")).toEqual({ server: "112233445566778899", channel: "998877665544332211" });
    expect(parseDiscordLink(" https://ptb.discord.com/channels/@me/998877665544332211 ")).toEqual({ server: "@me", channel: "998877665544332211" });
    expect(parseDiscordLink("https://discordapp.com/channels/112233445566778899/998877665544332211/123456789012345678")).toEqual({ server: "112233445566778899", channel: "998877665544332211" });
    expect(parseDiscordLink("https://discord.com/channels/112233445566778899")).toEqual({ server: "112233445566778899", channel: null });
    expect(parseDiscordLink("discord://-/channels/112233445566778899/998877665544332211")).toEqual({ server: "112233445566778899", channel: "998877665544332211" });
    expect(parseDiscordLink("https://evil.com/channels/1/2")).toBeNull();
    expect(parseDiscordLink("https://discord.com.evil.com/channels/112233445566778899")).toBeNull();
    expect(parseDiscordLink("https://discord.com/channels/abc/def")).toBeNull();
    expect(parseDiscordLink("")).toBeNull();
  });
});

describe("the apps widgets in a picture", () => {
  const all = [claudeWidget, whatsappWidget, steamWidget, discordWidget];

  it("are apps widgets with tiles in every size and a card", () => {
    expect(all.map((w) => w.kind)).toEqual(["claude", "whatsapp", "steam", "discord"]);
    for (const definition of all) {
      expect(definition.category).toBe("apps");
      expect(definition.sizes).toEqual(["s", "m", "l"]);
      expect(definition.cardWidth).toBeLessThanOrEqual(320);
      expect(definition.network).toBeUndefined();
    }
  });

  it("draw every tile and card with sample data", () => {
    for (const definition of all) {
      for (const size of ["s", "m", "l"] as const) {
        const Tile = definition.Tile;
        const { container, unmount } = render(wrap(<Tile {...props(definition.kind, size)} />));
        expect(container.querySelector(".nova-dock-tile")).not.toBeNull();
        // A picture puts no real buttons in a tile (it sits inside the drawer's own button).
        expect(container.querySelector("button")).toBeNull();
        unmount();
      }
      const Card = definition.Card!;
      const { container, unmount } = render(wrap(<Card {...props(definition.kind, "m")} />));
      expect(container.querySelector(".nova-w-card")).not.toBeNull();
      unmount();
    }
  });

  it("show the sample's content: the window, the favourites, the games, the channels", () => {
    const Claude = claudeWidget.Card!;
    const claude = render(wrap(<Claude {...props("claude", "m")} />));
    expect(screen.getByText(/Reset in \d:\d\d/)).toBeInTheDocument();
    expect(screen.getByText(/lokalen Claude-Code-Protokollen/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("radio", { name: "Projekte" }));
    expect(screen.getByText("Website")).toBeInTheDocument();
    claude.unmount();
    const Steam = steamWidget.Card!;
    const steam = render(wrap(<Steam {...props("steam", "m")} />));
    expect(screen.getAllByText("Sternenfahrer").length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: /Alle \(9\)/ }));
    expect(screen.getByText("Mondbasis")).toBeInTheDocument();
    steam.unmount();
    const Discord = discordWidget.Card!;
    const discord = render(wrap(<Discord {...props("discord", "m")} />));
    expect(screen.getByText("zocken-heute")).toBeInTheDocument();
    discord.unmount();
  });
});
