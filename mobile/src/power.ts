// Remote PC control (NOVA Companion 1.3, needs NOVA 1.12.2): start, shut down and restart
// the PC and ask whether it is on. At home over the app's one local connection
// (store.ts), away from home sealed through the user's NOVA-Relay, and "PC starten" with
// a Wake-on-LAN packet from this phone plus the wake helper behind the relay.
//
// What the screen says comes from remote-logic.ts (`reduceRemote`): only what the PC or
// the relay reported, never what the app merely sent.
//
// SECURITY: commands to the relay are sealed with keys from the pairing (remote.ts in the
// protocol package); the relay sees neither the command nor the answer. Shutdown and
// restart carry a fingerprint proof when the PC asks for one.

import type { PowerAction, PowerCommand, PowerResult } from "@nova/companion-protocol";
import { newId } from "@nova/companion-protocol/client";
import { utf8 } from "@nova/companion-protocol/crypto";
import { openBox, phoneAuthorization, powerProof, remoteKeys, type RemoteKeys, sealBox } from "@nova/companion-protocol/remote";
import { create } from "zustand";
import { sendMagicPacket } from "../modules/nova-bridge";
import { haptic } from "./haptics";
import {
  acceptResults,
  afterCheck,
  oneAtATime,
  canWake,
  fetchErrorText,
  hasRelay,
  initialView,
  isPending,
  needsFingerprint,
  parseInbox,
  parseRelayState,
  reduceRemote,
  RelayError,
  relayErrorFrom,
  type RelayPc,
  relayUrl,
  type RelayWake,
  type RemoteEvent,
  remoteNotice,
  type RemotePath,
  type RemoteView,
  type SavedRemote,
  STOP_SETTLE_MS,
  wakeNote,
} from "./remote-logic";
import { approvalKey, identity } from "./storage";
import { useCompanion } from "./store";
import { toast } from "./toast";

/** While a start or shutdown is pending: how often to look. */
const POLL_MS = 5000;
/** How long the relay may take to bring the PC's answer. */
const RELAY_REPLY_MS = 30_000;
const REQUEST_MS = 12_000;
const INBOX_WAIT_S = 20;
const INBOX_MS = (INBOX_WAIT_S + 10) * 1000;

export type PowerBusy = PowerAction | "wake" | null;

interface PowerStore {
  view: RemoteView;
  /** The command in flight; one at a time. */
  busy: PowerBusy;
  /** A status check is running. */
  checking: boolean;
  /** The relay's word on the wake helper in the home network, once asked. */
  helper: RelayWake | null;
  /** The remote screen is in front: only then does the app poll the relay. */
  setActive(active: boolean): void;
  check(): Promise<void>;
  run(action: "shutdown" | "restart" | "abort"): Promise<void>;
  wake(): Promise<void>;
}

interface Relay {
  base: string;
  auth: string;
  deviceId: string;
  up: Uint8Array;
  down: Uint8Array;
}

let active = false;
let ticker: ReturnType<typeof setInterval> | null = null;
let lastPoll = 0;
/** Whether the next check also asks the PC itself through the relay. */
let probeFull = false;
let polling = false;
let inbox: AbortController | null = null;
let keyCache: { deviceId: string; pcPub: string; keys: RemoteKeys } | null = null;
/** Commands sent through the relay that wait for their answer, by message id. */
const relayWaiters = new Map<string, (outcome: PowerResult | Error) => void>();

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

const errorMessage = (error: unknown) => (error instanceof Error && error.message ? error.message : "Etwas ist schiefgegangen.");

function dispatch(event: RemoteEvent): void {
  const { view } = usePower.getState();
  const next = reduceRemote(view, event);
  if (next !== view) usePower.setState({ view: next });
}

function unreachableText(remote: SavedRemote | null): string {
  const lead = "Dein PC antwortet im Heimnetz nicht: Er ist aus, oder dein Handy ist nicht im selben Netz.";
  return hasRelay(remote) ? lead : `${lead} Von unterwegs geht das nur, wenn am PC unter Einstellungen → Fernsteuerung NOVA-Relay eingerichtet ist.`;
}

function settleRelay(id: string, outcome: PowerResult | Error): void {
  const settle = relayWaiters.get(id);
  if (!settle) return;
  relayWaiters.delete(id);
  settle(outcome);
}

/** The relay's address and this phone's keys for it; `null` if the PC named no relay. */
async function relayContext(): Promise<Relay | null> {
  const { pc, remote } = useCompanion.getState();
  if (!pc || !hasRelay(remote)) return null;
  if (!keyCache || keyCache.deviceId !== pc.deviceId || keyCache.pcPub !== pc.pcPub) {
    const id = await identity(pc);
    if (!id) return null;
    keyCache = { deviceId: pc.deviceId, pcPub: pc.pcPub, keys: remoteKeys(id.deviceSecret, id.pcPub, pc.deviceId) };
  }
  const { keys } = keyCache;
  return { base: remote.relay, auth: phoneAuthorization(remote.mailbox, pc.deviceId, keys.token), deviceId: pc.deviceId, up: keys.up, down: keys.down };
}

async function relayRequest(relay: Relay, method: "GET" | "POST", path: string, options: { query?: Record<string, number>; body?: unknown; timeoutMs?: number; signal?: AbortSignal } = {}): Promise<unknown> {
  const url = relayUrl(relay.base, path, options.query);
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, options.timeoutMs ?? REQUEST_MS);
  const stop = () => controller.abort();
  options.signal?.addEventListener("abort", stop);
  try {
    let response: Response;
    try {
      response = await fetch(url, {
        method,
        headers: { Authorization: relay.auth, Accept: "application/json", ...(options.body === undefined ? {} : { "Content-Type": "application/json" }) },
        body: options.body === undefined ? undefined : JSON.stringify(options.body),
        signal: controller.signal,
      });
    } catch {
      throw new RelayError(0, fetchErrorText(timedOut));
    }
    let body: unknown = null;
    try {
      const text = await response.text();
      body = text ? JSON.parse(text) : null;
    } catch {
      body = null;
    }
    if (!response.ok) throw relayErrorFrom(response.status, body);
    return body;
  } finally {
    clearTimeout(timer);
    options.signal?.removeEventListener("abort", stop);
  }
}

/** What the relay knows about the PC. The local connection, when open, knows better. */
function observeRelay(pc: RelayPc): void {
  if (useCompanion.getState().connected()) return;
  if (pc.online) dispatch({ type: "seen", at: Date.now(), path: "relay", state: pc.state === "offline" ? "online" : pc.state });
  else dispatch({ type: "gone", at: Date.now(), confirmed: true, reason: "" });
}

const wantInbox = () => active || relayWaiters.size > 0;

/**
 * Long-polls the relay's inbox for the PC's answers while the remote screen is in front,
 * or while a command sent through the relay still waits. Never in the background.
 */
async function inboxLoop(): Promise<void> {
  if (polling) return;
  polling = true;
  let failures = 0;
  try {
    while (wantInbox()) {
      const relay = await relayContext();
      if (!relay) break;
      const started = Date.now();
      const controller = new AbortController();
      inbox = controller;
      try {
        const body = await relayRequest(relay, "GET", "/v1/remote/phone/inbox", { query: { wait: INBOX_WAIT_S }, timeoutMs: INBOX_MS, signal: controller.signal });
        failures = 0;
        const { boxes, pc } = parseInbox(body);
        for (const result of acceptResults(boxes, (box) => openBox(relay.down, relay.deviceId, "down", box), (id) => relayWaiters.has(id))) {
          // Away from home this is the only way to learn the PC's clock, which commands must carry.
          useCompanion.getState().learnClock(result.ts);
          settleRelay(result.replyTo, result);
        }
        if (pc && active) observeRelay(pc);
        // A relay that answers at once every time would otherwise be asked without pause.
        if (!boxes.length && Date.now() - started < 1000) await sleep(3000);
      } catch (error) {
        if (!wantInbox()) break;
        failures += 1;
        if (error instanceof RelayError && (error.status === 401 || error.status === 403)) {
          for (const id of [...relayWaiters.keys()]) settleRelay(id, error);
          if (active) dispatch({ type: "failed", at: Date.now(), reason: error.message });
          break;
        }
        await sleep(Math.min(30_000, 2000 * 2 ** (failures - 1)));
      } finally {
        if (inbox === controller) inbox = null;
      }
    }
  } finally {
    polling = false;
  }
}

/** Sends a command sealed through the relay and waits for the PC's sealed answer. */
async function relayCommand(relay: Relay, command: PowerCommand): Promise<PowerResult> {
  const answer = new Promise<PowerResult>((resolve, reject) => {
    const timer = setTimeout(() => settleRelay(command.id, new Error("Dein PC hat über das Relay nicht geantwortet. Ist er an und mit dem Internet verbunden?")), RELAY_REPLY_MS);
    relayWaiters.set(command.id, (outcome) => {
      clearTimeout(timer);
      if (outcome instanceof Error) reject(outcome);
      else resolve(outcome);
    });
  });
  // The caller awaits it; this only keeps an early refusal from counting as unhandled.
  answer.catch(() => {});
  void inboxLoop();
  try {
    await relayRequest(relay, "POST", "/v1/remote/phone/send", { body: { box: sealBox(relay.up, relay.deviceId, "up", utf8(JSON.stringify(command))) } });
  } catch (error) {
    settleRelay(command.id, error instanceof Error ? error : new Error(errorMessage(error)));
  }
  return answer;
}

/** A fresh command: new id, the PC's time, the fingerprint proof when there is a key. */
function powerCommand(action: PowerAction, key?: Uint8Array): PowerCommand {
  const id = newId();
  const ts = Date.now() + useCompanion.getState().clockOffset;
  return { type: "power.command", id, ts, action, ...(key ? { proof: powerProof(key, id, action, ts) } : {}) };
}

/** At home over the local connection, else through the relay. */
async function deliver(command: PowerCommand): Promise<{ result: PowerResult; path: RemotePath }> {
  const companion = useCompanion.getState();
  if (!companion.connected()) await companion.refresh();
  if (useCompanion.getState().connected()) return { result: await useCompanion.getState().sendPower(command), path: "lan" };
  const relay = await relayContext();
  if (relay) return { result: await relayCommand(relay, command), path: "relay" };
  throw new Error(unreachableText(useCompanion.getState().remote));
}

/** Asks the PC (or the relay about it) how it is. `full`: also its uptime through the relay. */
function probe(full: boolean): Promise<void> {
  probeFull ||= full;
  return probeOnce();
}

const probeOnce = oneAtATime(async () => {
  const full = probeFull;
  probeFull = false;
  usePower.setState({ checking: true });
  try {
    if (!useCompanion.getState().pc) return;
    if (!useCompanion.getState().connected()) await useCompanion.getState().refresh();
    const { remote } = useCompanion.getState();

    if (useCompanion.getState().connected()) {
      if (remote?.enabled) {
        try {
          const result = await useCompanion.getState().sendPower(powerCommand("status"));
          dispatch({ type: "result", at: Date.now(), path: "lan", result });
          return;
        } catch {
          // An older answer path or a dropped line: the connection itself still tells.
        }
      }
      if (useCompanion.getState().connected()) {
        dispatch({ type: "seen", at: Date.now(), path: "lan", state: "online" });
        return;
      }
    }

    const relay = await relayContext();
    if (!relay) {
      dispatch({ type: "gone", at: Date.now(), confirmed: false, reason: unreachableText(remote) });
      return;
    }
    let state: ReturnType<typeof parseRelayState>;
    try {
      state = parseRelayState(await relayRequest(relay, "GET", "/v1/remote/phone/state"));
    } catch (error) {
      dispatch({ type: "gone", at: Date.now(), confirmed: false, reason: `Weder im Heimnetz noch über das Relay erreichbar. ${errorMessage(error)}` });
      return;
    }
    if (!state) {
      dispatch({ type: "gone", at: Date.now(), confirmed: false, reason: "Das Relay hat unverständlich geantwortet. Ist NOVA-Relay auf dem neuesten Stand?" });
      return;
    }
    usePower.setState({ helper: state.wake });
    if (!state.pc.online) {
      dispatch({ type: "gone", at: Date.now(), confirmed: true, reason: "" });
      return;
    }
    dispatch({ type: "seen", at: Date.now(), path: "relay", state: state.pc.state === "offline" ? "online" : state.pc.state });
    // The relay saw it; the PC's own answer adds its name and uptime, tells a finished
    // restart, and whether a shutdown is still coming or was called off.
    const { phase, until } = usePower.getState().view;
    if (full || phase === "restarting" || (phase === "stopping" && until !== null && Date.now() > until + STOP_SETTLE_MS)) {
      try {
        const result = await relayCommand(relay, powerCommand("status"));
        dispatch({ type: "result", at: Date.now(), path: "relay", result });
      } catch {
        // The relay's word stands.
      }
    }
  } finally {
    usePower.setState({ checking: false });
  }
});

function startTicker(): void {
  ticker ??= setInterval(() => {
    const now = Date.now();
    dispatch({ type: "tick", at: now });
    if (isPending(usePower.getState().view.phase) && now - lastPoll >= POLL_MS) {
      lastPoll = now;
      void probe(false);
    }
  }, 1000);
}

function stopTicker(): void {
  if (ticker) clearInterval(ticker);
  ticker = null;
}

export const usePower = create<PowerStore>((set, get) => ({
  view: initialView,
  busy: null,
  checking: false,
  helper: null,

  setActive(on) {
    if (on === active) return;
    active = on;
    if (on) {
      startTicker();
      void inboxLoop();
      void get().check();
    } else {
      stopTicker();
      // Battery: the long poll ends with the screen, unless an answer is still due.
      if (!relayWaiters.size) inbox?.abort();
    }
  },

  async check() {
    dispatch({ type: "check", at: Date.now() });
    lastPoll = Date.now();
    try {
      await probe(true);
    } finally {
      // Safety net: a check never leaves the screen at "Prüfe …".
      const { view } = usePower.getState();
      const next = afterCheck(view, Date.now(), useCompanion.getState().connected(), unreachableText(useCompanion.getState().remote));
      if (next !== view) usePower.setState({ view: next });
    }
  },

  async run(action) {
    if (get().busy) return;
    const { pc, remote } = useCompanion.getState();
    if (!pc) return;
    const notice = remoteNotice(remote);
    if (notice) {
      toast(notice, { tone: "warning", durationMs: 6000 });
      return;
    }
    set({ busy: action });
    try {
      let key: Uint8Array | undefined;
      if (needsFingerprint(action, remote)) {
        // SECURITY: the key comes out of the Keystore only after the fingerprint or face check.
        const unlocked = await approvalKey();
        if ("missing" in unlocked) {
          haptic("warning");
          toast(
            unlocked.missing === "lost"
              ? "Der Schlüssel für Freigaben ist nicht mehr gültig, zum Beispiel weil sich die Fingerabdrücke auf deinem Handy geändert haben. Kopple dein Handy neu."
              : "Abgebrochen. Dein PC bleibt, wie er ist.",
            { tone: "warning", durationMs: 5000 },
          );
          return;
        }
        key = unlocked.key;
      }
      const { result, path } = await deliver(powerCommand(action, key));
      dispatch({ type: "result", at: Date.now(), path, result });
      haptic(result.ok ? "success" : "error");
      toast(result.message, { tone: result.ok ? "success" : "warning", durationMs: 5000 });
    } catch (error) {
      haptic("error");
      dispatch({ type: "failed", at: Date.now(), reason: errorMessage(error) });
    } finally {
      set({ busy: null });
    }
  },

  async wake() {
    if (get().busy) return;
    const { pc, remote } = useCompanion.getState();
    if (!pc) return;
    if (get().view.phase === "online" || useCompanion.getState().connected()) {
      toast("Dein PC ist schon an.");
      return;
    }
    if (!canWake(remote)) {
      toast(remoteNotice(remote) ?? "Für das Wecken fehlen die Angaben deines PCs. Öffne die App einmal im Heimnetz, während der PC läuft.", { tone: "warning", durationMs: 6000 });
      return;
    }
    set({ busy: "wake" });
    try {
      const problems: string[] = [];
      let packets = 0;
      if (remote?.wake) {
        try {
          packets = await sendMagicPacket(remote.wake.mac, remote.wake.broadcast);
        } catch (error) {
          problems.push(`Im Heimnetz: ${errorMessage(error)}`);
        }
      }
      let relayOk = false;
      const relay = await relayContext();
      if (relay) {
        try {
          await relayRequest(relay, "POST", "/v1/remote/phone/wake", { body: {} });
          relayOk = true;
        } catch (error) {
          problems.push(`Über das Relay: ${errorMessage(error)}`);
        }
      }
      if (!packets && !relayOk) {
        haptic("error");
        dispatch({ type: "failed", at: Date.now(), reason: problems.join(" ") || "Das Weck-Signal ließ sich nicht senden." });
        return;
      }
      haptic("success");
      dispatch({ type: "wakeSent", at: Date.now(), note: wakeNote(packets, relayOk, problems) });
      lastPoll = Date.now();
    } finally {
      set({ busy: null });
    }
  },
}));

// The local connection tells about the PC by itself; while the screen is open that counts.
useCompanion.subscribe((state, previous) => {
  if (state.pc?.deviceId !== previous.pc?.deviceId) {
    // Another PC (or none): nothing of the old one applies.
    keyCache = null;
    for (const id of [...relayWaiters.keys()]) settleRelay(id, new Error("Die Kopplung hat sich geändert."));
    usePower.setState({ view: initialView, helper: null });
    return;
  }
  if (!active) return;
  const up = state.link === "online" && state.status !== null;
  const wasUp = previous.link === "online" && previous.status !== null;
  if (up && !wasUp) dispatch({ type: "seen", at: Date.now(), path: "lan", state: "online" });
  else if (previous.link === "online" && state.link !== "online") {
    // The PC went away after it said yes to a shutdown or restart: that is the news.
    const phase = usePower.getState().view.phase;
    if (phase === "stopping" || phase === "restarting") dispatch({ type: "gone", at: Date.now(), confirmed: false, reason: "" });
    void probe(false);
  }
});
