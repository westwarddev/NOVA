import { Check, Mic, MicOff, Play, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useState } from "react";
import { Button, IconButton } from "@/components/ui/Button";
import { Switch } from "@/components/ui/Switch";
import { useAgent } from "@/features/nova-assistant/AgentSettings";
import { roundSize } from "@/features/nova-assistant/problems";
import { openVoiceSettings, speak, useVoice } from "@/features/nova-assistant/voice";
import type { SettingsPage } from "@/features/nova-assistant/wake";
import { useProfile } from "@/features/profile/useProfile";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { useIslandSwitch } from "../switches";
import { StepTitle, useStepAction } from "./frame";
import { MOMENTS, useHeyNova, useMicrophone, useSpeechSetup } from "./speech";

const TRY = "Hey NOVA, wie spät ist es?";

/** Talking with NOVA: try the microphone, get its own voice and hearing, be reachable by name. */
export function SpeakStep() {
  const desktop = isDesktop();
  const speech = useSpeechSetup();
  const hey = useHeyNova();
  const { status: agent } = useAgent();
  const [answer, setAnswer] = useState<string | null>(null);
  const prefs = agent?.prefs;
  /** Only with a voice that is here: speaking without one would start its download. */
  const say = (text: string) => {
    if (prefs && speech.setup?.voiceReady) void speak(text, prefs, "test", true);
  };
  const microphone = useMicrophone(() => {
    const text = `Es ist ${new Date().toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })} Uhr.`;
    setAnswer(text);
    say(text);
  });
  useStepAction({});

  return (
    <>
      <StepTitle title="Sprich mit mir.">Nur, wenn du magst. Tippen geht immer genauso.</StepTitle>
      <Try
        microphone={microphone}
        answer={answer}
        phrase={hey.status?.phrase}
        onStart={() => {
          setAnswer(null);
          microphone.start();
        }}
        disabled={!desktop}
      />
      <div className="mt-3.5 grid grid-cols-2 gap-3.5">
        <OwnVoice speech={speech} disabled={!desktop} onListen={say} />
        <HeyNova hey={hey} disabled={!desktop} />
      </div>
    </>
  );
}

/** The microphone's last moments as bars, the newest at the right. */
function Levels({ levels, live }: { levels: readonly number[]; live: boolean }) {
  const speaking = useVoice((s) => s.mode === "speaking") && !live;
  return (
    <div role="meter" aria-label="Mikrofon-Pegel" aria-valuemin={0} aria-valuemax={1} aria-valuenow={Math.round((levels.at(-1) ?? 0) * 100) / 100} className="flex h-[64px] items-center justify-center gap-[5px]">
      {levels.map((level, i) => {
        // Softer towards both ends, so the row has no hard edge.
        const edge = 1 - Math.abs(i / (MOMENTS - 1) - 0.5) * 1.5;
        return (
          <span
            key={i}
            className={cn("w-[4px] origin-center rounded-full transition-[height,background-color] duration-150 ease-out", live ? "bg-accent" : "bg-white/25", speaking && "animate-[nova-eq_0.9s_ease-in-out_infinite] bg-accent")}
            style={{ height: speaking ? "60%" : `${Math.max(6, level * 100)}%`, opacity: 0.25 + 0.75 * edge, animationDelay: speaking ? `${(i % 9) * -90}ms` : undefined }}
          />
        );
      })}
    </div>
  );
}

function SettingsLink({ page, children }: { page: SettingsPage; children: ReactNode }) {
  return (
    <button type="button" onClick={() => openVoiceSettings(page)} className="font-medium text-fg underline underline-offset-2">
      {children}
    </button>
  );
}

function Try({ microphone, answer, phrase, onStart, disabled }: { microphone: ReturnType<typeof useMicrophone>; answer: string | null; phrase: NonNullable<ReturnType<typeof useHeyNova>["status"]>["phrase"] | undefined; onStart: () => void; disabled: boolean }) {
  const { open, levels, audible, quiet, understood, greeted, failed, stop } = microphone;
  // The name can't be recognized here right now; the level still shows whether the microphone works.
  const deaf = phrase?.state === "unavailable" ? phrase : null;

  const headline = answer ?? (open ? (greeted ? "Ja?" : deaf ? (audible ? "Ich höre dich." : "Sag irgendwas.") : `Sag: „${TRY}“`) : "Höre ich dich?");
  const detail: ReactNode = answer ? (
    "So einfach geht das."
  ) : failed ? (
    <>
      Ich komme gerade nicht an dein Mikrofon. <SettingsLink page="privacy-microphone">In Windows nachsehen</SettingsLink>
    </>
  ) : !open ? (
    disabled ? (
      "Das geht nur in der NOVA-App auf deinem PC."
    ) : (
      "Das Mikrofon geht nur auf, wenn du hier klickst. Aufgenommen wird nichts."
    )
  ) : deaf ? (
    <>
      {deaf.message} {deaf.settings && <SettingsLink page={deaf.settings}>In Windows öffnen</SettingsLink>}
    </>
  ) : quiet ? (
    <>
      Noch ist es ganz still. <SettingsLink page="privacy-microphone">Mikrofon in Windows prüfen</SettingsLink>
    </>
  ) : understood && !greeted ? (
    `Verstanden: „${understood}“. Fang mit „Hey NOVA“ an.`
  ) : audible ? (
    "Dein Mikrofon geht. Ich höre zu."
  ) : (
    "Ich höre zu."
  );

  return (
    <section aria-label="Mikrofon ausprobieren" className={cn("flex flex-col items-center rounded-[24px] border px-8 pt-5 pb-6 text-center transition-[background-color,border-color] duration-500", open || answer ? "border-accent/50 bg-accent/[0.07]" : "border-line bg-black/20")}>
      <Levels levels={levels} live={open} />
      <AnimatePresence mode="wait" initial={false}>
        <motion.p key={headline} initial={{ opacity: 0, y: 6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }} transition={{ duration: 0.18 }} className="mt-3 text-[22px] font-semibold tracking-[-0.015em] text-fg">
          {headline}
        </motion.p>
      </AnimatePresence>
      <p aria-live="polite" className={cn("mt-1 min-h-5 text-[13px]", failed || deaf || quiet ? "text-warning" : "text-fg-muted")}>
        {detail}
      </p>
      <Button className="mt-4" variant={open ? "secondary" : answer ? "secondary" : "primary"} disabled={disabled} icon={open ? <MicOff size={16} aria-hidden /> : <Mic size={16} aria-hidden />} onClick={open ? stop : onStart}>
        {open ? "Beenden" : answer || failed ? "Noch mal" : "Mikrofon ausprobieren"}
      </Button>
    </section>
  );
}

function Card({ title, children, control }: { title: string; children: ReactNode; control?: ReactNode }) {
  return (
    <section className="flex min-h-[92px] items-center gap-4 rounded-[20px] border border-line bg-white/[0.03] px-5 py-4">
      <div className="min-w-0 flex-1">
        <h3 className="text-[14.5px] font-semibold text-fg">{title}</h3>
        <div className="mt-0.5 text-[12.5px] leading-snug text-pretty text-fg-muted">{children}</div>
      </div>
      {control}
    </section>
  );
}

function OwnVoice({ speech, disabled, onListen }: { speech: ReturnType<typeof useSpeechSetup>; disabled: boolean; onListen: (text: string) => void }) {
  const { setup, bytes, unknown, failed, asking, load, cancel, retry } = speech;
  const profile = useProfile();
  const title = setup?.hearing === "windows" ? "Meine eigene Stimme" : "Meine Stimme und mein Gehör";
  if (disabled || (!setup && !unknown)) return <Card title={title}>Beides läuft ganz auf deinem PC, auch ohne Internet.</Card>;
  if (!setup)
    return (
      <Card title={title} control={<Button size="sm" onClick={retry}>Nochmal</Button>}>
        Ich konnte gerade nicht nachsehen, was schon da ist.
      </Card>
    );
  const { work } = setup;
  if (work.state === "loading")
    return (
      <Card title={title} control={<IconButton size="sm" label="Laden abbrechen" onClick={cancel}><X size={15} aria-hidden /></IconButton>}>
        <span className="flex justify-between gap-3">
          <span>Du kannst schon weitermachen.</span>
          <span className="font-medium text-fg tabular-nums">{work.percent} %</span>
        </span>
        <span className="mt-2 block h-1.5 overflow-hidden rounded-full bg-white/[0.1]" role="progressbar" aria-label="Stimme und Gehör werden geladen" aria-valuemin={0} aria-valuemax={100} aria-valuenow={work.percent}>
          <span className="block h-full rounded-full bg-accent transition-[width] duration-500 ease-out" style={{ width: `${work.percent}%` }} />
        </span>
      </Card>
    );
  if (bytes === 0)
    return !setup.hears ? (
      <Card title={title}>
        Zum Zuhören fehlt noch die Spracherkennung von Windows. <SettingsLink page="privacy-speech">In Windows einschalten</SettingsLink>
      </Card>
    ) : (
      <Card
        title={title}
        control={
          <Button size="sm" icon={<Play size={13} aria-hidden />} onClick={() => onListen(`Hallo${profile.firstName ? ` ${profile.firstName}` : ""}, schön, dich kennenzulernen.`)}>
            Anhören
          </Button>
        }
      >
        <span className="inline-flex items-center gap-1.5">
          <Check size={13} strokeWidth={2.6} className="text-success" aria-hidden /> Alles da, auch ohne Internet.
        </span>
      </Card>
    );
  const problem = work.state === "failed" ? work.message : failed ? "Der Download ließ sich nicht starten." : null;
  return (
    <Card
      title={title}
      control={
        <Button size="sm" disabled={asking} onClick={load}>
          {problem ? "Nochmal" : `Laden, ${roundSize(bytes)}`}
        </Button>
      }
    >
      {problem ? <span role="alert" className="text-warning">{problem}</span> : setup.hearing === "windows" ? "Klingt natürlich und läuft ganz auf deinem PC." : "Klingt natürlich, versteht mehr und läuft ganz auf deinem PC."}
    </Card>
  );
}

function HeyNova({ hey, disabled }: { hey: ReturnType<typeof useHeyNova>; disabled: boolean }) {
  const island = useIslandSwitch();
  const { status, on, ready, failed, set } = hey;
  // NOVA's answers show there also while it is switched off; nobody should wonder where it comes from.
  const comes = on && island.ready && !island.on;
  const deaf = on && status?.phrase.state === "unavailable" ? status.phrase : null;

  return (
    <Card title="Auf „Hey NOVA“ hören" control={<Switch label="Auf „Hey NOVA“ hören" checked={on} disabled={disabled || !ready} onChange={set} />}>
      {failed && !disabled ? (
        <span role="alert" className="text-warning">Das hat gerade nicht geklappt. Versuch es noch mal.</span>
      ) : deaf ? (
        <span className="text-warning">
          {deaf.message} {deaf.settings && <SettingsLink page={deaf.settings}>In Windows öffnen</SettingsLink>}
        </span>
      ) : (
        <>
          Das Mikrofon bleibt dafür an. Geprüft wird nur hier auf dem PC, gespeichert nichts.
          {comes && " Deine Island ist aus: Sie kommt dann nur, solange ich zuhöre, antworte oder dich etwas frage."}
        </>
      )}
    </Card>
  );
}
