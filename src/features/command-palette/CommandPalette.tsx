import { Search } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type KeyboardEvent, useEffect, useId, useMemo, useRef, useState } from "react";
import { IconTile, type TileTone } from "@/components/icons";
import { Kbd } from "@/components/ui/Badge";
import { useApps } from "@/features/apps/api";
import { cn } from "@/lib/cn";
import { useUi } from "@/stores/ui";
import { buildCommands, type Command, type CommandGroup } from "./commands";
import { filterCommands } from "./search";

/** One quiet colour per kind of command: places, what you design, everything else. */
const TONES: Record<CommandGroup, TileTone> = {
  Seiten: "accent",
  Gestalten: "cool",
  Startseite: "cool",
  Profile: "cool",
  Widgets: "cool",
  Aufräumen: "graphite",
  Aktionen: "graphite",
  NOVA: "graphite",
  Apps: "graphite",
  Aufgaben: "graphite",
};

export function CommandPalette() {
  const open = useUi((s) => s.paletteOpen);
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  return <AnimatePresence>{open && <PaletteDialog onClose={() => setPaletteOpen(false)} />}</AnimatePresence>;
}

function PaletteDialog({ onClose }: { onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  // Subscribes, so apps are loaded (and searchable) even if nothing else asked for them yet.
  const { data: apps } = useApps();
  const commands = useMemo(() => buildCommands(), [apps]); // eslint-disable-line react-hooks/exhaustive-deps
  const results = useMemo(() => (query.trim() ? filterCommands(commands, query).slice(0, 60) : commands.filter((c) => !c.searchOnly)), [commands, query]);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const listboxId = useId();
  const grouped = query.trim() === "";

  // Focus the input on open and hand focus back to where it was on close.
  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    inputRef.current?.focus();
    return () => {
      // A command that put the focus somewhere itself (a part of a page) keeps it there.
      const now = document.activeElement;
      if (!now || now === document.body || now === inputRef.current) previous?.focus();
    };
  }, []);

  useEffect(() => {
    listRef.current?.querySelector<HTMLElement>(`[data-index="${active}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [active]);

  const run = (command: Command) => {
    onClose();
    command.run();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    const count = results.length;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (count) setActive((i) => (i + 1) % count);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (count) setActive((i) => (i - 1 + count) % count);
    } else if ((event.key === "Home" || event.key === "End") && event.ctrlKey && count) {
      // Ctrl+Home / Ctrl+End jump to the first / last result (plain Home/End keep moving the caret).
      event.preventDefault();
      setActive(event.key === "Home" ? 0 : count - 1);
    } else if (event.key === "PageDown" || event.key === "PageUp") {
      event.preventDefault();
      if (count) setActive((i) => (event.key === "PageDown" ? Math.min(count - 1, i + 8) : Math.max(0, i - 8)));
    } else if (event.key === "Enter") {
      event.preventDefault();
      const command = results[active];
      if (command) run(command);
    } else if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    } else if (event.key === "Tab") {
      // The input is the palette's only focus stop.
      event.preventDefault();
    }
  };

  return (
    <motion.div
      className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 pt-[13vh]"
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0 }}
      transition={{ duration: 0.16 }}
      onMouseDown={(event) => event.target === event.currentTarget && onClose()}
    >
      <motion.div
        role="dialog"
        aria-modal="true"
        aria-label="Befehlspalette"
        className="glass-strong w-[min(660px,calc(100vw-48px))] overflow-hidden rounded-[26px]"
        initial={{ opacity: 0, y: -10, scale: 0.98 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        exit={{ opacity: 0, y: -6, scale: 0.98 }}
        transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
      >
        <div className="flex h-14 items-center gap-3 border-b border-line px-4">
          <Search size={18} className="shrink-0 text-fg-subtle" aria-hidden />
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(0);
            }}
            onKeyDown={onKeyDown}
            placeholder="Was suchst du?"
            role="combobox"
            aria-expanded="true"
            aria-controls={listboxId}
            aria-autocomplete="list"
            aria-activedescendant={results[active] ? `${listboxId}-${active}` : undefined}
            spellCheck={false}
            className="h-full flex-1 bg-transparent text-[15px] text-fg outline-none select-text placeholder:text-fg-subtle focus-visible:outline-none"
          />
          <Kbd>Esc</Kbd>
        </div>

        <ul ref={listRef} id={listboxId} role="listbox" aria-label="Befehle" className="max-h-[min(420px,55vh)] overflow-y-auto p-2">
          {results.length === 0 && (
            <li role="presentation" className="px-3 py-10 text-center text-sm text-fg-muted">
              Nichts gefunden für „{query.trim()}“
            </li>
          )}
          {results.map((command, index) => {
            const showHeader = grouped && command.group !== results[index - 1]?.group;
            const selected = index === active;
            return (
              <li key={command.id} role="presentation">
                {showHeader && <p className="px-3 pt-3 pb-1.5 text-[11px] font-semibold tracking-wider text-fg-subtle uppercase first:pt-1">{command.group}</p>}
                <div
                  id={`${listboxId}-${index}`}
                  role="option"
                  aria-selected={selected}
                  data-index={index}
                  onMouseMove={() => setActive(index)}
                  onClick={() => run(command)}
                  className={cn(
                    "flex h-12 items-center gap-3 rounded-[11px] px-3 transition-colors duration-100",
                    selected ? "glass-pill" : "border border-transparent",
                  )}
                >
                  <IconTile icon={command.icon} tone={TONES[command.group]} size={28} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[13.5px] font-medium text-fg">{command.title}</span>
                    {command.subtitle && <span className="block truncate text-[12px] text-fg-subtle">{command.subtitle}</span>}
                  </span>
                  {command.shortcut ? (
                    <span className="flex shrink-0 gap-1">
                      {command.shortcut.map((key) => (
                        <Kbd key={key}>{key}</Kbd>
                      ))}
                    </span>
                  ) : (
                    !grouped && <span className="shrink-0 text-[11px] text-fg-subtle">{command.group}</span>
                  )}
                </div>
              </li>
            );
          })}
        </ul>

        <footer className="flex h-10 items-center gap-4 border-t border-line px-4 text-[11px] text-fg-subtle">
          <span className="flex items-center gap-1.5">
            <Kbd>↑</Kbd>
            <Kbd>↓</Kbd>
            Auswählen
          </span>
          <span className="flex items-center gap-1.5">
            <Kbd>↵</Kbd>
            Öffnen
          </span>
          <span className="ml-auto tabular-nums">
            {grouped ? `${results.length} Befehle` : `${results.length} Treffer`}
          </span>
        </footer>
      </motion.div>
    </motion.div>
  );
}
