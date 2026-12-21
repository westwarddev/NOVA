import { ChevronDown } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useState } from "react";
import { cn } from "@/lib/cn";

/** Something that not everybody needs, folded away until asked for. `aside` says what is in it. */
export function Fold({ title, aside, children }: { title: string; aside?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <div>
      <button type="button" aria-expanded={open} onClick={() => setOpen((now) => !now)} className="flex w-full items-center gap-1.5 rounded-[10px] px-1 py-1.5 text-left text-[12.5px] font-medium text-fg-muted transition-colors hover:text-fg">
        <ChevronDown size={14} className={cn("shrink-0 transition-transform duration-300 ease-nova", open && "rotate-180")} aria-hidden />
        <span className="flex-1">{title}</span>
        {aside && <span className="text-[12px] font-normal text-fg-subtle">{aside}</span>}
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div initial={{ height: 0, opacity: 0 }} animate={{ height: "auto", opacity: 1 }} exit={{ height: 0, opacity: 0 }} transition={{ duration: 0.26, ease: [0.22, 1, 0.36, 1] }} className="overflow-hidden">
            {/* Room for the rings around what is chosen or focused. */}
            <div className="-mx-1 px-1 pt-2 pb-3">{children}</div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
