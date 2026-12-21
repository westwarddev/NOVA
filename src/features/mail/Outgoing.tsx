import { listen } from "@tauri-apps/api/event";
import { Check, CircleAlert, Send, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useCallback, useEffect, useState } from "react";
import { IconButton } from "@/components/ui/Button";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { type Going, outbox, undoSend } from "./api";

/** Something that was just done and can be taken back. */
export interface Done {
  key: string;
  text: string;
  undo: (() => void) | null;
}

const SHOWN_MS = 8_000;

/** What is on its way out. Rust counts the ten seconds; this only shows them. */
export function useOutgoing(onBack: (draft: string) => void) {
  const [all, setAll] = useState<Record<string, Going>>({});
  const put = useCallback((going: Going) => setAll((before) => ({ ...before, [going.draft]: going })), []);
  const forget = useCallback((draft: string) => {
    setAll((before) => Object.fromEntries(Object.entries(before).filter(([key]) => key !== draft)));
    void outbox(draft).catch(() => {});
  }, []);

  useEffect(() => {
    if (!isDesktop()) return;
    const stop = listen<Going>("mail://outbox", ({ payload }) => put(payload));
    outbox()
      .then((list) => {
        for (const going of list) {
          // How one ended that nobody was watching matters only if it didn't go out.
          if (going.stage === "sent" || going.stage === "undone") forget(going.draft);
          else put(going);
        }
      })
      .catch(() => {});
    return () => void stop.then((unlisten) => unlisten());
  }, [put, forget]);

  const undo = async (going: Going) => {
    try {
      if (await undoSend(going.draft)) {
        forget(going.draft);
        onBack(going.draft);
      } else notifyError("Zu spät", "Die Mail ist schon unterwegs.");
    } catch (error) {
      notifyError("Das hat nicht geklappt", error);
    }
  };
  return { all: Object.values(all), put, forget, undo };
}

interface OutgoingProps {
  outgoing: ReturnType<typeof useOutgoing>;
  done: Done | null;
  onDoneGone: () => void;
  onOpenDraft: (draft: string) => void;
}

/** The bar at the bottom: the ten seconds before a mail leaves, and taking back what was just done. */
export function Outgoing({ outgoing, done, onDoneGone, onOpenDraft }: OutgoingProps) {
  return (
    <div className="pointer-events-none fixed inset-x-0 bottom-6 z-40 flex flex-col items-center gap-2" aria-live="polite">
      <AnimatePresence>
        {outgoing.all.map((going) => (
          <GoingBar key={going.draft} going={going} onUndo={() => void outgoing.undo(going)} onGone={() => outgoing.forget(going.draft)} onOpenDraft={onOpenDraft} />
        ))}
        {done && <DoneBar key={done.key} done={done} onGone={onDoneGone} />}
      </AnimatePresence>
    </div>
  );
}

function Bar({ tone, children }: { tone?: "danger"; children: ReactNode }) {
  return (
    <motion.div
      layout
      initial={{ opacity: 0, y: 18, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: 10, scale: 0.98 }}
      transition={{ duration: 0.26, ease: [0.22, 1, 0.36, 1] }}
      className={cn("glass-strong pointer-events-auto flex max-w-[620px] items-center gap-3.5 rounded-full py-2 pr-2 pl-5 text-[13.5px] text-fg", tone === "danger" && "rounded-[22px]")}
    >
      {children}
    </motion.div>
  );
}

const UNDO = "h-8 shrink-0 rounded-full bg-white/[0.09] px-4 text-[13px] font-medium text-fg transition-colors hover:bg-white/[0.16]";

function GoingBar({ going, onUndo, onGone, onOpenDraft }: { going: Going; onUndo: () => void; onGone: () => void; onOpenDraft: (draft: string) => void }) {
  const [now, setNow] = useState(() => Date.now());
  const waiting = going.stage === "waiting";
  useEffect(() => {
    if (!waiting) return;
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [waiting]);
  const over = going.stage === "sent" || going.stage === "undone";
  useEffect(() => {
    if (!over) return;
    const timer = setTimeout(onGone, going.stage === "undone" ? 0 : 4_000);
    return () => clearTimeout(timer);
  }, [over, going.stage, onGone]);

  if (going.stage === "undone") return null;
  if (going.stage === "failed") {
    return (
      <Bar tone="danger">
        <CircleAlert size={17} aria-hidden className="shrink-0 text-danger" />
        <span className="min-w-0 py-1">
          <span className="block font-medium">Nicht gesendet</span>
          <span className="block text-[12.5px] leading-relaxed text-fg-muted">{going.problem}</span>
        </span>
        <button type="button" className={UNDO} onClick={() => onOpenDraft(going.draft)}>
          Ansehen
        </button>
        <IconButton label="Schließen" size="sm" onClick={onGone}>
          <X size={14} aria-hidden />
        </IconButton>
      </Bar>
    );
  }
  const left = Math.max(0, Math.ceil((going.until - now) / 1000));
  return (
    <Bar>
      {going.stage === "sent" ? <Check size={17} strokeWidth={2.4} aria-hidden className="shrink-0 text-success" /> : <Send size={15} aria-hidden className="shrink-0 text-accent-text" />}
      <span className="min-w-0 truncate py-1 tabular-nums">
        {going.stage === "sent" ? `Gesendet an ${going.to}` : waiting && left > 0 ? `Geht in ${left} s raus an ${going.to}` : `Wird gesendet an ${going.to} …`}
      </span>
      {waiting && left > 0 ? (
        <button type="button" className={UNDO} onClick={onUndo}>
          Rückgängig
        </button>
      ) : (
        <span className="w-3" />
      )}
    </Bar>
  );
}

function DoneBar({ done, onGone }: { done: Done; onGone: () => void }) {
  useEffect(() => {
    const timer = setTimeout(onGone, SHOWN_MS);
    return () => clearTimeout(timer);
  }, [onGone]);
  return (
    <Bar>
      <span className="py-1">{done.text}</span>
      {done.undo ? (
        <button
          type="button"
          className={UNDO}
          onClick={() => {
            done.undo?.();
            onGone();
          }}
        >
          Rückgängig
        </button>
      ) : (
        <span className="w-3" />
      )}
    </Bar>
  );
}
