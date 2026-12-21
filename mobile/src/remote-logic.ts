// Remote PC control (NOVA Companion 1.3, NOVA 1.12.2) as pure functions: what a chat
// message asks for, what the app may say about the PC, the relay's addresses and its
// errors in the app's words. Tested in remote-logic.test.ts; nothing here touches React
// Native, Expo or the network.
//
// The rule behind every state: the app never claims more than the PC (or the relay on its
// behalf) said. "PC online" needs an answer, "wird heruntergefahren" needs the PC's yes,
// "offline" after a shutdown needs the relay's word or a long silence.

import type { PowerAction, PowerResult, PowerState, RemoteConfig } from "@nova/companion-protocol";
import { parsePcMessage } from "@nova/companion-protocol";
import { fromUtf8 } from "@nova/companion-protocol/crypto";

// ---------------------------------------------------------------------------
// What a chat message asks for
// ---------------------------------------------------------------------------

export type PowerIntent = "shutdown" | "restart" | "status" | "wake";

/** Words that change nothing about the request: "kannst du bitte mal …", "… noch an?". */
const FILLER = new Set([
  "bitte",
  "mal",
  "jetzt",
  "sofort",
  "gleich",
  "schnell",
  "einfach",
  "doch",
  "noch",
  "wieder",
  "endlich",
  "gerade",
  "grad",
  "aktuell",
  "momentan",
  "eigentlich",
  "nova",
  "hey",
  "hallo",
  "hi",
  "kannst",
  "könntest",
  "würdest",
  "kann",
  "du",
  "ich",
  "danke",
]);

const PC = "(?:(?:mein|meinen|meinem|meines|meiner|den|der|dem|des|unser|unseren|unserem)\\s)?(?:pc|pcs|rechner|rechners|computer|computers)";

const PATTERNS: readonly (readonly [PowerIntent, RegExp])[] = [
  // Restart first: "starte meinen PC neu" also starts with "starte meinen PC".
  ["restart", new RegExp(`^(?:starte?|mach|mache) ${PC} neu$`)],
  ["restart", new RegExp(`^${PC} (?:neu starten|neustarten|rebooten)$`)],
  ["restart", new RegExp(`^(?:neustart|neu starten|neustarten|reboot|rebooten)(?: (?:(?:vom|von|für) )?${PC})?$`)],
  ["shutdown", new RegExp(`^(?:fahr|fahre) ${PC} (?:herunter|runter)$`)],
  ["shutdown", new RegExp(`^(?:schalt|schalte|mach|mache) ${PC} (?:aus|ab)$`)],
  ["shutdown", new RegExp(`^${PC} (?:herunterfahren|runterfahren|ausschalten|abschalten|ausmachen|aus)$`)],
  ["shutdown", new RegExp(`^(?:herunterfahren|runterfahren|ausschalten|shutdown|shut down)$`)],
  ["wake", new RegExp(`^(?:fahr|fahre) ${PC} hoch$`)],
  ["wake", new RegExp(`^(?:starte?|weck|wecke) ${PC}(?: auf)?$`)],
  ["wake", new RegExp(`^(?:schalt|schalte|mach|mache) ${PC} (?:an|ein)$`)],
  ["wake", new RegExp(`^${PC} (?:starten|hochfahren|einschalten|anschalten|anmachen|aufwecken|wecken)$`)],
  ["status", new RegExp(`^(?:ist|is) ${PC} (?:an|aus|online|offline|eingeschaltet|ausgeschaltet|hochgefahren|wach|erreichbar)$`)],
  ["status", new RegExp(`^(?:läuft|laeuft) ${PC}$`)],
  ["status", new RegExp(`^(?:status|zustand) (?:(?:von|vom) )?${PC}$`)],
  ["status", new RegExp(`^${PC} status$`)],
];

/**
 * Whether a chat message only asks to switch the PC on or off, restart it, or whether it
 * is on. Anything longer or about something else stays a task for NOVA: "starte Spotify",
 * "starte Fortnite auf meinem PC", "Wie geht es meinem PC?".
 */
export function powerIntent(text: string): PowerIntent | null {
  if (text.length > 120) return null;
  const words = text
    .toLowerCase()
    .replace(/[’']s?\b/g, "")
    // Spelled out instead of \p{L}: Hermes' regular expressions are older than the engines' in Node.
    .replace(/[^a-z0-9äöüß\s]/g, " ")
    .split(/\s+/)
    .filter((word) => word && !FILLER.has(word));
  const plain = words.join(" ");
  if (!plain) return null;
  for (const [intent, pattern] of PATTERNS) if (pattern.test(plain)) return intent;
  return null;
}

// ---------------------------------------------------------------------------
// The PC's remote settings, kept on the phone for when the PC is off
// ---------------------------------------------------------------------------

export type SavedRemote = Omit<RemoteConfig, "type" | "id" | "ts">;

export function remoteFrom(message: RemoteConfig): SavedRemote {
  const { enabled, relay, mailbox, wake, needsProof } = message;
  return { enabled, relay, mailbox, wake, needsProof };
}

/** A saved entry back, checked like the PC's message; `null` if it is damaged. */
export function restoreRemote(raw: unknown): SavedRemote | null {
  if (typeof raw !== "object" || raw === null) return null;
  const parsed = parsePcMessage({ ...(raw as Record<string, unknown>), type: "remote.config", id: "saved", ts: 0 });
  return parsed.ok && parsed.value.type === "remote.config" ? remoteFrom(parsed.value) : null;
}

/** The relay can carry commands: the PC named one and its mailbox. */
export function hasRelay(remote: SavedRemote | null): remote is SavedRemote & { relay: string; mailbox: string } {
  return Boolean(remote?.enabled && remote.relay && remote.mailbox);
}

/** Something can wake the PC: a magic packet from here, or the wake helper through the relay. */
export function canWake(remote: SavedRemote | null): boolean {
  return Boolean(remote?.wake) || hasRelay(remote);
}

export const ENABLE_HINT = "Am PC unter Einstellungen → Fernsteuerung einschalten (NOVA 1.12.2).";

/** Why remote control can't be used yet; `null` once the PC switched it on. */
export function remoteNotice(remote: SavedRemote | null): string | null {
  if (!remote) return `${ENABLE_HINT} Danach einmal die App im Heimnetz öffnen, während der PC läuft.`;
  if (!remote.enabled) return `Die Fernsteuerung ist am PC ausgeschaltet. ${ENABLE_HINT}`;
  return null;
}

// ---------------------------------------------------------------------------
// The relay
// ---------------------------------------------------------------------------

/** SECURITY: the phone's relay token only ever goes to an https address. */
export function relayUrl(relay: string, path: string, query: Record<string, string | number> = {}): string {
  const base = relay.trim().replace(/\/+$/, "");
  if (!/^https:\/\/[A-Za-z0-9.-]+(:\d{1,5})?$/.test(base)) throw new RelayError(0, "Die Relay-Adresse deines PCs ist ungültig. Öffne die App einmal im Heimnetz.");
  const search = Object.entries(query)
    .map(([key, value]) => `${encodeURIComponent(key)}=${encodeURIComponent(String(value))}`)
    .join("&");
  return `${base}${path.startsWith("/") ? path : `/${path}`}${search ? `?${search}` : ""}`;
}

/** A relay answer that wasn't a success, with a German sentence for the screen. */
export class RelayError extends Error {
  constructor(
    readonly status: number,
    message: string,
    readonly code: string | null = null,
  ) {
    super(message);
    this.name = "RelayError";
  }
}

function field(value: unknown, name: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[name] : undefined;
}

/** The relay's own sentence when it sent one, else one for the status code. */
export function relayErrorText(status: number, body: unknown): string {
  const said = field(body, "error");
  if (typeof said === "string" && said.trim()) return said.trim().slice(0, 300);
  if (status === 401 || status === 403) return "Das Relay hat dieses Handy abgelehnt. Öffne die App einmal im Heimnetz, damit dein PC es dort wieder einträgt.";
  if (status === 404) return "Das Relay kennt diesen Weg nicht. Ist NOVA-Relay auf dem neuesten Stand?";
  if (status === 409) return "Zum Wecken fehlt ein Weck-Helfer im Heimnetz.";
  if (status === 429) return "Zu viele Versuche kurz hintereinander. Warte einen Moment.";
  if (status >= 500) return `Das Relay hat gerade ein Problem (Fehler ${status}).`;
  return `Das Relay hat mit Fehler ${status} geantwortet.`;
}

export function relayErrorFrom(status: number, body: unknown): RelayError {
  const code = field(body, "code");
  return new RelayError(status, relayErrorText(status, body), typeof code === "string" ? code : null);
}

/** A request that never got an answer. */
export function fetchErrorText(timedOut: boolean): string {
  return timedOut ? "Das Relay hat nicht rechtzeitig geantwortet." : "Das Relay ist nicht erreichbar. Hat dein Handy gerade Internet?";
}

export interface RelayPc {
  online: boolean;
  state: PowerState | "offline";
  lastSeen: number | null;
}

export interface RelayWake {
  /** A wake helper is set up in the home network. */
  configured: boolean;
  /** It is connected to the relay right now. */
  online: boolean;
  last: { ok: boolean; error: string | null } | null;
}

const RELAY_STATES = ["online", "stopping", "restarting", "offline"] as const;

function time(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  if (typeof value === "string") {
    const parsed = Date.parse(value);
    return Number.isNaN(parsed) ? null : parsed;
  }
  return null;
}

export function parseRelayPc(value: unknown): RelayPc | null {
  const online = field(value, "online");
  const state = field(value, "state");
  if (typeof online !== "boolean") return null;
  const known = RELAY_STATES.find((each) => each === state);
  // Offline is offline, whatever the last state said.
  return { online, state: online ? (known ?? "online") : "offline", lastSeen: time(field(value, "lastSeen")) };
}

export function parseRelayWake(value: unknown): RelayWake | null {
  const configured = field(value, "configured");
  if (typeof configured !== "boolean") return null;
  const last = field(value, "last");
  const ok = field(last, "ok");
  const error = field(last, "error");
  return {
    configured,
    online: field(value, "online") === true,
    last: typeof ok === "boolean" ? { ok, error: typeof error === "string" ? error.slice(0, 300) : null } : null,
  };
}

/** GET /v1/remote/phone/state */
export function parseRelayState(value: unknown): { pc: RelayPc; wake: RelayWake | null } | null {
  const pc = parseRelayPc(field(value, "pc"));
  return pc ? { pc, wake: parseRelayWake(field(value, "wake")) } : null;
}

/** GET /v1/remote/phone/inbox */
export function parseInbox(value: unknown): { boxes: string[]; pc: RelayPc | null } {
  const messages = field(value, "messages");
  const boxes = Array.isArray(messages) ? messages.map((m) => field(m, "box")).filter((box): box is string => typeof box === "string") : [];
  return { boxes, pc: parseRelayPc(field(value, "pc")) };
}

/**
 * The answers among the relay's boxes: opened (only boxes sealed for this phone, PC to
 * phone, open), checked like a message on the local connection, and only `power.result`s
 * for commands this phone still waits for. Everything else is dropped silently, a
 * repeated answer included.
 */
export function acceptResults(boxes: readonly string[], open: (box: string) => Uint8Array, waiting: (id: string) => boolean): PowerResult[] {
  const results: PowerResult[] = [];
  const seen = new Set<string>();
  for (const box of boxes) {
    try {
      const parsed = parsePcMessage(JSON.parse(fromUtf8(open(box))));
      if (!parsed.ok || parsed.value.type !== "power.result") continue;
      const result = parsed.value;
      if (seen.has(result.replyTo) || !waiting(result.replyTo)) continue;
      seen.add(result.replyTo);
      results.push(result);
    } catch {
      // Not for this phone, damaged, or not JSON.
    }
  }
  return results;
}

// ---------------------------------------------------------------------------
// What the app says about the PC
// ---------------------------------------------------------------------------

export type RemotePhase = "checking" | "online" | "offline" | "waking" | "stopping" | "restarting" | "failed";
export type RemotePath = "lan" | "relay";

export interface RemoteView {
  phase: RemotePhase;
  /** How the PC answered last. */
  path: RemotePath | null;
  pcName: string | null;
  /** When Windows started, by this phone's clock (from the PC's uptime). */
  bootedAt: number | null;
  /** waking: when the wake signal went out. stopping/restarting: when the PC said yes. */
  since: number | null;
  /** waking: when the app gives up. stopping/restarting: when Windows acts. */
  until: number | null;
  /** The PC stopped answering after it said yes to a shutdown or restart. */
  sawDown: boolean;
  /** One sentence under the state: what happened, or why it failed. */
  note: string | null;
  /** After a wake that didn't work: what to check. */
  hint: string | null;
}

export type RemoteEvent =
  /** The user asked for the state; a pending start or shutdown stays. */
  | { type: "check"; at: number }
  /** The PC answered a `power.command`. */
  | { type: "result"; at: number; path: RemotePath; result: PowerResult }
  /** The PC answered something else: a status on the local connection, or the relay saw it. */
  | { type: "seen"; at: number; path: RemotePath; state: PowerState }
  /** Neither path reached the PC. `confirmed`: the relay says it is offline. */
  | { type: "gone"; at: number; confirmed: boolean; reason: string }
  | { type: "wakeSent"; at: number; note: string }
  /** A command or check failed before the PC could answer. */
  | { type: "failed"; at: number; reason: string }
  | { type: "tick"; at: number };

/** How long a started PC may take to answer. */
export const WAKE_TIMEOUT_MS = 180_000;
/** After the grace period: how long Windows may still answer while it shuts down. */
export const STOP_SETTLE_MS = 20_000;
/** After the grace period: how long a restart may take. */
export const RESTART_TIMEOUT_MS = 180_000;

export const WAKE_HINT = [
  "Wake-on-LAN im BIOS/UEFI einschalten (oft „Wake on LAN“, „Power on by PCI-E“ oder „Resume by LAN“).",
  "Am Netzwerkadapter in Windows „Wake on Magic Packet“ aktivieren (Geräte-Manager → Netzwerkadapter → Eigenschaften → Erweitert und Energieverwaltung).",
  "Den Schnellstart in Windows ausschalten (Systemsteuerung → Energieoptionen → Auswahl der Netzschalterfunktion).",
  "Den PC per LAN-Kabel anschließen: über WLAN wacht kaum ein PC auf.",
  "Von unterwegs braucht es einen Weck-Helfer im Heimnetz, der das Signal für dich sendet.",
].join("\n");

export const initialView: RemoteView = { phase: "checking", path: null, pcName: null, bootedAt: null, since: null, until: null, sawDown: false, note: null, hint: null };

const PENDING: readonly RemotePhase[] = ["waking", "stopping", "restarting"];

/**
 * Runs `task` at most once at a time: a call while it runs gets the running one. The slot is
 * freed only after the promise was handed out, also when `task` finished without waiting for
 * anything. (1.3.0 freed it inside the task: a check that knew its answer at once left a
 * finished promise in the slot for good, and "Status aktualisieren" stayed at "Prüfe …".)
 */
export function oneAtATime(task: () => Promise<void>): () => Promise<void> {
  let running: Promise<void> | null = null;
  return () => {
    if (running) return running;
    const started = (async () => {
      // A microtask first, so even a task that never waits finishes after `running` is set.
      await Promise.resolve();
      await task();
    })();
    const current = started.finally(() => {
      if (running === current) running = null;
    });
    running = current;
    return current;
  };
}

/** After a status check: what the screen shows if the check didn't say anything itself. */
export function afterCheck(view: RemoteView, at: number, connected: boolean, reason: string): RemoteView {
  if (view.phase !== "checking") return view;
  return connected ? reduceRemote(view, { type: "seen", at, path: "lan", state: "online" }) : reduceRemote(view, { type: "gone", at, confirmed: false, reason });
}

export function isPending(phase: RemotePhase): boolean {
  return PENDING.includes(phase);
}

function online(view: RemoteView, note: string | null): RemoteView {
  return { ...view, phase: "online", since: null, until: null, sawDown: false, note, hint: null };
}

/** The PC said it is on and plans nothing: what that means for what the app waited for. */
function settleOnline(view: RemoteView, at: number, bootedAt: number | null, said: string | null): RemoteView {
  const rebooted = bootedAt !== null && view.since !== null && bootedAt > view.since;
  switch (view.phase) {
    case "waking":
      return online(view, "Dein PC ist an.");
    case "restarting":
      if (rebooted || view.sawDown) return online(view, "Dein PC wurde neu gestartet.");
      // Still the same Windows: the restart hasn't happened yet, or it was called off.
      return said !== null || (view.until !== null && at > view.until + STOP_SETTLE_MS) ? online(view, said ?? "Dein PC läuft noch, der Neustart wurde wohl abgebrochen.") : view;
    case "stopping":
      if (rebooted || view.sawDown) return online(view, "Dein PC ist wieder an.");
      return said !== null || (view.until !== null && at > view.until + STOP_SETTLE_MS) ? online(view, said ?? "Dein PC läuft noch, das Herunterfahren wurde wohl abgebrochen.") : view;
    default:
      return online(view, view.phase === "online" ? view.note : null);
  }
}

export function reduceRemote(view: RemoteView, event: RemoteEvent): RemoteView {
  switch (event.type) {
    case "check":
      return isPending(view.phase) ? view : { ...view, phase: "checking", note: null, hint: null };

    case "result": {
      const { result, at, path } = event;
      const bootedAt = at - result.uptime * 1000;
      const known = { ...view, path, pcName: result.pcName || view.pcName, bootedAt };
      if (result.state === "stopping" || result.state === "restarting") {
        // The PC plans it (asked now, earlier, or by someone at the PC): its word counts.
        const same = view.phase === result.state;
        return { ...known, phase: result.state, since: same ? view.since : at, until: at + result.graceSeconds * 1000, sawDown: false, note: same ? view.note : result.message, hint: null };
      }
      // The PC is on and plans nothing. It says so itself, so a planned shutdown is off.
      if (!result.ok) return isPending(view.phase) ? { ...known, note: result.message } : online(known, result.message);
      const said = result.action === "abort" ? result.message : view.phase === "waking" ? null : isPending(view.phase) ? result.message : null;
      return settleOnline(known, at, bootedAt, said);
    }

    case "seen": {
      const known = { ...view, path: event.path };
      if (event.state === "stopping" || event.state === "restarting") {
        if (view.phase === event.state) return known;
        return { ...known, phase: event.state, since: event.at, until: event.at, sawDown: false, note: null, hint: null };
      }
      if (event.path === "relay" && (view.phase === "stopping" || view.phase === "restarting")) {
        // The relay's "online" may be older than the PC's last breath: it ends a restart only
        // after the PC was seen gone and a restart's worth of time passed, a shutdown never.
        const back = view.phase === "restarting" && view.sawDown && view.until !== null && event.at > view.until + STOP_SETTLE_MS;
        return back ? online(known, "Dein PC wurde neu gestartet.") : known;
      }
      return settleOnline(known, event.at, null, null);
    }

    case "gone": {
      const { at, confirmed, reason } = event;
      switch (view.phase) {
        case "waking":
          return view;
        case "restarting":
          return { ...view, sawDown: true };
        case "stopping":
          if (confirmed || (view.until !== null && at >= view.until + STOP_SETTLE_MS)) {
            return { ...view, phase: "offline", since: null, until: null, sawDown: false, note: "Dein PC ist aus.", hint: null };
          }
          return { ...view, sawDown: true };
        default:
          if (confirmed) return { ...view, phase: "offline", note: view.phase === "offline" ? view.note : null, hint: null };
          // Without the relay's word there is no knowing whether it is off or just out of reach.
          return view.phase === "offline" ? view : { ...view, phase: "failed", note: reason, hint: null };
      }
    }

    case "wakeSent":
      return { ...view, phase: "waking", since: event.at, until: event.at + WAKE_TIMEOUT_MS, sawDown: false, note: event.note, hint: null };

    case "failed":
      return isPending(view.phase) ? { ...view, note: event.reason } : { ...view, phase: "failed", note: event.reason, hint: null };

    case "tick": {
      const { at } = event;
      if (view.phase === "waking" && view.until !== null && at > view.until) {
        return { ...view, phase: "failed", since: null, until: null, note: "Dein PC hat sich nach dem Weck-Signal nicht gemeldet.", hint: WAKE_HINT };
      }
      if (view.phase === "restarting" && view.until !== null && at > view.until + RESTART_TIMEOUT_MS) {
        return { ...view, phase: "failed", since: null, until: null, sawDown: false, note: "Dein PC ist nach dem Neustart nicht wieder erreichbar. Vielleicht installiert Windows gerade Updates.", hint: null };
      }
      if (view.phase === "stopping" && view.sawDown && view.until !== null && at >= view.until + STOP_SETTLE_MS) {
        return { ...view, phase: "offline", since: null, until: null, sawDown: false, note: "Dein PC ist aus.", hint: null };
      }
      if (view.phase === "stopping" && view.until !== null && at > view.until + RESTART_TIMEOUT_MS) {
        return { ...view, phase: "failed", since: null, until: null, sawDown: false, note: "Dein PC antwortet nicht mehr, aber das Relay meldet ihn noch als an. Ob er aus ist, ist unklar.", hint: null };
      }
      return view;
    }
  }
}

const PHASE_TEXT: Record<RemotePhase, string> = {
  checking: "Prüfe …",
  online: "PC online",
  offline: "PC offline",
  waking: "PC wird gestartet",
  stopping: "PC wird heruntergefahren",
  restarting: "PC startet neu",
  failed: "Verbindung fehlgeschlagen",
};

export function phaseText(phase: RemotePhase): string {
  return PHASE_TEXT[phase];
}

export function pathText(path: RemotePath | null): string | null {
  return path === "lan" ? "im Heimnetz" : path === "relay" ? "über das Relay" : null;
}

/** "3 Std. 12 Min.", "2 Tg. 4 Std.", "5 Min.", "unter einer Minute". */
export function durationText(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60_000);
  if (minutes < 1) return "unter einer Minute";
  const days = Math.floor(minutes / 1440);
  const hours = Math.floor((minutes % 1440) / 60);
  const rest = minutes % 60;
  if (days > 0) return hours > 0 ? `${days} Tg. ${hours} Std.` : `${days} Tg.`;
  if (hours > 0) return rest > 0 ? `${hours} Std. ${rest} Min.` : `${hours} Std.`;
  return `${rest} Min.`;
}

/** "0:42" until `until`; "0:00" once it passed. */
export function countdownText(until: number, now: number): string {
  const left = Math.max(0, Math.ceil((until - now) / 1000));
  return `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
}

export interface PowerButtons {
  wake: boolean;
  shutdown: boolean;
  restart: boolean;
  abort: boolean;
  refresh: boolean;
}

/** What may be tapped now. One command at a time; nothing that contradicts the state. */
export function powerButtons(view: RemoteView, remote: SavedRemote | null, busy: boolean, now: number): PowerButtons {
  const enabled = Boolean(remote?.enabled);
  const stopping = view.phase === "stopping" || view.phase === "restarting";
  return {
    wake: !busy && canWake(remote) && (view.phase === "offline" || view.phase === "failed"),
    shutdown: !busy && enabled && view.phase === "online",
    restart: !busy && enabled && view.phase === "online",
    // Only while Windows hasn't acted yet: afterwards there is nobody left to tell.
    abort: !busy && enabled && stopping && !view.sawDown && (view.until === null || now < view.until + STOP_SETTLE_MS),
    refresh: !busy,
  };
}

/** One line for the start screen's card. */
export function homeLine(view: RemoteView, lanOnline: boolean, remote: SavedRemote | null): string {
  if (isPending(view.phase)) return phaseText(view.phase);
  if (lanOnline) return "PC online · im Heimnetz";
  if (!remote?.enabled) return "Am PC unter Einstellungen → Fernsteuerung einschalten";
  if (view.phase === "offline") return canWake(remote) ? "PC offline · Tippe, um ihn zu starten" : "PC offline";
  if (view.phase === "online") return `PC online${view.path ? ` · ${pathText(view.path)}` : ""}`;
  return "Starten, herunterfahren, neu starten";
}

/** What a wake did, in one sentence: sending is not starting. */
export function wakeNote(lanPackets: number, relayOk: boolean, problems: readonly string[]): string {
  const ways = [lanPackets > 0 ? "im Heimnetz" : null, relayOk ? "über den Weck-Helfer" : null].filter(Boolean).join(" und ");
  const lead = `Weck-Signal ${ways} gesendet. Ob dein PC startet, zeigt erst seine Antwort.`;
  return problems.length ? `${lead} ${problems.join(" ")}` : lead;
}

/** The commands the PC wants the fingerprint for. */
export function needsFingerprint(action: PowerAction, remote: SavedRemote | null): boolean {
  return Boolean(remote?.needsProof) && (action === "shutdown" || action === "restart");
}
