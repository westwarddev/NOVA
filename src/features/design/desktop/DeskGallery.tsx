import { AnimatePresence, motion } from "motion/react";
import { createPortal } from "react-dom";
import { DesktopGallery } from "@/features/desktop/DesktopGallery";
import { PLAIN_DRESS } from "@/features/desktop/DesktopWidgetView";

/** The desktop's gallery over NOVA's window. */
export function DeskGallery({ open, onClose, placed, onAdd }: { open: boolean; onClose: () => void; placed: readonly string[]; onAdd: (kind: string) => boolean }) {
  return createPortal(
    <AnimatePresence>
      {open && (
        <motion.div className="fixed inset-0 z-[60] grid place-items-center bg-black/55 p-6 backdrop-blur-md" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} onPointerDown={(event) => event.target === event.currentTarget && onClose()}>
          <motion.div
            className="flex h-[min(760px,90vh)] w-[min(1060px,94vw)] flex-col overflow-hidden rounded-[26px] border border-white/10 bg-[linear-gradient(180deg,rgb(24_27_34/0.97),rgb(13_15_19/0.98))] p-5 shadow-[0_40px_120px_rgb(0_0_0/0.6)]"
            initial={{ opacity: 0, scale: 0.96, y: 18 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.97, y: 10 }}
            transition={{ type: "spring", stiffness: 380, damping: 32 }}
          >
            <DesktopGallery dress={PLAIN_DRESS} wall={null} placed={placed} onAdd={onAdd} onClose={onClose} />
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}
