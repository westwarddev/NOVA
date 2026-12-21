import { useQuery } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { ArrowUp, Check, KeyRound, LoaderCircle, RotateCcw, Undo2 } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { NovaMark } from "@/components/brand/NovaMark";
import { type NovaDesign, sameDesign } from "@/design/design";
import { applyDesignChange, describeDesign, widgetChange } from "@/design/designChange";
import type { DockApp, DockWidget } from "@/features/dock/types";
import { DOCK_WIDGETS, dockWidget } from "@/features/dock/widgets/registry";
import { makeWidget } from "@/features/dock/widgets/runtime";
import type { IslandPrefs } from "@/features/island/types";
import { agentStatus } from "@/features/nova-assistant/api";
import { cn } from "@/lib/cn";
import { callNative, isDesktop } from "@/lib/native";
import { useUi } from "@/stores/ui";
import { DesignStage } from "./DesignStage";

/** What `design_ask` (agent/design.rs) answers. */
export interface DesignAnswer {
  say: string;
  options: { name: string; change: unknown }[];
}

/** The same cache entry as the assistant's settings: a key entered there counts here at once. */
const AGENT_KEY = ["assistant", "agent"] as const;

/** A wish worth trying, for someone who has no idea what to say. */
const IDEAS = ["Mach alles gemütlicher", "Dock etwas kleiner", "Wie Cyberpunk bei Nacht", "Ruhiger und schlichter", "Akzent passend zum Hintergrund", "Warm wie ein Herbstabend"] as const;

const KINDS: ReadonlySet<string> = new Set(DOCK_WIDGETS.map((widget) => widget.kind));
const KIND_NAMES = Object.fromEntries(DOCK_WIDGETS.map((widget) => [widget.kind, widget.name]));

/** One way the design could look, with the widgets that go with it. */
interface Look {
  name: string;
  design: NovaDesign;
  widgets: readonly DockWidget[];
}

interface Reply {
  wish: string;
  say: string;
  /** How it was when the wish was made. */
  from: Look;
  looks: Look[];
  /** Which of `looks` is on; null: none yet, or taken back. */
  worn: number | null;
}

interface AskDesignProps {
  /** What island and dock look like is known: before, nothing may be changed. */
  ready: boolean;
  design: NovaDesign;
  widgets: readonly DockWidget[];
  islandBase: IslandPrefs;
  wallpaper: string | null;
  apps?: readonly DockApp[];
  onApply: (design: NovaDesign) => void;
  onWidgets: (widgets: DockWidget[]) => void;
  /** Resting on a suggestion shows it on the stage. */
  onPeek: (design: NovaDesign | null, name?: string) => void;
}

/** The same widgets, however often they were saved and read since. */
const sameWidgets = (a: readonly DockWidget[], b: readonly DockWidget[]) => a.length === b.length && a.every((widget, at) => widget.id === b[at]!.id);

function lookOf(from: Look, name: string, change: unknown): Look {
  const { add, remove } = widgetChange(change, KINDS);
  const kept = from.widgets.filter((widget) => !remove.includes(widget.kind));
  const added = add.filter((kind) => !kept.some((widget) => widget.kind === kind)).map((kind) => makeWidget(kind, dockWidget(kind)!.defaultSize));
  return { name, design: applyDesignChange(from.design, change), widgets: added.length || kept.length !== from.widgets.length ? [...kept, ...added] : from.widgets };
}

/**
 * "Sag, was du ändern willst": the user says it, NOVA does it. A clear wish is put on at once
 * and can be taken back; for a mood there are a few looks to choose from, shown on the stage
 * while the pointer rests on one.
 */
export function AskDesign({ ready, design, widgets, islandBase, wallpaper, apps, onApply, onWidgets, onPeek }: AskDesignProps) {
  const openSettings = useUi((s) => s.openSettings);
  const status = useQuery({ queryKey: AGENT_KEY, queryFn: agentStatus, enabled: isDesktop() });
  const noKey = status.data !== undefined && status.data.activeProvider === null;
  const [wish, setWish] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [problem, setProblem] = useState<{ wish: string; text: string } | null>(null);
  const [reply, setReply] = useState<Reply | null>(null);
  const past = useRef<{ wish: string; answer: string }[]>([]);
  const field = useRef<HTMLInputElement>(null);
  const turn = useRef(0);
  const latest = useRef({ design, widgets });
  latest.current = { design, widgets };
  // Leaving the page: an answer still on its way changes nothing any more.
  useEffect(() => () => void (turn.current = -1), []);

  const wear = (look: Look, now: Look) => {
    if (!sameDesign(look.design, now.design)) onApply(look.design);
    if (!sameWidgets(look.widgets, now.widgets)) onWidgets([...look.widgets]);
  };

  const ask = async (text: string) => {
    const said = text.trim();
    if (!said || busy !== null || !ready) return;
    const mine = ++turn.current;
    setBusy(said);
    setProblem(null);
    setWish("");
    onPeek(null);
    try {
      const answer = await callNative<DesignAnswer>("design_ask", {
        wish: said,
        state: { ...describeDesign(latest.current.design), dockWidgets: latest.current.widgets.map((widget) => widget.kind), dockWidgetKinds: KIND_NAMES },
        past: past.current,
      });
      if (turn.current !== mine) return;
      // From how it is now, not when it was asked: a slider moved meanwhile stays moved.
      const from: Look = { name: "Vorher", design: latest.current.design, widgets: latest.current.widgets };
      const looks = answer.options.map((option) => lookOf(from, option.name, option.change)).filter((look) => !sameDesign(look.design, from.design) || !sameWidgets(look.widgets, from.widgets));
      past.current = [...past.current, { wish: said, answer: looks.length > 1 ? `${answer.say} (${looks.map((look) => look.name).join(", ")})` : answer.say }].slice(-6);
      if (looks.length === 1) wear(looks[0]!, from);
      setReply({ wish: said, say: answer.options.length > 0 && looks.length === 0 ? "Genau so ist es schon." : answer.say, from, looks, worn: looks.length === 1 ? 0 : null });
    } catch (error) {
      if (turn.current !== mine) return;
      setProblem({ wish: said, text: error instanceof Error ? error.message : String(error) });
    } finally {
      if (turn.current === mine) {
        setBusy(null);
        field.current?.focus({ preventScroll: true });
      }
    }
  };
  // A wish said to NOVA in the Island ("mach das Dock kleiner") is done here, before the user's eyes.
  const asking = useRef(ask);
  asking.current = ask;
  useEffect(() => {
    if (!isDesktop() || !ready) return;
    const take = () =>
      void callNative<string | null>("design_wish_take").then(
        (waiting) => void (waiting && asking.current(waiting)),
        () => {},
      );
    take();
    const stop = listen("design://wish", take);
    return () => void stop.then((unlisten) => unlisten());
  }, [ready]);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void ask(wish);
  };
  const choose = (index: number) => {
    if (!reply) return;
    onPeek(null);
    wear(reply.looks[index]!, { name: "", design, widgets });
    past.current = [...past.current.slice(0, -1), { wish: reply.wish, answer: `${reply.say} (gewählt: ${reply.looks[index]!.name})` }];
    setReply({ ...reply, worn: index });
  };
  const takeBack = () => {
    if (!reply) return;
    wear(reply.from, { name: "", design, widgets });
    setReply({ ...reply, worn: null });
  };
  // Only what is still on can be taken back from here; changed since, "Rückgängig" above knows better.
  const on = reply !== null && reply.worn !== null && sameDesign(reply.looks[reply.worn]!.design, design) && sameWidgets(reply.looks[reply.worn]!.widgets, widgets);

  return (
    <section aria-label="NOVA sagen, was sich ändern soll" className="glass rounded-[22px] p-2">
      <form onSubmit={submit} className="flex items-center gap-2.5 pl-2.5">
        {busy !== null ? <LoaderCircle size={20} className="shrink-0 animate-spin text-accent-text motion-reduce:animate-none" aria-hidden /> : <NovaMark size={20} />}
        <input
          ref={field}
          value={wish}
          onChange={(event) => setWish(event.target.value)}
          disabled={noKey}
          maxLength={1000}
          aria-label="Was soll sich ändern?"
          placeholder={busy !== null ? `„${busy}“ …` : reply ? "Und jetzt? Zum Beispiel: noch etwas dunkler" : "Sag, was du ändern willst"}
          className="h-10 min-w-0 flex-1 bg-transparent text-[14px] text-fg outline-none placeholder:text-fg-subtle disabled:opacity-60"
        />
        <button type="submit" aria-label="Los" disabled={!wish.trim() || busy !== null || !ready} className="grid size-9 shrink-0 place-items-center rounded-full bg-accent text-on-accent transition-[transform,opacity] active:scale-95 disabled:opacity-30">
          <ArrowUp size={17} strokeWidth={2.4} aria-hidden />
        </button>
      </form>

      {noKey ? (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-2.5 pt-1 pb-2 text-[12.5px] text-fg-muted">
          <span className="min-w-0 flex-1">Dafür braucht NOVA eine KI. Das Einrichten dauert eine Minute.</span>
          <button type="button" onClick={() => openSettings("ai")} className="flex h-8 items-center gap-1.5 rounded-full bg-white/[0.07] px-3 font-medium text-fg transition-colors hover:bg-white/[0.12]">
            <KeyRound size={13} aria-hidden />
            KI einrichten
          </button>
        </div>
      ) : (
        !reply &&
        !problem &&
        busy === null && (
          <div className="flex gap-1.5 overflow-x-auto px-1.5 pt-1 pb-1.5 [mask-image:linear-gradient(90deg,#000_calc(100%-32px),transparent)] [scrollbar-width:none]">
            {IDEAS.map((idea) => (
              <button key={idea} type="button" onClick={() => void ask(idea)} className="h-7 shrink-0 rounded-full border border-line px-3 text-[12px] text-fg-muted transition-colors hover:border-line-strong hover:text-fg">
                {idea}
              </button>
            ))}
          </div>
        )
      )}

      <div aria-live="polite">
        <AnimatePresence initial={false} mode="wait">
          {problem && (
            <motion.div key="problem" initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.18 }} className="flex flex-wrap items-center gap-x-3 gap-y-2 px-2.5 pt-1 pb-2 text-[13px] text-fg-muted">
              <span className="min-w-0 flex-1">{problem.text}</span>
              <button type="button" onClick={() => void ask(problem.wish)} className="flex h-8 items-center gap-1.5 rounded-full bg-white/[0.07] px-3 text-[12.5px] font-medium text-fg transition-colors hover:bg-white/[0.12]">
                <RotateCcw size={13} aria-hidden />
                Nochmal
              </button>
            </motion.div>
          )}
          {!problem && reply && busy === null && (
            <motion.div key={reply.wish + reply.say} initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }} className="flex flex-col gap-2.5 px-2.5 pt-1 pb-2">
              <div className="flex items-start gap-3">
                <p className="min-w-0 flex-1 py-1 text-[13.5px] leading-relaxed text-fg">{reply.say}</p>
                {on && (
                  <button type="button" onClick={takeBack} className="flex h-8 shrink-0 items-center gap-1.5 rounded-full bg-white/[0.07] px-3 text-[12.5px] font-medium text-fg transition-colors hover:bg-white/[0.12]">
                    <Undo2 size={13} aria-hidden />
                    Zurücknehmen
                  </button>
                )}
              </div>
              {reply.looks.length > 1 && (
                <ul aria-label="Vorschläge" className="grid grid-cols-3 gap-2.5" onPointerLeave={() => onPeek(null)}>
                  {reply.looks.map((look, index) => {
                    const worn = on && reply.worn === index;
                    return (
                      <li key={look.name + index} className="group/look relative min-w-0">
                        <div className={cn("overflow-hidden rounded-[14px] border transition-[border-color,transform] duration-300 ease-nova group-hover/look:-translate-y-0.5", worn ? "border-accent shadow-[0_0_0_1px_var(--color-accent)]" : "border-line group-hover/look:border-line-strong")}>
                          <DesignStage design={look.design} islandBase={islandBase} wallpaper={wallpaper} apps={apps} widgets={look.widgets} thumbnail />
                          <span className="flex items-center gap-2 bg-white/[0.03] px-3 py-2">
                            <span className="min-w-0 flex-1 truncate text-[12.5px] font-semibold text-fg">{look.name}</span>
                            {worn && <Check size={13} strokeWidth={3} className="shrink-0 text-accent-text" aria-hidden />}
                          </span>
                        </div>
                        <button
                          type="button"
                          aria-pressed={worn}
                          aria-label={`Vorschlag ${look.name}${worn ? ", aktiv" : " übernehmen"}`}
                          onPointerEnter={() => onPeek(look.design, look.name)}
                          onFocus={() => onPeek(look.design, look.name)}
                          onBlur={() => onPeek(null)}
                          onClick={() => choose(index)}
                          className="absolute inset-0 rounded-[14px] outline-none focus-visible:ring-2 focus-visible:ring-accent"
                        />
                      </li>
                    );
                  })}
                </ul>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </section>
  );
}
