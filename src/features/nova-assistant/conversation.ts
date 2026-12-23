import { create } from "zustand";
import { answerConfirmation, cancelRequest, clearAttachments, resetConversation, sendMessage } from "./api";
import { beginTurn, count, endTurn, mark } from "./speech/timings";
import type { AgentEvent, AssistantState, AttachmentView, Risk, ToolCard } from "./types";

export interface ToolItem {
  id: string;
  name: string;
  title: string;
  risk: Risk;
  state: "running" | "confirm" | "done" | "failed" | "declined";
  detail: string | null;
  summary: string | null;
  card: ToolCard | null;
  /** What would be sent, while NOVA asks whether it may. */
  picture?: string;
}

export interface UsageInfo {
  provider: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  costUsd: number | null;
}

export type Segment = { type: "text"; text: string } | { type: "tool"; tool: ToolItem };

export type Item =
  | { kind: "user"; id: string; text: string; attachments: AttachmentView[] }
  | { kind: "assistant"; id: string; segments: Segment[]; streaming: boolean; usage: UsageInfo[]; error: string | null; stopped?: boolean };

export type AssistantItem = Extract<Item, { kind: "assistant" }>;

interface ConversationState {
  items: Item[];
  state: AssistantState;
  detail: string | null;
  busy: boolean;
  /** The last item that has stepped aside: a new talk began after it, so the island no longer shows it. */
  aside: string | null;
  send: (text: string, options?: SendOptions) => Promise<void>;
  apply: (event: AgentEvent) => void;
  cancel: () => Promise<void>;
  confirm: (id: string, approved: boolean) => Promise<void>;
  reset: () => Promise<void>;
  /** A new talk begins: what was said so far stays in the conversation and leaves the island. */
  stepAside: () => void;
  /** The states the engine's page sets itself. */
  setState: (state: AssistantState, detail?: string | null) => void;
}

export interface SendOptions {
  /** The user spoke this request: the reply is read aloud. */
  voice?: boolean;
  /** Said if the reply takes a moment ("one moment"). */
  ack?: string;
  /** Nobody asked just now (a routine's time came): the microphone doesn't open afterwards. */
  unasked?: boolean;
}

/** A reply as it streams in, for whoever reads it aloud. */
export type ReplyEvent = { replyId: string; voice: boolean } & ({ type: "start"; ack: string | null; unasked?: boolean } | { type: "stopped" } | AgentEvent);

const replyListeners = new Set<(event: ReplyEvent) => void>();

/** Follows every reply as it streams in; returns the unsubscribe function. */
export function onReply(listener: (event: ReplyEvent) => void): () => void {
  replyListeners.add(listener);
  return () => replyListeners.delete(listener);
}

function emitReply(event: ReplyEvent) {
  for (const listener of replyListeners) listener(event);
}

/** The reply streaming in now. */
let currentReply: { id: string; voice: boolean } | null = null;
/** Settles when the backend has let go of the reply being sent. */
let sending: Promise<unknown> = Promise.resolve();

/** A stopped reply may hang on a step that can't be interrupted; nobody waits longer than this for it (ms). */
const UNWIND_MS = 6_000;

/** Resolves once the backend is free for the next request (or takes too long to let go of the last). */
export async function conversationSettled(): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  await Promise.race([sending, new Promise((resolve) => (timer = setTimeout(resolve, UNWIND_MS)))]);
  clearTimeout(timer);
  // `send` tidies up right after the command has returned.
  await Promise.resolve();
}

/** What Rust says in `toolFinished` when the user said no (NOT_ALLOWED in src-tauri/src/agent/mod.rs). */
const NOT_ALLOWED = "Nicht erlaubt";

let nextId = 1;
const id = () => `m${nextId++}`;

function updateTool(segments: Segment[], toolId: string, patch: (tool: ToolItem) => ToolItem): Segment[] {
  return segments.map((s) => (s.type === "tool" && s.tool.id === toolId ? { type: "tool", tool: patch(s.tool) } : s));
}

/** Applies one streamed event to the assistant reply being written. */
export function reduceReply(item: AssistantItem, event: AgentEvent): AssistantItem {
  switch (event.type) {
    case "text": {
      const last = item.segments.at(-1);
      const segments: Segment[] =
        last?.type === "text" ? [...item.segments.slice(0, -1), { type: "text", text: last.text + event.text }] : [...item.segments, { type: "text", text: event.text }];
      return { ...item, segments };
    }
    case "toolStarted":
      return {
        ...item,
        segments: [
          ...item.segments,
          { type: "tool", tool: { id: event.id, name: event.name, title: event.title, risk: event.risk, state: "running", detail: null, summary: null, card: null } },
        ],
      };
    case "confirmRequired":
      return { ...item, segments: updateTool(item.segments, event.id, (t) => ({ ...t, state: "confirm", title: event.title, detail: event.detail, risk: event.risk, picture: event.picture })) };
    case "toolFinished": {
      const exists = item.segments.some((s) => s.type === "tool" && s.tool.id === event.id);
      const finished = (t: ToolItem): ToolItem => ({
        ...t,
        state: event.ok ? "done" : t.state === "confirm" && event.summary === NOT_ALLOWED ? "declined" : "failed",
        summary: event.summary,
        card: event.card,
        // Answered: the conversation doesn't keep it.
        picture: undefined,
      });
      if (!exists) {
        // A call rejected before it started (invalid arguments).
        return {
          ...item,
          segments: [...item.segments, { type: "tool", tool: finished({ id: event.id, name: "", title: event.summary, risk: "safe", state: "running", detail: null, summary: null, card: null }) }],
        };
      }
      return { ...item, segments: updateTool(item.segments, event.id, finished) };
    }
    case "usage":
      return { ...item, usage: [...item.usage, { provider: event.provider, model: event.model, inputTokens: event.inputTokens, outputTokens: event.outputTokens, costUsd: event.costUsd }] };
    case "done":
      return { ...item, streaming: false };
    case "failed":
      return { ...item, streaming: false, error: event.error };
    case "status":
      // The backend ends a cancelled run with "Done"; the reply stays as far as it got.
      return event.state === "completed" && event.detail === "Stopped" ? { ...item, stopped: true } : item;
  }
}

const isPicture = (segment: Segment) => segment.type === "tool" && segment.tool.card?.kind === "screenshot";

/**
 * What was said before keeps its words, not its pictures: only the newest reply is ever shown. In
 * NOVA Live the AI looks at the screen again and again, and hours of that stayed in memory.
 */
function withoutPictures(items: Item[]): Item[] {
  return items.map((item) =>
    item.kind === "assistant" && item.segments.some(isPicture)
      ? { ...item, segments: item.segments.map((s) => (s.type === "tool" && isPicture(s) ? { type: "tool", tool: { ...s.tool, card: null } } : s)) }
      : item,
  );
}

/** The reply's text, for reading aloud. */
export function replyText(item: AssistantItem): string {
  return item.segments
    .filter((s): s is Extract<Segment, { type: "text" }> => s.type === "text")
    .map((s) => s.text)
    .join("\n\n");
}

export const useConversation = create<ConversationState>()((set, get) => ({
  items: [],
  state: "idle",
  detail: null,
  busy: false,
  aside: null,

  send: async (text, options = {}) => {
    if (get().busy || !text.trim()) return;
    const voice = options.voice ?? false;
    const reply: AssistantItem = { kind: "assistant", id: id(), segments: [], streaming: true, usage: [], error: null };
    set((s) => ({
      items: [...withoutPictures(s.items), { kind: "user", id: id(), text: text.trim(), attachments: [] }, reply],
      busy: true,
      state: "thinking",
      detail: null,
    }));
    beginTurn(voice ? "voice" : "reply");
    mark("send");
    const current = { id: reply.id, voice };
    currentReply = current;
    emitReply({ replyId: reply.id, voice, type: "start", ack: options.ack ?? null, unasked: options.unasked ?? false });
    try {
      const running = sendMessage(text, voice, (event) => {
        get().apply(event);
        if (currentReply === current) emitReply({ replyId: reply.id, voice, ...event });
      });
      sending = running.catch(() => {});
      await running;
    } catch (error) {
      const failed: AgentEvent = { type: "failed", error: error instanceof Error ? error.message : String(error) };
      // Refused before it began: a file attached in the island must not ride along with the next message.
      void clearAttachments().catch(() => {});
      get().apply(failed);
      if (currentReply === current) emitReply({ replyId: reply.id, voice, ...failed });
    }
    if (currentReply === current) currentReply = null;
    // The command returns after its last event; make sure the turn is closed (and not the next one).
    set((s) => ({ busy: currentReply ? s.busy : false, items: s.items.map((i) => (i.id === reply.id && i.kind === "assistant" && i.streaming ? { ...i, streaming: false } : i)) }));
  },

  apply: (event) => {
    if (event.type === "text") mark("firstDelta");
    if (event.type === "usage") {
      count("inputTokens", event.inputTokens);
      count("cacheReadTokens", event.cacheReadTokens ?? 0);
      count("cacheWriteTokens", event.cacheWriteTokens ?? 0);
      count("requests");
    }
    if (event.type === "done" || event.type === "failed") {
      mark("replyDone");
      // A spoken reply ends the turn when it has been said; otherwise this does.
      endTurn(90_000);
    }
    set((s) => {
      const items = [...s.items];
      const index = items.findLastIndex((i) => i.kind === "assistant");
      if (index >= 0) items[index] = reduceReply(items[index] as AssistantItem, event);
      switch (event.type) {
        case "status":
          // Stopped by the user: nothing was completed.
          if (event.state === "completed" && event.detail === "Stopped") return { items, state: "idle", detail: null };
          // "failed" follows with the reason: until then nothing else would be worth showing.
          if (event.state === "error" && !event.detail) return { items };
          return { items, state: event.state, detail: event.detail };
        case "confirmRequired":
          return { items, state: "executing", detail: "Wartet auf dein OK" };
        case "done": {
          const reply = items[index];
          const stopped = reply?.kind === "assistant" && reply.stopped === true;
          return { items, busy: false, state: s.state === "error" ? "error" : stopped ? "idle" : "completed", detail: null };
        }
        case "failed":
          return { items, busy: false, state: "error", detail: event.error };
        default:
          return { items };
      }
    });
  },

  cancel: async () => {
    // Whatever arrives after this is not read aloud.
    const reply = currentReply;
    if (reply) {
      currentReply = null;
      set((s) => ({ items: s.items.map((i) => (i.kind === "assistant" && i.id === reply.id ? { ...i, stopped: true } : i)) }));
      emitReply({ replyId: reply.id, voice: reply.voice, type: "stopped" });
    }
    await cancelRequest().catch(() => {});
  },

  confirm: async (toolId, approved) => {
    // Before answering: a quick tool finishes first otherwise, and "running" would overwrite "done".
    set((s) => ({
      items: s.items.map((i) => (i.kind === "assistant" ? { ...i, segments: updateTool(i.segments, toolId, (t) => (approved ? { ...t, state: "running" } : t)) } : i)),
    }));
    await answerConfirmation(toolId, approved);
  },

  reset: async () => {
    if (get().busy) {
      await get().cancel();
      // The backend refuses a reset until the stopped reply has unwound.
      await sending;
    }
    await resetConversation();
    set({ items: [], state: "idle", detail: null, aside: null });
  },

  stepAside: () => set((s) => ({ aside: s.items.at(-1)?.id ?? null })),
  setState: (state, detail = null) => set({ state, detail }),
}));

const SNAPSHOT_VERSION = 1;

function isItem(value: unknown): value is Item {
  if (typeof value !== "object" || value === null) return false;
  const item = value as Partial<Item>;
  if (typeof item.id !== "string") return false;
  if (item.kind === "user") return typeof item.text === "string" && Array.isArray(item.attachments);
  return item.kind === "assistant" && Array.isArray(item.segments) && Array.isArray(item.usage);
}

/**
 * The conversation as text, for the panel that comes after this one: a panel
 * that has been closed for a while ends itself to give its memory back.
 * `null` while something is under way that would be lost with the page.
 */
export function snapshotConversation(): string | null {
  const { items, busy } = useConversation.getState();
  if (busy || items.some((item) => item.kind === "assistant" && item.streaming)) return null;
  return JSON.stringify({ version: SNAPSHOT_VERSION, items });
}

/**
 * Shows the conversation of the panel before this one again. NOVA AI itself
 * (in Rust) still knows it, so it simply goes on. Anything unreadable is
 * left out: an empty panel is better than a broken one.
 */
export function restoreConversation(snapshot: string): boolean {
  let parsed: unknown;
  try {
    parsed = JSON.parse(snapshot);
  } catch {
    return false;
  }
  const saved = parsed as { version?: unknown; items?: unknown } | null;
  if (saved?.version !== SNAPSHOT_VERSION || !Array.isArray(saved.items) || !saved.items.every(isItem)) return false;
  const items: Item[] = saved.items;
  // New messages must not get an id that is already on screen.
  const highest = Math.max(0, ...items.map((item) => Number(/^m(\d+)$/.exec(item.id)?.[1] ?? 0)));
  nextId = Math.max(nextId, highest + 1);
  useConversation.setState({ items });
  return true;
}
