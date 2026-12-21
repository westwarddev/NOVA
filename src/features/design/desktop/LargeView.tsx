import { X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { IconButton } from "@/components/ui/Button";
import { FOCUSABLE } from "@/components/ui/Dialog";
import { DeskPreview, type DeskPreviewProps } from "./DeskPreview";

type LargeViewProps = Omit<DeskPreviewProps, "height" | "onLarge" | "sweep"> & { open: boolean; onClose: () => void };

/** The same preview over the whole window: nearly all of the desktop, still in its real size. */
export function LargeView({ open, ...rest }: LargeViewProps) {
  return createPortal(<AnimatePresence>{open && <Panel {...rest} />}</AnimatePresence>, document.body);
}

const roomNow = () => ({ width: window.innerWidth - 72, height: window.innerHeight - 190 });

function Panel({ onClose, ...preview }: Omit<LargeViewProps, "open">) {
  const panel = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(roomNow);
  const { width, height, scale } = preview.desk.screen;

  useEffect(() => {
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    panel.current?.querySelector<HTMLElement>("[role=slider]")?.focus();
    const measure = () => setRoom(roomNow());
    window.addEventListener("resize", measure);
    return () => {
      window.removeEventListener("resize", measure);
      before?.focus();
    };
  }, []);

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key !== "Tab" || !panel.current) return;
    const stops = [...panel.current.querySelectorAll<HTMLElement>(FOCUSABLE)];
    const [first, last] = [stops[0], stops.at(-1)];
    if (event.shiftKey ? document.activeElement === first : document.activeElement === last) {
      event.preventDefault();
      (event.shiftKey ? last : first)?.focus();
    }
  };

  return (
    <motion.div className="fixed inset-0 z-[60] grid place-items-center bg-black/65 p-6 backdrop-blur-md" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.18 }} onPointerDown={(event) => event.target === event.currentTarget && onClose()}>
      <motion.div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-label="Dein Desktop, vorher und nachher"
        onKeyDown={onKeyDown}
        initial={{ opacity: 0, scale: 0.97, y: 14 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.98, y: 8 }}
        transition={{ type: "spring", stiffness: 380, damping: 34 }}
        className="glass-strong rounded-[26px] p-3"
        style={{ width: Math.min(room.width, width / scale) + 24 }}
      >
        <div className="flex items-center justify-between pr-0.5 pb-2 pl-2">
          <h2 className="text-[14px] font-semibold text-fg">Dein Desktop in echter Größe</h2>
          <IconButton size="sm" label="Schließen" onClick={onClose}>
            <X size={15} aria-hidden />
          </IconButton>
        </div>
        <DeskPreview {...preview} height={Math.max(260, Math.min(room.height, height / scale))} />
      </motion.div>
    </motion.div>
  );
}
