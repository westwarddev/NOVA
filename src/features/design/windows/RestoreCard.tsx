import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleCheck, History, TriangleAlert } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { STATUS_KEY } from "@/features/design/desktop/icons";
import { callNative, isDesktop } from "@/lib/native";

/** Mirrors `Changed` and `Restored` in src-tauri/src/windows_look/mod.rs. */
type Brick = "taskbar" | "icons" | "folders" | "windows";
interface Changed {
  brick: Brick;
  count: number;
  since: number;
}
interface Restored {
  brick: Brick;
  error: string | null;
}

const NAMES: Record<Brick, string> = { taskbar: "Taskleiste", icons: "Desktop-Icons", folders: "Ordner", windows: "Fenster" };
const list = new Intl.ListFormat("de", { type: "conjunction" });
const day = new Intl.DateTimeFormat("de", { day: "numeric", month: "long" });

/** "Alles zurück auf Original": there only while NOVA has changed something about Windows. */
export function RestoreCard() {
  const client = useQueryClient();
  const [asking, setAsking] = useState(false);
  // What was changed when the button was pressed: only about that there is something to say.
  const [touched, setTouched] = useState<readonly Brick[]>([]);
  const status = useQuery({ queryKey: STATUS_KEY, queryFn: () => callNative<Changed[]>("windows_look_status"), enabled: isDesktop(), retry: false, refetchOnWindowFocus: true, staleTime: 3000 });
  const restore = useMutation({
    mutationFn: () => callNative<Restored[]>("windows_look_restore_all"),
    // Everything the page shows about Windows is out of date now.
    onSettled: () => Promise.all([client.invalidateQueries({ queryKey: STATUS_KEY }), client.invalidateQueries({ queryKey: ["desktop-icons"] }), client.invalidateQueries({ queryKey: ["windows"] })]),
  });
  const changed = status.data ?? [];
  const results = restore.data?.filter((result) => result.error || touched.includes(result.brick)) ?? [];
  if (changed.length === 0 && results.length === 0 && !restore.isPending && !restore.error && !status.error) return null;

  const parts = list.format(changed.map((part) => NAMES[part.brick]));
  const since = changed.length > 0 ? day.format(Math.min(...changed.map((part) => part.since))) : "";
  const text = changed.length > 0 ? `Seit dem ${since} hat NOVA an Windows geändert: ${parts}. Wie es vorher war, ist gesichert.` : status.error ? `NOVA kann gerade nicht nachsehen, was geändert ist. ${status.error.message}` : "Windows sieht wieder aus wie vor NOVA.";
  return (
    <section aria-labelledby="windows-original" className="mt-1 mb-2 rounded-[18px] border border-line bg-white/[0.02] p-3.5">
      <div className="flex items-start gap-3">
        <span className="grid size-8 shrink-0 place-items-center rounded-[10px] border border-line bg-white/[0.04] text-fg-muted">
          <History size={15} aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <h3 id="windows-original" className="text-[13px] font-medium text-fg">
            Alles zurück auf Original
          </h3>
          <p className="mt-0.5 text-[12px] leading-relaxed text-fg-muted">{text}</p>
        </div>
      </div>
      {results.length > 0 && !restore.isPending && (
        <ul role="status" className="mt-3 space-y-1.5 border-t border-line pt-3">
          {results.map((result) => (
            <li key={result.brick} className="flex gap-2 text-[12px] leading-relaxed text-fg-muted">
              {result.error ? <TriangleAlert size={14} aria-hidden className="mt-0.5 shrink-0 text-warning" /> : <CircleCheck size={14} aria-hidden className="mt-0.5 shrink-0 text-success" />}
              <span>
                <b className="font-medium text-fg">{NAMES[result.brick]}:</b> {result.error ?? "wie vorher"}
              </span>
            </li>
          ))}
        </ul>
      )}
      {restore.error && (
        <p role="alert" className="mt-3 text-[12px] leading-relaxed text-danger">
          {restore.error.message}
        </p>
      )}
      {changed.length > 0 && (
        <Button size="sm" className="mt-3 w-full" disabled={restore.isPending} aria-haspopup="dialog" onClick={() => setAsking(true)}>
          {restore.isPending ? "Stellt zurück …" : results.length > 0 ? "Nochmal versuchen …" : "Alles zurück …"}
        </Button>
      )}
      <ConfirmDialog
        open={asking}
        title="Alles zurück auf Original?"
        description={`Windows bekommt genau das zurück, was vor NOVA da war: ${parts}. Vielleicht fragt Windows dich dabei einmal um Erlaubnis. NOVAs Design, das Dock und deine Widgets bleiben.`}
        confirmLabel="Alles zurück"
        cancelLabel="Abbrechen"
        onConfirm={() => {
          setTouched(changed.map((part) => part.brick));
          restore.mutate();
        }}
        onClose={() => setAsking(false)}
      />
    </section>
  );
}
