import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { CircleCheck, Clock, Hourglass, Mic, MessageSquareQuote, Trash2, TriangleAlert, UserRoundX } from "lucide-react";
import { useEffect, useState } from "react";
import { SettingLine, SliderRow } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { notifyError } from "@/features/notifications/store";
import { cn } from "@/lib/cn";
import { callNative, isDesktop } from "@/lib/native";
import { useUi } from "@/stores/ui";

/** Mirrors `ClosingView` in src-tauri/src/closing.rs. */
export interface ClosingView {
  config: { enabled: boolean; silenceSeconds: number; maxSeconds: number; notice: boolean };
  sttReady: boolean;
  relayConfigured: boolean;
  rounds: ClosingRound[];
}

export interface ClosingRound {
  id: string;
  server: string;
  channel: string;
  startedAt: number;
  endedAt: number | null;
  state: "asking" | "listening" | "done" | "silent" | "max" | "empty" | "ended" | "error";
  detail: string | null;
  informed: number;
  messages: { userId: string; speaker: string; saidAt: number; seconds: number; text: string; endsRound: boolean }[];
}

export const CLOSING_KEY = ["closing"];

/** How a round stands, in the tab's words. */
export function roundState(round: Pick<ClosingRound, "state" | "detail">): { text: string; tone: "live" | "ok" | "muted" | "warn" } {
  switch (round.state) {
    case "asking":
      return { text: "NOVA fragt gerade im Call", tone: "live" };
    case "listening":
      return { text: "NOVA hört zu …", tone: "live" };
    case "done":
      return { text: "Beendet mit „Das war's“", tone: "ok" };
    case "silent":
      return { text: "Beendet: niemand hat mehr etwas gesagt", tone: "muted" };
    case "max":
      return { text: "Beendet: Zeit abgelaufen", tone: "muted" };
    case "empty":
      return { text: "Beendet: alle haben den Call verlassen", tone: "muted" };
    case "ended":
      return { text: "Vom Relay beendet", tone: "muted" };
    default:
      return { text: `Abgebrochen${round.detail ? `: ${round.detail}` : ""}`, tone: "warn" };
  }
}

const time = (ms: number) => new Date(ms).toLocaleString("de-DE", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

/** Discord tab: what people said after „Bevor ich gehe …“, and how that round works. */
export function ClosingCard({ className }: { className?: string }) {
  const client = useQueryClient();
  const openSettings = useUi((s) => s.openSettings);
  const { data: view } = useQuery({ queryKey: CLOSING_KEY, queryFn: () => callNative<ClosingView>("closing_status"), enabled: isDesktop() });
  const [settings, setSettings] = useState(false);

  useEffect(() => {
    if (!isTauri()) return;
    const stop = listen("closing://changed", () => void client.invalidateQueries({ queryKey: CLOSING_KEY }));
    return () => void stop.then((unlisten) => unlisten()).catch(() => {});
  }, [client]);

  const save = (data: ClosingView) => client.setQueryData(CLOSING_KEY, data);
  const configure = useMutation({
    mutationFn: (update: Partial<ClosingView["config"]>) => callNative<ClosingView>("closing_configure", update),
    onSuccess: save,
    onError: (error) => notifyError("Das ließ sich nicht speichern", error),
  });
  const remove = useMutation({ mutationFn: (id: string) => callNative<ClosingView>("closing_delete", { id }), onSuccess: save });
  const clear = useMutation({ mutationFn: () => callNative<ClosingView>("closing_clear"), onSuccess: save });

  if (!view) return null;
  const { config } = view;
  return (
    <section aria-label="Abschlussnachrichten" className={cn("glass rounded-widget p-5", className)}>
      <header className="mb-3 flex h-8 items-center gap-2">
        <MessageSquareQuote size={15} strokeWidth={1.8} className="text-fg-subtle" aria-hidden />
        <h2 className="flex-1 truncate text-[13px] font-medium text-fg-muted">Abschlussnachrichten</h2>
        <Button size="sm" variant="ghost" onClick={() => setSettings(!settings)} aria-expanded={settings}>
          {settings ? "Fertig" : "Einstellungen"}
        </Button>
        {view.rounds.length > 0 && (
          <Button size="sm" variant="ghost" icon={<Trash2 size={13} aria-hidden />} disabled={clear.isPending} onClick={() => clear.mutate()}>
            Alle löschen
          </Button>
        )}
      </header>

      <p className="mb-3 text-[12px] leading-relaxed text-fg-subtle">
        Nach einer Ansage fragt NOVA: „Bevor ich gehe: Möchte mir noch jemand etwas mitteilen? Wenn ihr fertig mit eurer Nachricht seid, sagt bitte einfach: Das war's.“ Was die Leute im Call dann sagen, steht hier, mit Namen. Mitgeschrieben wird nur, wer die Frage gehört hat; die Erkennung läuft auf diesem PC, das Audio wird danach verworfen.
      </p>

      {!view.sttReady && config.enabled && (
        <p className="mb-3 flex items-start gap-2 rounded-xl border border-warning/30 bg-warning/10 px-3 py-2.5 text-[12.5px] text-warning">
          <TriangleAlert size={15} className="mt-0.5 shrink-0" aria-hidden />
          <span>
            Dafür braucht NOVA die Offline-Spracherkennung. Bis sie da ist, verlässt der Bot den Call nach der Ansage wie bisher.{" "}
            <button type="button" className="underline underline-offset-2" onClick={() => openSettings("local-ai")}>
              Einstellungen → Sprache auf diesem PC
            </button>
          </span>
        </p>
      )}

      {settings && (
        <div className="mb-4 rounded-xl border border-line bg-white/[0.03] px-4 py-2">
          <SettingLine label="Nach Nachrichten fragen" description="Nach jeder Ansage im Call. Aus: Der Bot geht nach der Ansage sofort, wie bisher.">
            <Switch label="Nach Nachrichten fragen" checked={config.enabled} disabled={configure.isPending} onChange={(enabled) => configure.mutate({ enabled })} />
          </SettingLine>
          <SettingLine label="Hinweis aufs Mitschreiben" description="Hängt „Was ihr jetzt sagt, schreibe ich für … auf.“ an die Frage, damit alle wissen, woran sie sind. Empfohlen." disabled={!config.enabled}>
            <Switch label="Hinweis aufs Mitschreiben" checked={config.notice} disabled={configure.isPending || !config.enabled} onChange={(notice) => configure.mutate({ notice })} />
          </SettingLine>
          <SliderRow
            label="Ende nach Stille"
            description="So lange darf niemand etwas sagen, dann verabschiedet sich NOVA."
            value={config.silenceSeconds}
            min={10}
            max={120}
            step={5}
            defaultValue={30}
            format={(v) => `${v} s`}
            disabled={!config.enabled}
            onChange={(silenceSeconds) => configure.mutate({ silenceSeconds })}
          />
          <SliderRow
            label="Höchstens"
            description="Die ganze Runde dauert nie länger; danach geht der Bot in jedem Fall."
            value={config.maxSeconds}
            min={30}
            max={300}
            step={15}
            defaultValue={120}
            format={(v) => `${v} s`}
            disabled={!config.enabled}
            onChange={(maxSeconds) => configure.mutate({ maxSeconds })}
          />
        </div>
      )}

      {view.rounds.length === 0 ? (
        <p className="py-6 text-center text-[13px] text-fg-subtle">Noch keine Nachrichten. Sag z. B. „Sag im Call, dass ich gleich komme“.</p>
      ) : (
        <ul className="space-y-3">
          {view.rounds.map((round) => {
            const state = roundState(round);
            const StateIcon = state.tone === "live" ? Mic : state.tone === "ok" ? CircleCheck : state.tone === "warn" ? TriangleAlert : round.state === "empty" ? UserRoundX : round.state === "max" ? Hourglass : Clock;
            return (
              <li key={round.id} className="rounded-xl border border-line bg-white/[0.03] p-3.5">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-fg">
                    {round.channel || "Call"} <span className="font-normal text-fg-subtle">· {round.server || "Discord"}</span>
                  </span>
                  <span className="text-[11.5px] text-fg-subtle tabular-nums">{time(round.startedAt)}</span>
                  <span
                    className={cn(
                      "flex items-center gap-1 rounded-full px-2 py-0.5 text-[11.5px] font-medium",
                      state.tone === "live" && "bg-accent/15 text-accent",
                      state.tone === "ok" && "bg-success/15 text-success",
                      state.tone === "muted" && "bg-white/[0.06] text-fg-muted",
                      state.tone === "warn" && "bg-warning/15 text-warning",
                    )}
                  >
                    <StateIcon size={12} aria-hidden />
                    {state.text}
                  </span>
                  {round.endedAt !== null && (
                    <button type="button" aria-label="Diese Runde löschen" className="text-fg-subtle hover:text-fg" onClick={() => remove.mutate(round.id)}>
                      <Trash2 size={13} aria-hidden />
                    </button>
                  )}
                </div>
                {round.messages.length === 0 ? (
                  <p className="mt-2 text-[12.5px] text-fg-subtle">{round.state === "listening" || round.state === "asking" ? "Noch hat niemand etwas gesagt." : "Niemand hatte noch etwas."}</p>
                ) : (
                  <ul className="mt-2.5 space-y-2">
                    {round.messages.map((message) => (
                      <li key={`${message.saidAt}-${message.userId}-${message.text.slice(0, 12)}`} className="flex gap-2.5">
                        <span className="flex size-7 shrink-0 items-center justify-center rounded-full bg-[#5865F2]/25 text-[11px] font-semibold text-fg" aria-hidden>
                          {message.speaker.slice(0, 1).toUpperCase()}
                        </span>
                        <span className="min-w-0">
                          <span className="text-[12px] font-medium text-fg">{message.speaker}</span>{" "}
                          <span className="text-[11px] text-fg-subtle tabular-nums">{new Date(message.saidAt).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit", second: "2-digit" })}</span>
                          <span className="block text-[13px] leading-relaxed text-fg">„{message.text}“</span>
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
