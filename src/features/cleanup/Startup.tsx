import { useQueryClient } from "@tanstack/react-query";
import { Lock } from "lucide-react";
import { useState } from "react";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { count, setAutostart, type StartupApp, TIDY_SCAN_KEY, type TidyScan } from "./api";
import { Detail } from "./parts";

/** "4 Programme · 1 aus" */
export function startupWords(apps: readonly StartupApp[]): string {
  const off = apps.filter((app) => !app.enabled).length;
  return `${count(apps.length, "Programm", "Programme")}${off > 0 ? ` · ${off} aus` : ""}`;
}

/** What starts with Windows. This account's entries get Windows' own switch; the others are shown. */
export function Startup({ apps, onBack }: { apps: StartupApp[]; onBack: () => void }) {
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const id = (app: StartupApp) => `${app.scope}:${app.name}`;

  const toggle = async (app: StartupApp, enabled: boolean) => {
    setBusy(id(app));
    try {
      const now = await setAutostart(app.name, enabled);
      // The page shows it at once; a fresh look at the whole PC isn't needed for one switch.
      queryClient.setQueryData<TidyScan>(TIDY_SCAN_KEY, (scan) => scan && { ...scan, startup: scan.startup.map((entry) => (id(entry) === id(app) ? { ...entry, enabled: now } : entry)) });
    } catch (error) {
      notifyError(`${app.name} ließ sich nicht umschalten`, error);
    } finally {
      setBusy(null);
    }
  };

  return (
    <Detail
      title="Startet mit Windows"
      description="Je mehr hier an ist, desto länger braucht dein PC nach dem Einschalten."
      onBack={onBack}
      actions={<span className="text-[12.5px] text-fg-subtle tabular-nums">{startupWords(apps)}</span>}
    >
      <div className="glass rounded-widget px-5 py-3">
        {apps.length > 0 ? (
          <ul className="grid grid-cols-1 gap-x-10 min-[1200px]:grid-cols-2">
            {apps.map((app) => {
              const fixed = app.own ? "NOVA selbst: in den Einstellungen" : app.scope === "machine" ? "Für alle Benutzer: nur in Windows änderbar" : null;
              return (
                <li key={id(app)} className="flex min-h-[52px] items-center gap-3 border-b border-line py-2">
                  <span className="min-w-0 flex-1">
                    <span className={cn("block truncate text-[13px]", app.enabled ? "text-fg" : "text-fg-subtle")} title={app.name}>
                      {app.name}
                    </span>
                    {fixed && <span className="block truncate text-[11.5px] text-fg-subtle">{fixed}</span>}
                  </span>
                  {fixed ? (
                    <span className="flex shrink-0 items-center gap-1.5 text-[11.5px] font-medium text-fg-subtle">
                      <Lock size={11} strokeWidth={2.4} aria-hidden />
                      {app.enabled ? "An" : "Aus"}
                    </span>
                  ) : (
                    <Switch checked={app.enabled} label={`${app.name} mit Windows starten`} disabled={busy === id(app)} onChange={(enabled) => void toggle(app, enabled)} />
                  )}
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="py-2 text-[13px] text-fg-muted">Nichts startet von selbst mit Windows.</p>
        )}
        <p className="mt-3 mb-1 max-w-[720px] text-[12.5px] leading-relaxed text-fg-subtle">
          Was du ausschaltest, bleibt in der Liste und lässt sich jederzeit wieder einschalten, hier oder in Windows unter Einstellungen, Apps, Autostart.
        </p>
      </div>
    </Detail>
  );
}
