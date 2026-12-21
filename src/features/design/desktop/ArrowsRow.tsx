import { useMutation, useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { useState } from "react";
import { SettingLine } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { ConfirmDialog } from "@/components/ui/ConfirmDialog";
import { Switch } from "@/components/ui/Switch";
import { notify, notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { callNative } from "@/lib/native";
import { type Answer, type DeskScan, SCAN_KEY, STATUS_KEY } from "./icons";

/** What an Explorer restart costs; the same words wherever NOVA asks for one. */
export const RESTART_COSTS = "Taskleiste und Desktop sind ein paar Sekunden weg und kommen von allein wieder. Offene Ordnerfenster schließen sich, und laufende Kopiervorgänge im Explorer brechen ab. Deine Programme bleiben offen.";

/** The little arrow Windows puts on every shortcut, for the whole PC. */
export function ArrowsRow({ arrows }: { arrows: DeskScan["arrows"] }) {
  const client = useQueryClient();
  const [asking, setAsking] = useState(false);
  const [later, setLater] = useState(false);
  const refresh = () => Promise.all([client.invalidateQueries({ queryKey: SCAN_KEY }), client.invalidateQueries({ queryKey: STATUS_KEY })]);
  const set = useMutation({
    mutationFn: (hidden: boolean) => callNative<Answer>("windows_arrows_set", { hidden }),
    onSuccess: (answer) => {
      setLater(false);
      if (answer === "cancelled") notify("Die Pfeile bleiben, wie sie sind", { body: "Windows hat kein Ja bekommen." });
      if (answer === "failed") notifyError("Die Pfeile ließen sich nicht ändern", new Error("Windows hat es trotz Erlaubnis abgelehnt. Es ist alles wie vorher."));
    },
    onError: (error) => notifyError("Die Pfeile ließen sich nicht ändern", error),
    onSettled: refresh,
  });
  const restart = useMutation({
    mutationFn: () => callNative<void>("windows_explorer_restart"),
    onError: (error) => notifyError("Der Explorer ließ sich nicht neu starten", error),
    onSettled: refresh,
  });
  // While Windows asks, the switch already says what is wished for.
  const hidden = set.isPending ? set.variables : arrows.state === "hidden";
  return (
    <div className="border-t border-line py-3.5">
      <SettingLine label="Pfeile auf Verknüpfungen ausblenden" description={arrows.state === "other" ? "Ein anderes Programm hat hier schon sein eigenes Zeichen gesetzt. NOVA merkt es sich und kann es zurückgeben." : "Gilt für den ganzen PC. Windows fragt dich dafür einmal um Erlaubnis."}>
        <Switch label="Pfeile auf Verknüpfungen ausblenden" checked={hidden} disabled={set.isPending || restart.isPending} onChange={(on) => set.mutate(on)} />
      </SettingLine>
      {arrows.pending && (
        <div role="status" className="mt-3 rounded-[14px] border border-line bg-white/[0.03] p-3">
          <p className="text-[12px] leading-relaxed text-fg-muted">
            {arrows.state === "hidden" ? "Die Pfeile verschwinden" : "Die Pfeile kommen zurück"}, {later ? "wenn du dich das nächste Mal bei Windows anmeldest." : "sobald der Explorer neu startet oder du dich das nächste Mal anmeldest."}
          </p>
          {!later && (
            <div className="mt-2.5 flex gap-2">
              <Button size="sm" disabled={restart.isPending} aria-haspopup="dialog" icon={<RefreshCw size={13} aria-hidden className={cn(restart.isPending && "animate-spin")} />} onClick={() => setAsking(true)}>
                {restart.isPending ? "Startet neu" : "Jetzt neu starten …"}
              </Button>
              <Button size="sm" variant="ghost" disabled={restart.isPending} onClick={() => setLater(true)}>
                Später
              </Button>
            </div>
          )}
        </div>
      )}
      <ConfirmDialog open={asking} title="Explorer neu starten?" description={RESTART_COSTS} confirmLabel="Neu starten" cancelLabel="Abbrechen" onConfirm={() => restart.mutate()} onClose={() => setAsking(false)} />
    </div>
  );
}
