import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Ban, Check } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import { ChoiceCards, ColorPicker, ResetButton } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { cn } from "@/lib/cn";
import { callNative } from "@/lib/native";
import { Fold } from "./Fold";
import { FOLDER_COLOURS, SIGNS } from "./folderSigns";
import { type DeskScan, type FolderLook, type Outcome, outcomeText, type Pictures, SCAN_KEY, STATUS_KEY, useFolderPictures, useSettled } from "./icons";
import { STYLES } from "./styles";

const folders = (count: number) => `${count} Ordner`;

/** For somebody without a folder on the desktop: what it could look like. */
const SAMPLES: readonly FolderLook[] = [
  { style: "color", color: "#a06bff", sign: "image" },
  { style: "fog", color: "#ff7a3d", sign: "games" },
  { style: "milk", color: "#3dd68c", sign: "travel" },
];

interface FoldersPartProps {
  scan: DeskScan;
  /** The folders as they are without NOVA. */
  plain: Pictures;
  /** How large Windows shows icons, in pixels. */
  size: number;
  accent: string;
}

/** Colour and symbol for folders on the desktop. */
export function FoldersPart(props: FoldersPartProps) {
  const any = props.scan.items.some((item) => item.kind === "folder");
  return (
    <section aria-labelledby="desk-folders" className="border-t border-line pt-3.5 pb-3">
      <h3 id="desk-folders" className="text-[13px] font-medium text-fg">
        Ordner
      </h3>
      {any ? <Editor {...props} /> : <NoFolders size={props.size} />}
    </section>
  );
}

function NoFolders({ size }: { size: number }) {
  const pictures = useFolderPictures(SAMPLES, Math.min(256, size * 2));
  return (
    <div className="mt-2.5 flex items-center gap-4 rounded-[14px] border border-dashed border-line px-4 py-3.5">
      <div aria-hidden className="flex shrink-0 -space-x-5">
        {SAMPLES.map((sample, index) => (
          <span key={sample.color} className="block size-12" style={{ rotate: `${(index - 1) * 7}deg`, translate: `0 ${index === 1 ? -3 : 2}px` }}>
            {pictures?.[index] && <img src={pictures[index]} alt="" draggable={false} className="size-full drop-shadow-[0_4px_8px_rgb(0_0_0/0.4)]" />}
          </span>
        ))}
      </div>
      <p className="text-[12.5px] leading-snug text-fg-muted">Auf deinem Desktop liegt gerade kein Ordner. Sobald einer da ist, gibst du ihm hier Farbe und Symbol.</p>
    </div>
  );
}

function Editor({ scan, plain, size, accent }: FoldersPartProps) {
  const client = useQueryClient();
  const found = useMemo(() => scan.items.filter((item) => item.kind === "folder"), [scan.items]);
  const [chosen, setChosen] = useState<readonly string[]>(() => found.slice(0, 1).map((item) => item.id));
  const here = chosen.filter((id) => found.some((item) => item.id === id));
  const [look, setLook] = useState<FolderLook>(() => scan.folders[chosen[0] ?? ""] ?? { style: "color", color: accent.toLowerCase(), sign: null });
  const [said, setSaid] = useState<{ text: string; left: Outcome["left"] } | null>(null);
  const settled = useSettled(look);

  const large = Math.min(256, size * 2);
  const styles = useFolderPictures(useMemo(() => STYLES.map((style) => ({ ...settled, style: style.value })), [settled]), large);
  const draft = useFolderPictures(useMemo(() => [settled], [settled]), large)?.[0];
  const worn = useMemo(() => found.filter((item) => scan.folders[item.id]), [found, scan.folders]);
  const wornPictures = useFolderPictures(useMemo(() => worn.map((item) => scan.folders[item.id]!), [worn, scan.folders]), large);

  const work = useMutation({
    mutationFn: (what: "apply" | "restore") => (what === "apply" ? callNative<Outcome>("windows_folders_apply", { ids: here, look }) : callNative<Outcome>("windows_folders_restore", { ids: here.filter((id) => scan.folders[id]) })),
    onSuccess: (outcome) => setSaid({ text: outcomeText(outcome, folders), left: outcome.left }),
    onError: (error) => setSaid({ text: error instanceof Error ? error.message : String(error), left: [] }),
    onSettled: () => Promise.all([client.invalidateQueries({ queryKey: SCAN_KEY }), client.invalidateQueries({ queryKey: STATUS_KEY })]),
  });
  // A new choice: what was said is about the old one.
  useEffect(() => setSaid(null), [look, chosen]);

  const toggle = (id: string) => {
    const on = here.includes(id);
    setChosen(on ? here.filter((other) => other !== id) : [...here, id]);
    // Picking a styled folder first shows what it wears: changing it starts from there.
    const wears = scan.folders[id];
    if (!on && here.length === 0 && wears) setLook(wears);
  };
  const dressedHere = here.filter((id) => scan.folders[id]);
  const colours = [{ color: accent.toLowerCase(), name: "NOVAs Farbe" }, ...FOLDER_COLOURS.filter((c) => c.color !== accent.toLowerCase())];

  return (
    <>
      <p className="mt-0.5 text-[12px] leading-relaxed text-fg-muted">{found.length === 1 ? "Gib ihm eine Farbe und ein Symbol." : "Wähl aus, welche Farbe und Symbol bekommen."}</p>
      <ul aria-label="Ordner auf deinem Desktop" className="mt-2.5 grid max-h-60 grid-cols-4 gap-1.5 overflow-y-auto">
        {found.map((item) => {
          const on = here.includes(item.id);
          const wears = worn.indexOf(item);
          const url = (on && draft) || (wears >= 0 && wornPictures?.[wears]) || plain[item.id];
          return (
            <li key={item.id} className="min-w-0">
              <button
                type="button"
                aria-pressed={on}
                aria-label={item.name}
                title={item.name}
                onClick={() => toggle(item.id)}
                className={cn("relative flex w-full flex-col items-center gap-0.5 rounded-[14px] border px-1 pt-2 pb-1.5 transition-colors", on ? "border-accent bg-accent/[0.09]" : "border-transparent hover:bg-white/[0.05]")}
              >
                <span className="size-12">{url && <img src={url} alt="" draggable={false} className="size-full" />}</span>
                <span aria-hidden className="w-full truncate text-center text-[11px] text-fg-muted">
                  {item.name}
                </span>
                {on && (
                  <span className="absolute top-1 right-1 grid size-3.5 place-items-center rounded-full bg-accent text-on-accent">
                    <Check size={9} strokeWidth={3.5} aria-hidden />
                  </span>
                )}
              </button>
            </li>
          );
        })}
      </ul>

      <div className={cn("mt-3 space-y-3.5 transition-opacity", here.length === 0 && "opacity-45")} inert={here.length === 0}>
        <ChoiceCards
          label="Glas der Ordner"
          value={look.style}
          columns={3}
          options={STYLES.map((style, index) => ({ value: style.value, label: style.label, preview: styles?.[index] ? <img src={styles[index]} alt="" draggable={false} className="size-12" /> : undefined }))}
          onChange={(style) => setLook((now) => ({ ...now, style }))}
        />
        <ColorPicker label="Farbe der Ordner" value={look.color} swatches={colours.map((c) => c.color)} swatchName={(color) => colours.find((c) => c.color === color)?.name ?? color} onChange={(color) => color && setLook((now) => ({ ...now, color }))} />
        <Fold title="Symbol" aside={SIGNS.find((sign) => sign.id === look.sign)?.name ?? "Keins"}>
          <div role="radiogroup" aria-label="Symbol" className="grid grid-cols-9 gap-1">
            <Sign name="Kein Symbol" on={look.sign === null} onChoose={() => setLook((now) => ({ ...now, sign: null }))}>
              <Ban size={15} aria-hidden />
            </Sign>
            {SIGNS.map(({ id, name, icon: Icon }) => (
              <Sign key={id} name={name} on={look.sign === id} onChoose={() => setLook((now) => ({ ...now, sign: id }))}>
                <Icon size={15} strokeWidth={2} aria-hidden />
              </Sign>
            ))}
          </div>
        </Fold>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="primary" disabled={here.length === 0 || work.isPending} onClick={() => work.mutate("apply")}>
            {here.length > 1 ? `Auf ${folders(here.length)} anwenden` : "Auf den Ordner anwenden"}
          </Button>
          {dressedHere.length > 0 && <ResetButton label="Original" confirmLabel="Wirklich zurück" disabled={work.isPending} onReset={() => work.mutate("restore")} />}
        </div>
      </div>
      <div role="status" className="text-[12px] leading-relaxed text-fg-muted">
        {said && (
          <p className="mt-2">
            {said.text} {said.left.map((left) => `${left.name}: ${left.reason}.`).join(" ")}
          </p>
        )}
      </div>
    </>
  );
}

function Sign({ name, on, onChoose, children }: { name: string; on: boolean; onChoose: () => void; children: ReactNode }) {
  return (
    <button type="button" role="radio" aria-checked={on} aria-label={name} title={name} onClick={onChoose} className={cn("grid aspect-square place-items-center rounded-[10px] border transition-colors", on ? "border-accent bg-accent/15 text-fg" : "border-transparent text-fg-muted hover:bg-white/[0.07] hover:text-fg")}>
      {children}
    </button>
  );
}
