import { Check, FileClock, FileWarning, Lock, type LucideIcon, MonitorCog, ShieldCheck, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { count, size, type TidyGroup, type TidyGroupId } from "./api";
import { Detail } from "./parts";

export interface GroupInfo {
  label: string;
  description: string;
  icon: LucideIcon;
  /** What the things in it are called: one, many. */
  unit: [string, string];
  /** What clearing it is called, on the button and once it is done. */
  verb: string;
  done: string;
  /** What exactly goes, said before it goes. */
  warning: (amount: string, bytes: string) => string;
}

const OLD_FILES = (amount: string, bytes: string) => `NOVA löscht ${amount} (${bytes}), die älter als ein Tag sind. Was gerade benutzt wird, bleibt liegen. Das lässt sich nicht rückgängig machen.`;

/** In the order the page shows them. Nothing else can be cleared from here. */
export const GROUPS: Record<TidyGroupId, GroupInfo> = {
  temp: { label: "Programm-Reste", description: "Temporäre Dateien, die Programme liegen lassen", icon: FileClock, unit: ["Datei", "Dateien"], verb: "löschen", done: "gelöscht", warning: OLD_FILES },
  windows_temp: { label: "Windows-Reste", description: "Temporäre Dateien von Windows und von Installationen", icon: MonitorCog, unit: ["Datei", "Dateien"], verb: "löschen", done: "gelöscht", warning: OLD_FILES },
  crash_dumps: { label: "Absturzberichte", description: "Aufzeichnungen abgestürzter Programme", icon: FileWarning, unit: ["Bericht", "Berichte"], verb: "löschen", done: "gelöscht", warning: OLD_FILES },
  recycle_bin: {
    label: "Papierkorb",
    description: "Was du gelöscht hast, auf allen Laufwerken",
    icon: Trash2,
    unit: ["Element", "Elemente"],
    verb: "leeren",
    done: "geleert",
    warning: (amount, bytes) => `NOVA leert den Papierkorb auf allen Laufwerken: ${amount} (${bytes}). Danach lässt sich nichts davon wiederherstellen.`,
  },
};

export const capital = (word: string) => word.charAt(0).toUpperCase() + word.slice(1);

interface LeftoversProps {
  groups: TidyGroup[];
  clearing: TidyGroupId | null;
  onAsk: (group: TidyGroup) => void;
  onAskAdmin: () => void;
  onBack: () => void;
}

/** The four groups NOVA can clear for good, each on its own. */
export function Leftovers({ groups, clearing, onAsk, onAskAdmin, onBack }: LeftoversProps) {
  return (
    <Detail title="Reste und Papierkorb" description="Was niemand mehr braucht. Was jünger als ein Tag ist oder gerade benutzt wird, bleibt liegen." onBack={onBack}>
      <ul className="grid grid-cols-1 gap-3 min-[1200px]:grid-cols-2">
        {groups.map((group) => (
          <GroupCard key={group.id} group={group} busy={clearing === group.id} onAsk={() => onAsk(group)} onAskAdmin={onAskAdmin} />
        ))}
      </ul>
    </Detail>
  );
}

function GroupCard({ group, busy, onAsk, onAskAdmin }: { group: TidyGroup; busy: boolean; onAsk: () => void; onAskAdmin: () => void }) {
  const { label, description, icon: Icon, unit, verb } = GROUPS[group.id];
  const clean = group.items === 0 && group.bytes === 0;
  // Nothing found behind a closed door is not "clean": say that NOVA couldn't look.
  const closed = clean && !group.readable;

  return (
    <li className="glass flex items-center gap-4 rounded-widget p-4">
      <span className="flex size-11 shrink-0 items-center justify-center rounded-[14px] border border-line bg-white/[0.04] text-accent-text">
        <Icon size={19} strokeWidth={1.8} aria-hidden />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block text-[14px] font-semibold text-fg">{label}</span>
        <span className="block text-[12.5px] leading-snug text-fg-muted">{closed ? "Windows lässt hier nur Administratoren hineinschauen" : description}</span>
      </span>
      {closed && group.id === "windows_temp" ? (
        <Button size="sm" icon={<ShieldCheck size={14} aria-hidden />} aria-label={`${label} als Administrator löschen`} disabled={busy} onClick={onAskAdmin}>
          {busy ? "Moment …" : "Als Admin löschen"}
        </Button>
      ) : closed ? (
        <span className="flex shrink-0 items-center gap-1.5 rounded-full border border-line px-2.5 py-1 text-[11.5px] font-medium text-fg-muted">
          <Lock size={11} strokeWidth={2.4} aria-hidden className="text-fg-subtle" />
          Kein Zugriff
        </span>
      ) : clean ? (
        <span className="flex shrink-0 items-center gap-1.5 rounded-full border border-line px-2.5 py-1 text-[11.5px] font-medium text-fg-muted">
          <Check size={12} strokeWidth={3} aria-hidden className="text-success" />
          Sauber
        </span>
      ) : (
        <>
          <span className="shrink-0 text-right">
            <span className="block text-[15px] font-medium text-fg tabular-nums">{size(group.bytes)}</span>
            <span className="block text-[11.5px] text-fg-subtle tabular-nums">{count(group.items, ...unit)}</span>
          </span>
          <Button size="sm" aria-label={`${label} ${verb}`} disabled={busy} onClick={onAsk}>
            {busy ? "Moment …" : capital(verb)}
          </Button>
        </>
      )}
    </li>
  );
}
