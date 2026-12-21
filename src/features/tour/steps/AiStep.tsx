import { Check, ExternalLink, KeyRound } from "lucide-react";
import { useMutation } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Button } from "@/components/ui/Button";
import { PROVIDERS, type ProviderId, useKeyStatus, useSaveKey } from "@/features/ai/api";
import { openWebPage } from "@/features/nova-assistant/api";
import { cn } from "@/lib/cn";
import { StepTitle, useStepAction } from "./frame";

/** An AI for what NOVA can't do alone. The key goes straight to Windows' credential store. */
export function AiStep() {
  const { data: keys } = useKeyStatus();
  const save = useSaveKey();
  const page = useMutation({ mutationFn: openWebPage });
  const [provider, setProvider] = useState<ProviderId>("anthropic");
  const [key, setKey] = useState("");
  const info = PROVIDERS.find((p) => p.id === provider)!;
  const connected = keys?.[provider] ?? false;
  const any = PROVIDERS.some((p) => keys?.[p.id]);
  useStepAction(any ? {} : { label: "Später", quiet: true });

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (key.trim()) save.mutate({ provider, key: key.trim() }, { onSuccess: () => setKey("") });
  };

  return (
    <div className="mx-auto flex min-h-full max-w-[600px] flex-col justify-center pb-6">
      <StepTitle title="Magst du eine KI dazunehmen?" centered>
        Dateien finden, Programme starten, Musik steuern: Das kann ich ohne. Für echte Gespräche und größere Aufgaben brauche ich eine KI, und die läuft über deinen eigenen Schlüssel.
      </StepTitle>
      <div role="radiogroup" aria-label="Welche KI" className="grid grid-cols-3 gap-1 rounded-[18px] border border-line bg-black/20 p-1">
        {PROVIDERS.map((p) => {
          const chosen = p.id === provider;
          return (
            <button
              key={p.id}
              type="button"
              role="radio"
              aria-checked={chosen}
              tabIndex={chosen ? 0 : -1}
              onClick={() => {
                setProvider(p.id);
                setKey("");
                save.reset();
                page.reset();
              }}
              className={cn("flex h-11 items-center justify-center gap-1.5 rounded-[14px] text-[14px] font-medium transition-colors duration-200", chosen ? "glass-pill text-fg" : "text-fg-muted hover:text-fg")}
            >
              {keys?.[p.id] && <Check size={14} className="text-success" aria-label="verbunden" />}
              {p.name}
            </button>
          );
        })}
      </div>
      <div className="mt-5 min-h-[124px]">
        {connected ? (
          <p role="status" className="flex h-12 items-center justify-center gap-2 text-[15px] font-medium text-fg">
            <Check size={17} className="text-success" aria-hidden /> {info.name} ist verbunden.
          </p>
        ) : (
          <>
            <form className="flex gap-2.5" onSubmit={submit}>
              <span className="relative min-w-0 flex-1">
                <KeyRound size={16} className="pointer-events-none absolute top-1/2 left-4 -translate-y-1/2 text-fg-subtle" aria-hidden />
                <input
                  type="password"
                  autoComplete="off"
                  value={key}
                  onChange={(event) => setKey(event.target.value)}
                  aria-label={`Schlüssel für ${info.name}`}
                  placeholder={info.keyHint}
                  className="h-12 w-full rounded-[16px] border border-line bg-black/25 pr-4 pl-11 text-[14.5px] text-fg outline-none select-text placeholder:text-fg-subtle focus:border-accent"
                />
              </span>
              <Button type="submit" variant="primary" className="h-12 px-6" disabled={!key.trim() || save.isPending}>
                {save.isPending ? "Verbinde …" : "Verbinden"}
              </Button>
            </form>
            {save.isError && (
              <p role="alert" className="mt-3 text-[13px] text-warning">
                Der Schlüssel ließ sich nicht speichern. Versuch es noch mal, oder hol es später in den Einstellungen nach.
              </p>
            )}
            <div className="mt-3 flex items-center justify-between gap-4">
              {page.isError ? (
                <p role="alert" className="text-[12.5px] leading-relaxed text-warning">
                  Die Seite ließ sich nicht öffnen: {info.keyUrl.replace("https://", "")}
                </p>
              ) : (
                <p className="text-[12.5px] leading-relaxed text-pretty text-fg-muted">Er bleibt geschützt auf diesem PC. Was Anfragen kosten, legt {info.name} fest.</p>
              )}
              <Button size="sm" variant="ghost" icon={<ExternalLink size={13} aria-hidden />} onClick={() => page.mutate(info.keyUrl)}>
                Schlüssel holen
              </Button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
