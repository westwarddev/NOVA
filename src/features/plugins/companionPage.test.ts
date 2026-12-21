import { act } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import css from "../../../plugins/companion/payload/companion.css?raw";
import js from "../../../plugins/companion/payload/companion.js?raw";
import html from "../../../plugins/companion/payload/index.html?raw";

// The page "Handy" of the plugin NOVA Companion, run the way NOVA runs it: it asks by
// message, and this file plays NOVA. The payload is plain HTML, CSS and JavaScript.

const phone = { id: "a", name: "<b>Handy</b> von Luca", platform: "android", pairedAt: Date.now(), lastSeen: null, connected: false };
const status = { enabled: true, listening: true, port: 48213, addresses: ["192.168.0.2"], error: null as string | null, keepScreenshots: false, allowlist: [] as object[], devices: [] as object[], pairRequest: null as object | null };
const network = { verdict: "ready", publicNetwork: false, privateNetwork: true, domainNetwork: false, rulePresent: true, blocksEverything: false, otherFirewall: null };
const spotify = { kind: "app", id: "spotify", name: "Spotify" };

let answers: Record<string, unknown>;
let calls: { method: string; params: unknown }[];
const $ = (id: string) => document.getElementById(id)!;
const called = (method: string) => calls.filter((call) => call.method === method).map((call) => call.params);
const settle = (ms = 0) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

async function open() {
  document.body.innerHTML = /<body>([\s\S]*)<\/body>/.exec(html)![1]!.replace(/<script[\s\S]*?<\/script>/, "");
  // Its own scope per test, as every frame has.
  new Function(js)();
  await settle();
}

describe("the page Handy", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("CSS", { escape: (text: string) => text });
    Element.prototype.scrollIntoView = vi.fn();
    calls = [];
    answers = { status, network, candidates: [spotify], app: { url: "https://example.org/app.apk", svg: "<svg/>" }, appRelease: { version: "9.9.9" }, log: [], pairStart: { svg: "<svg/>", expiresAt: Date.now() + 120_000 } };
    vi.spyOn(window, "postMessage").mockImplementation((message: { id?: number; method?: string; params?: unknown }) => {
      if (!message.method) return;
      calls.push({ method: message.method, params: message.params });
      const key = message.method.replace("companion.", "");
      const answer = key in answers ? answers[key] : answers.status;
      const reply = answer instanceof Error ? { error: answer.message } : { result: answer };
      queueMicrotask(() => window.dispatchEvent(new MessageEvent("message", { source: window, data: { nova: 1, id: message.id, ...reply } })));
    });
  });
  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    document.body.innerHTML = "";
    document.documentElement.removeAttribute("style");
  });

  it("has nothing NOVA's rules for plugin pages would block, and loads nothing from outside", () => {
    expect(html.match(/<script(?![^>]*\ssrc=)/g)).toBeNull();
    expect(html).not.toMatch(/\son[a-z]+=|javascript:/i);
    expect(html + css).not.toMatch(/(?:src|href)="https?:|url\(["']?https?:/);
    expect(js).not.toMatch(/innerHTML|insertAdjacentHTML|eval\(|fetch\(/);
  });

  it("carries the names the phone app quotes", () => {
    // mobile/app/pair.tsx, mobile/app/settings.tsx, mobile/src/hints.tsx, mobile/src/store.ts
    for (const name of ["<h1>Handy</h1>", ">Verbindung<", ">Code zeigen<", ">Netzwerk prüfen<", ">NOVA in der Firewall erlauben<", "So klappt die Verbindung"]) expect(html).toContain(name);
  });

  it("wears the design NOVA sends", async () => {
    await open();
    window.dispatchEvent(new MessageEvent("message", { source: window, data: { nova: 1, event: "theme", data: { accent: "#ff9a5c", surface: "#120d0b", radiusWidget: 22, reducedMotion: true } } }));
    const style = document.documentElement.style;
    expect([style.getPropertyValue("--accent"), style.getPropertyValue("--surface"), style.getPropertyValue("--radius-widget")]).toEqual(["#ff9a5c", "#120d0b", "22px"]);
    expect(document.documentElement.dataset.motion).toBe("reduced");
  });

  it("switches the connection on and starts looking at the network", async () => {
    answers.status = { ...status, enabled: false, listening: false };
    answers.configure = status;
    await open();
    expect($("hero-word").textContent).toBe("Aus");
    expect(called("companion.network")).toEqual([]);
    expect(($("pair") as HTMLButtonElement).disabled).toBe(true);
    $("hero-action").click();
    answers.status = status;
    await settle();
    expect(called("companion.configure")).toEqual([{ enabled: true }]);
    expect($("hero-word").textContent).toBe("Bereit");
    expect(called("companion.network")).toHaveLength(1);
  });

  it("shows a code, then who waits, then who came", async () => {
    await open();
    expect($("pair-card").hidden).toBe(false);
    $("pair").click();
    await settle(1000);
    expect(called("companion.pairStart")).toEqual([{}]);
    expect($("pairing").hidden).toBe(false);
    expect($("countdown").textContent).toMatch(/^Gilt noch 1:59/);

    answers.status = { ...status, pairRequest: { deviceName: "Pixel", platform: "android" } };
    await settle(2000);
    expect($("pair-wait").hidden).toBe(false);
    expect($("pair-wait-text").textContent).toContain("„Pixel“ wartet auf dein Ja im Fenster von NOVA");
    // The answer is NOVA's own window's business: the page has no way to give it.
    expect(js).not.toMatch(/pair_?decide/i);

    answers.status = { ...status, devices: [phone] };
    await settle(2000);
    expect($("paired").hidden).toBe(false);
    expect($("pair-card").hidden).toBe(true);
  });

  it("lets a code run out", async () => {
    await open();
    $("pair").click();
    await settle(121_000);
    expect($("pairing").hidden).toBe(true);
    expect($("countdown").textContent).toContain("abgelaufen");
  });

  it("removes a phone only after a second click, and shows names as plain text", async () => {
    answers.status = { ...status, devices: [phone] };
    await open();
    expect($("devices").querySelector("h3")!.textContent).toBe(phone.name);
    expect($("devices").querySelector("b")).toBeNull();
    const button = (text: string) => [...$("devices").querySelectorAll("button")].find((b) => b.textContent === text)!;
    button("Entfernen").click();
    expect(called("companion.revoke")).toEqual([]);
    button("Wirklich entfernen?").click();
    await settle();
    expect(called("companion.revoke")).toEqual([{ deviceId: "a" }]);
  });

  it("keeps the keyboard's place while the status comes in every two seconds", async () => {
    answers.status = { ...status, devices: [phone] };
    await open();
    const remove = $("devices").querySelector("button")!;
    remove.focus();
    await settle(6000);
    expect(called("companion.status").length).toBeGreaterThan(2);
    expect(document.activeElement).toBe(remove);
  });

  it("allows only apps and games NOVA found on this PC", async () => {
    await open();
    const input = $("allow-input") as HTMLInputElement;
    input.focus();
    input.value = "C:\\evil.exe";
    input.dispatchEvent(new Event("input"));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(called("companion.setAllowlist")).toEqual([]);
    expect($("allow-hint").textContent).toContain("keine App");
    input.value = "spot";
    input.dispatchEvent(new Event("input"));
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    await settle();
    expect(called("companion.setAllowlist")).toEqual([{ allowlist: [spotify] }]);
  });

  it("puts a blocked network right under the first card, with the way out", async () => {
    answers.network = { ...network, verdict: "blocked", rulePresent: false };
    await open();
    await settle();
    expect($("hero-word").textContent).toBe("Blockiert");
    expect($("hero").nextElementSibling).toBe($("network"));
    expect($("net-actions").hidden).toBe(false);
    expect(called("companion.allowFirewall")).toEqual([]);
  });

  it("says so when NOVA doesn't answer, and tries again on request", async () => {
    answers.status = new Error("NOVA hat nicht geantwortet.");
    await open();
    expect([$("page").hidden, $("dead").hidden, $("dead-text").textContent]).toEqual([true, false, "NOVA hat nicht geantwortet."]);
    answers.status = status;
    $("dead-retry").click();
    await settle();
    expect([$("page").hidden, $("dead").hidden]).toEqual([false, true]);
  });

  it("lists tasks in words, and clears only finished ones", async () => {
    answers.log = [{ id: "1", device: "Pixel", text: "Starte Spotify", state: "done", runAt: null, createdAt: Date.now(), finishedAt: Date.now(), result: null }];
    await open();
    $("log-toggle").click();
    await settle();
    expect($("log-list").textContent).toContain("Erledigt");
    expect($("log-clear").hidden).toBe(false);
    answers.log = [];
    $("log-clear").click();
    await settle();
    expect(called("companion.clearLog")).toEqual([{}]);
    expect($("log-list").textContent).toContain("Noch kein Auftrag");
  });
});
