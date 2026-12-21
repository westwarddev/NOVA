import type { PowerResult, RemoteConfig } from "@nova/companion-protocol";
import { utf8 } from "@nova/companion-protocol/crypto";
import { openBox, sealBox } from "@nova/companion-protocol/remote";
import { describe, expect, it } from "vitest";
import {
  afterCheck,
  oneAtATime,
  acceptResults,
  countdownText,
  durationText,
  homeLine,
  initialView,
  parseInbox,
  parseRelayState,
  powerButtons,
  powerIntent,
  reduceRemote,
  RelayError,
  relayErrorFrom,
  relayErrorText,
  relayUrl,
  remoteFrom,
  remoteNotice,
  restoreRemote,
  RESTART_TIMEOUT_MS,
  type RemoteEvent,
  type RemoteView,
  type SavedRemote,
  STOP_SETTLE_MS,
  WAKE_HINT,
  WAKE_TIMEOUT_MS,
  wakeNote,
} from "./remote-logic";

const REMOTE: SavedRemote = { enabled: true, relay: "https://relay.example.org", mailbox: "0a1b2c3d", wake: { mac: "AA:BB:CC:DD:EE:FF", broadcast: ["192.168.178.255"] }, needsProof: true };

const result = (more: Partial<PowerResult> = {}): PowerResult => ({
  type: "power.result",
  id: "r1",
  ts: 0,
  replyTo: "c1",
  action: "status",
  ok: true,
  state: "online",
  message: "Dein PC ist an.",
  uptime: 3600,
  graceSeconds: 0,
  pcName: "Gaming-PC",
  ...more,
});

const run = (events: RemoteEvent[], start: RemoteView = initialView) => events.reduce(reduceRemote, start);

describe("power intents in the chat", () => {
  it("finds a shutdown", () => {
    for (const text of ["Fahr meinen PC herunter", "fahre den PC runter!", "PC ausschalten", "Schalte meinen Rechner aus", "Kannst du bitte meinen PC herunterfahren?", "Mach den PC aus", "Herunterfahren"]) {
      expect(powerIntent(text), text).toBe("shutdown");
    }
  });

  it("finds a restart, also where it starts like a start", () => {
    for (const text of ["Starte meinen PC neu", "starte den Rechner neu bitte", "Neustart", "PC neu starten", "Neustart vom PC", "mach meinen PC neu"]) {
      expect(powerIntent(text), text).toBe("restart");
    }
  });

  it("finds a status question", () => {
    for (const text of ["Ist mein PC noch an?", "ist mein PC an", "Läuft mein PC?", "läuft mein PC noch", "Ist der PC online?", "Status meines PCs"]) {
      expect(powerIntent(text), text).toBe("status");
    }
  });

  it("finds a wake", () => {
    for (const text of ["Fahr meinen PC hoch", "Starte meinen PC", "Weck meinen PC", "weck meinen PC auf", "Schalte meinen PC ein", "PC starten", "Starte meinen PC wieder"]) {
      expect(powerIntent(text), text).toBe("wake");
    }
  });

  it("leaves tasks for NOVA alone", () => {
    for (const text of [
      "Starte Spotify",
      "Starte Fortnite auf meinem PC",
      "Starte Steam auf dem PC",
      "Wie geht es meinem PC?",
      "Wie lange geht der Steam-Download noch?",
      "Fahr meinen PC herunter, wenn der Download fertig ist",
      "Schalte das Licht aus",
      "Starte",
      "",
      "Ist mein Download fertig?",
    ]) {
      expect(powerIntent(text), text).toBeNull();
    }
  });
});

describe("the PC's remote settings", () => {
  it("keeps only what the PC said, and checks a saved entry like a message", () => {
    const message: RemoteConfig = { type: "remote.config", id: "m1", ts: 1, ...REMOTE };
    const saved = remoteFrom(message);
    expect(saved).toEqual(REMOTE);
    expect(restoreRemote(JSON.parse(JSON.stringify(saved)))).toEqual(REMOTE);
    expect(restoreRemote({ ...REMOTE, relay: "http://relay.example.org" })).toBeNull();
    expect(restoreRemote({ ...REMOTE, wake: { mac: "nope", broadcast: [] } })).toBeNull();
    expect(restoreRemote(null)).toBeNull();
    expect(restoreRemote("x")).toBeNull();
  });

  it("explains what is missing on an older or unconfigured PC", () => {
    expect(remoteNotice(null)).toContain("NOVA 1.12.2");
    expect(remoteNotice({ ...REMOTE, enabled: false })).toContain("ausgeschaltet");
    expect(remoteNotice(REMOTE)).toBeNull();
  });
});

describe("the relay", () => {
  it("builds addresses, and only https ones", () => {
    expect(relayUrl("https://relay.example.org/", "/v1/remote/phone/inbox", { wait: 20 })).toBe("https://relay.example.org/v1/remote/phone/inbox?wait=20");
    expect(relayUrl("https://relay.example.org:8443", "v1/remote/phone/state")).toBe("https://relay.example.org:8443/v1/remote/phone/state");
    expect(() => relayUrl("http://relay.example.org", "/v1/remote/phone/send")).toThrow(RelayError);
    expect(() => relayUrl("https://evil.example.org/path", "/v1")).toThrow(RelayError);
  });

  it("shows the relay's own sentence, else one for the status", () => {
    expect(relayErrorText(409, { error: "Dein Weck-Helfer ist offline.", code: "helper-offline" })).toBe("Dein Weck-Helfer ist offline.");
    expect(relayErrorFrom(409, { error: "x", code: "no-helper" }).code).toBe("no-helper");
    expect(relayErrorText(429, null)).toContain("Warte");
    expect(relayErrorText(401, "")).toContain("abgelehnt");
    expect(relayErrorText(502, {})).toContain("502");
  });

  it("reads the state and the inbox, and nothing it doesn't understand", () => {
    expect(parseRelayState({ pc: { online: true, state: "stopping", lastSeen: 5 }, wake: { configured: true, online: false, lastSeen: null, last: { id: "w", ok: false, error: "kaputt", at: 1 } } })).toEqual({
      pc: { online: true, state: "stopping", lastSeen: 5 },
      wake: { configured: true, online: false, last: { ok: false, error: "kaputt" } },
    });
    expect(parseRelayState({ pc: { online: false, state: "online", lastSeen: null } })?.pc.state).toBe("offline");
    expect(parseRelayState({})).toBeNull();
    expect(parseInbox({ messages: [{ box: "abc", at: 1 }, { at: 2 }, "x"], pc: { online: true, state: "online", lastSeen: 1 } })).toEqual({ boxes: ["abc"], pc: { online: true, state: "online", lastSeen: 1 } });
    expect(parseInbox(null)).toEqual({ boxes: [], pc: null });
  });

  it("accepts only sealed answers to commands it waits for, each once", () => {
    const key = new Uint8Array(32).fill(7);
    const seal = (message: unknown, direction: "up" | "down" = "down", deviceId = "device-1") => sealBox(key, deviceId, direction, utf8(JSON.stringify(message)));
    const open = (box: string) => openBox(key, "device-1", "down", box);
    const boxes = [
      seal(result({ replyTo: "c1" })),
      seal(result({ replyTo: "c1", message: "noch einmal" })),
      seal(result({ replyTo: "other" })),
      seal(result({ replyTo: "c2" }), "up"),
      seal(result({ replyTo: "c2" }), "down", "device-2"),
      seal({ type: "status", id: "s", ts: 0 }),
      seal({ ...result({ replyTo: "c2" }), uptime: "lots" }),
      "not-a-box",
    ];
    const accepted = acceptResults(boxes, open, (id) => id === "c1" || id === "c2");
    expect(accepted).toHaveLength(1);
    expect(accepted[0]).toMatchObject({ replyTo: "c1", message: "Dein PC ist an." });
  });
});

describe("what the app says about the PC", () => {
  const t0 = 1_000_000_000;

  it("says online only after an answer, and how it answered", () => {
    const view = run([{ type: "check", at: t0 }]);
    expect(view.phase).toBe("checking");
    const answered = reduceRemote(view, { type: "result", at: t0, path: "relay", result: result({ uptime: 7200 }) });
    expect(answered).toMatchObject({ phase: "online", path: "relay", pcName: "Gaming-PC", bootedAt: t0 - 7_200_000 });
  });

  it("shows a shutdown only once the PC said yes, then offline when the relay says so", () => {
    const online = run([{ type: "seen", at: t0, path: "lan", state: "online" }]);
    const refused = reduceRemote(online, { type: "result", at: t0, path: "lan", result: result({ action: "shutdown", ok: false, message: "Abgelehnt." }) });
    expect(refused).toMatchObject({ phase: "online", note: "Abgelehnt." });

    const stopping = reduceRemote(online, { type: "result", at: t0, path: "lan", result: result({ action: "shutdown", state: "stopping", graceSeconds: 30, message: "Fährt in 30 s herunter." }) });
    expect(stopping).toMatchObject({ phase: "stopping", since: t0, until: t0 + 30_000, note: "Fährt in 30 s herunter." });
    // Still answering during the grace period: still stopping.
    expect(reduceRemote(stopping, { type: "seen", at: t0 + 10_000, path: "lan", state: "online" }).phase).toBe("stopping");
    // Silence alone, before grace + 20 s: not yet "offline".
    const quiet = reduceRemote(stopping, { type: "gone", at: t0 + 35_000, confirmed: false, reason: "" });
    expect(quiet).toMatchObject({ phase: "stopping", sawDown: true });
    expect(reduceRemote(stopping, { type: "gone", at: t0 + 35_000, confirmed: true, reason: "" }).phase).toBe("offline");
    expect(reduceRemote(quiet, { type: "tick", at: t0 + 30_000 + STOP_SETTLE_MS }).phase).toBe("offline");
  });

  it("goes back to online when the PC still answers long after the grace period, or calls it off", () => {
    const stopping = run([{ type: "result", at: t0, path: "lan", result: result({ action: "shutdown", state: "stopping", graceSeconds: 30 }) }]);
    const later = reduceRemote(stopping, { type: "seen", at: t0 + 30_000 + STOP_SETTLE_MS + 1, path: "lan", state: "online" });
    expect(later.phase).toBe("online");
    expect(later.note).toContain("abgebrochen");
    const aborted = reduceRemote(stopping, { type: "result", at: t0 + 5000, path: "lan", result: result({ action: "abort", message: "Herunterfahren abgebrochen." }) });
    expect(aborted).toMatchObject({ phase: "online", note: "Herunterfahren abgebrochen.", until: null });
  });

  it("doesn't take the relay's word for a PC that is back or never went", () => {
    const stopping = run([{ type: "result", at: t0, path: "lan", result: result({ action: "shutdown", state: "stopping", graceSeconds: 30 }) }]);
    const gone = reduceRemote(stopping, { type: "gone", at: t0 + 31_000, confirmed: false, reason: "" });
    expect(reduceRemote(gone, { type: "seen", at: t0 + 32_000, path: "relay", state: "online" }).phase).toBe("stopping");
    expect(reduceRemote(stopping, { type: "seen", at: t0 + 300_000, path: "relay", state: "online" }).phase).toBe("stopping");
    expect(reduceRemote(stopping, { type: "tick", at: t0 + 30_000 + RESTART_TIMEOUT_MS + 1 }).phase).toBe("failed");
    const restarting = run([{ type: "result", at: t0, path: "lan", result: result({ action: "restart", state: "restarting", graceSeconds: 10 }) }]);
    const down = reduceRemote(restarting, { type: "gone", at: t0 + 12_000, confirmed: true, reason: "" });
    expect(reduceRemote(down, { type: "seen", at: t0 + 13_000, path: "relay", state: "online" }).phase).toBe("restarting");
    expect(reduceRemote(down, { type: "seen", at: t0 + 90_000, path: "relay", state: "online" }).phase).toBe("online");
  });

  it("knows a restart happened from the uptime or from the PC going away", () => {
    const restarting = run([{ type: "result", at: t0, path: "lan", result: result({ action: "restart", state: "restarting", graceSeconds: 10, uptime: 50_000 }) }]);
    expect(restarting.phase).toBe("restarting");
    // The same Windows, still in the grace period.
    expect(reduceRemote(restarting, { type: "seen", at: t0 + 5000, path: "lan", state: "online" }).phase).toBe("restarting");
    // A fresh Windows: up for 20 s, 60 s after the order.
    const back = reduceRemote(restarting, { type: "result", at: t0 + 60_000, path: "relay", result: result({ uptime: 20 }) });
    expect(back).toMatchObject({ phase: "online", note: "Dein PC wurde neu gestartet." });
    const gone = reduceRemote(restarting, { type: "gone", at: t0 + 15_000, confirmed: true, reason: "" });
    expect(gone).toMatchObject({ phase: "restarting", sawDown: true });
    expect(reduceRemote(gone, { type: "seen", at: t0 + 70_000, path: "lan", state: "online" }).phase).toBe("online");
    const stuck = reduceRemote(gone, { type: "tick", at: t0 + 10_000 + RESTART_TIMEOUT_MS + 1 });
    expect(stuck.phase).toBe("failed");
  });

  it("waits for a woken PC, and explains what to check when it never answers", () => {
    const waking = run([{ type: "gone", at: t0, confirmed: true, reason: "" }, { type: "wakeSent", at: t0, note: "gesendet" }]);
    expect(waking).toMatchObject({ phase: "waking", until: t0 + WAKE_TIMEOUT_MS });
    expect(reduceRemote(waking, { type: "gone", at: t0 + 5000, confirmed: true, reason: "" }).phase).toBe("waking");
    expect(reduceRemote(waking, { type: "check", at: t0 + 5000 }).phase).toBe("waking");
    expect(reduceRemote(waking, { type: "seen", at: t0 + 40_000, path: "lan", state: "online" })).toMatchObject({ phase: "online", note: "Dein PC ist an." });
    const timedOut = reduceRemote(waking, { type: "tick", at: t0 + WAKE_TIMEOUT_MS + 1 });
    expect(timedOut).toMatchObject({ phase: "failed", hint: WAKE_HINT });
    expect(WAKE_HINT).toContain("BIOS/UEFI");
    expect(WAKE_HINT).toContain("Schnellstart");
    expect(WAKE_HINT).toContain("LAN-Kabel");
    expect(WAKE_HINT).toContain("Weck-Helfer");
  });

  it("says offline only with the relay's word, and failed with the reason otherwise", () => {
    expect(run([{ type: "gone", at: t0, confirmed: true, reason: "x" }]).phase).toBe("offline");
    expect(run([{ type: "gone", at: t0, confirmed: false, reason: "Kein Netz." }])).toMatchObject({ phase: "failed", note: "Kein Netz." });
    expect(run([{ type: "failed", at: t0, reason: "Das Relay ist nicht erreichbar." }])).toMatchObject({ phase: "failed", note: "Das Relay ist nicht erreichbar." });
  });

  it("shows a shutdown someone else started when the relay reports it", () => {
    const view = run([{ type: "seen", at: t0, path: "relay", state: "stopping" }]);
    expect(view).toMatchObject({ phase: "stopping", until: t0 });
  });
});

describe("buttons", () => {
  const t0 = 5_000_000;

  it("allows one thing at a time and nothing that contradicts the state", () => {
    const online = run([{ type: "seen", at: t0, path: "lan", state: "online" }]);
    expect(powerButtons(online, REMOTE, false, t0)).toEqual({ wake: false, shutdown: true, restart: true, abort: false, refresh: true });
    expect(powerButtons(online, REMOTE, true, t0)).toEqual({ wake: false, shutdown: false, restart: false, abort: false, refresh: false });
    expect(powerButtons(online, null, false, t0).shutdown).toBe(false);
    const offline = run([{ type: "gone", at: t0, confirmed: true, reason: "" }]);
    expect(powerButtons(offline, REMOTE, false, t0).wake).toBe(true);
    expect(powerButtons(offline, { ...REMOTE, wake: null, relay: null, mailbox: null }, false, t0).wake).toBe(false);
    const stopping = run([{ type: "result", at: t0, path: "lan", result: result({ state: "stopping", graceSeconds: 30, action: "shutdown" }) }]);
    expect(powerButtons(stopping, REMOTE, false, t0 + 1000).abort).toBe(true);
    expect(powerButtons(stopping, REMOTE, false, t0 + 1000).shutdown).toBe(false);
  });
});

describe("texts", () => {
  it("formats durations and countdowns", () => {
    expect(durationText(30_000)).toBe("unter einer Minute");
    expect(durationText(5 * 60_000)).toBe("5 Min.");
    expect(durationText(3 * 3_600_000 + 12 * 60_000)).toBe("3 Std. 12 Min.");
    expect(durationText(2 * 86_400_000 + 4 * 3_600_000)).toBe("2 Tg. 4 Std.");
    expect(countdownText(42_000, 0)).toBe("0:42");
    expect(countdownText(0, 5000)).toBe("0:00");
  });

  it("says what a wake did without claiming the PC started", () => {
    expect(wakeNote(6, false, [])).toBe("Weck-Signal im Heimnetz gesendet. Ob dein PC startet, zeigt erst seine Antwort.");
    expect(wakeNote(6, true, [])).toContain("im Heimnetz und über den Weck-Helfer");
    expect(wakeNote(0, true, ["Wake-on-LAN ist nicht verfügbar."])).toContain("nicht verfügbar");
  });

  it("puts the state on the start screen's card", () => {
    expect(homeLine(initialView, true, REMOTE)).toBe("PC online · im Heimnetz");
    expect(homeLine(initialView, false, null)).toContain("Fernsteuerung");
    expect(homeLine({ ...initialView, phase: "waking" }, false, REMOTE)).toBe("PC wird gestartet");
  });
});

describe("status checks (1.3.1 hotfix)", () => {
  it("runs again after a check that knew its answer at once", async () => {
    let runs = 0;
    const check = oneAtATime(async () => {
      runs += 1;
    });
    await check();
    await check();
    await check();
    expect(runs).toBe(3);
  });

  it("shares a running check and frees the slot after a failure", async () => {
    let runs = 0;
    let release: () => void = () => {};
    const check = oneAtATime(async () => {
      runs += 1;
      await new Promise<void>((resolve) => {
        release = resolve;
      });
    });
    const first = check();
    const second = check();
    expect(second).toBe(first);
    await Promise.resolve();
    release();
    await first;
    expect(runs).toBe(1);
    const failing = oneAtATime(async () => {
      runs += 1;
      throw new Error("weg");
    });
    await expect(failing()).rejects.toThrow("weg");
    await expect(failing()).rejects.toThrow("weg");
    expect(runs).toBe(3);
  });

  it("never leaves the screen at Prüfe after a check", () => {
    const checking = reduceRemote(initialView, { type: "check", at: 1 });
    expect(checking.phase).toBe("checking");
    expect(afterCheck(checking, 2, true, "").phase).toBe("online");
    const away = afterCheck(checking, 2, false, "Dein PC antwortet nicht.");
    expect(away.phase).toBe("failed");
    expect(away.note).toBe("Dein PC antwortet nicht.");
    const online = { ...checking, phase: "online" as const };
    expect(afterCheck(online, 2, false, "x")).toBe(online);
  });
});
