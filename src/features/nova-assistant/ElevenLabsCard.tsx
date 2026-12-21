import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AudioLines, Search } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { VoiceIcon } from "@/components/icons";
import { SegmentedControl, SettingCard, SettingLine } from "@/components/settings-kit";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { MeterBar } from "@/components/ui/Meter";
import { notifyError } from "@/features/notifications/store";
import { FIELD } from "@/features/settings/SettingsLayout";
import { cn } from "@/lib/cn";
import { callNative, isDesktop } from "@/lib/native";
import { OnlineVoiceKeyRow, useOnlineVoices, VoiceRow } from "./OnlineVoiceSettings";
import type { AgentPrefs, VoiceQuality } from "./types";
import { stopSpeaking, useVoice } from "./voice";

/** The plan and the month's credits; mirrors `ElevenAccount`. */
export interface ElevenAccount {
  tier: string;
  used: number;
  limit: number;
  /** Unix seconds. */
  resetsAt: number | null;
}

/** A German voice from ElevenLabs' library; mirrors `LibraryVoice`. */
export interface LibraryVoice {
  ownerId: string;
  voiceId: string;
  name: string;
  gender: string;
  age: string;
  accent: string;
  descriptive: string;
  useCase: string;
  preview: string | null;
  clonedBy: number;
  free: boolean;
  added: boolean;
}

interface LibraryPage {
  voices: LibraryVoice[];
  hasMore: boolean;
}

const ACCOUNT_KEY = ["assistant", "elevenlabsAccount"] as const;
const VOICES_KEY = ["assistant", "elevenlabsVoices"] as const;

const QUALITIES = [
  { value: "expressive", label: "Ausdrucksstark" },
  { value: "best", label: "Beste" },
] as const satisfies readonly { value: VoiceQuality; label: string }[];

const QUALITY_HELP: Record<VoiceQuality, string> = {
  expressive: "Eleven v4 Turbo: ElevenLabs' ausdrucksstärkste Stimme, die trotzdem sofort antwortet, und sie braucht nur halb so viel Guthaben wie „Beste“ (mit dem kostenlosen Konto 20.000 Zeichen im Monat). Die beste Wahl für Gespräche.",
  best: "Eleven v4: so natürlich und gefühlvoll wie es geht. Setzt einen Moment später ein und braucht doppelt so viel Guthaben (mit dem kostenlosen Konto 10.000 Zeichen im Monat).",
};

/** ElevenLabs' English words for a voice, as people here say them. */
const WORDS: Record<string, string> = {
  female: "Frau",
  male: "Mann",
  neutral: "neutral",
  young: "jung",
  middle_aged: "mittleres Alter",
  old: "älter",
  calm: "ruhig",
  confident: "selbstbewusst",
  warm: "warm",
  deep: "tief",
  professional: "professionell",
  casual: "locker",
  friendly: "freundlich",
  energetic: "energisch",
  soft: "sanft",
  crisp: "klar",
  raspy: "rau",
  husky: "rauchig",
  mature: "reif",
  pleasant: "angenehm",
  upbeat: "fröhlich",
  formal: "förmlich",
  relaxed: "entspannt",
  smooth: "weich",
  gentle: "sanft",
  serious: "ernst",
  cheerful: "fröhlich",
  natural: "natürlich",
  standard: "Hochdeutsch",
  german: "deutsch",
  austrian: "österreichisch",
  swiss: "schweizerisch",
  bavarian: "bayerisch",
  conversational: "Gespräch",
  narrative_story: "Erzählen",
  informative_educational: "Erklären",
  social_media: "Social Media",
  characters_animation: "Figuren",
  entertainment_tv: "Unterhaltung",
  advertisement: "Werbung",
};

export function word(english: string): string {
  return WORDS[english.toLowerCase()] ?? english;
}

/** What to know about a library voice in one line: "Frau · jung · ruhig · 5.321× genutzt". */
export function libraryDetail(voice: Pick<LibraryVoice, "gender" | "age" | "descriptive" | "accent" | "clonedBy">): string {
  const parts = [voice.gender, voice.age, voice.descriptive, voice.accent && voice.accent !== "standard" ? voice.accent : ""].filter(Boolean).map(word);
  if (voice.clonedBy > 0) parts.push(`${voice.clonedBy.toLocaleString("de-DE")}× genutzt`);
  return parts.join(" · ");
}

/** "1.240 von 10.000 Credits genutzt, neu am 1. Januar". */
export function accountLine(account: ElevenAccount): string {
  const used = `${account.used.toLocaleString("de-DE")} von ${account.limit.toLocaleString("de-DE")} Credits genutzt`;
  if (!account.resetsAt) return used;
  const date = new Date(account.resetsAt * 1000).toLocaleDateString("de-DE", { day: "numeric", month: "long" });
  return `${used}, neu am ${date}`;
}

/** Plays ElevenLabs' free samples, one at a time; a second click stops. */
function usePreview() {
  const [playing, setPlaying] = useState<string | null>(null);
  const context = useRef<AudioContext | null>(null);
  const source = useRef<AudioBufferSourceNode | null>(null);
  const stop = () => {
    source.current?.stop();
    source.current = null;
    setPlaying(null);
  };
  useEffect(() => () => source.current?.stop(), []);
  /** Plays `bytes` (MP3) or the sample at `url`. */
  const play = async (id: string, from: { url: string } | { bytes: ArrayBuffer }) => {
    stop();
    stopSpeaking();
    setPlaying(id);
    try {
      const bytes = "bytes" in from ? from.bytes : await callNative<ArrayBuffer>("elevenlabs_preview", { url: from.url });
      context.current ??= new AudioContext();
      const buffer = await context.current.decodeAudioData(bytes);
      const node = context.current.createBufferSource();
      node.buffer = buffer;
      node.connect(context.current.destination);
      node.onended = () => setPlaying((now) => (now === id ? null : now));
      source.current?.stop();
      source.current = node;
      node.start();
    } catch (error) {
      setPlaying(null);
      notifyError("Die Hörprobe ließ sich nicht abspielen", error);
    }
  };
  const toggle = async (id: string, url: string) => {
    if (playing === id) stop();
    else await play(id, { url });
  };
  return { playing, toggle, play };
}

/** ElevenLabs refused a library voice because the account is free (see LIBRARY_NEEDS_PLAN). */
export function needsPlan(error: unknown): boolean {
  return String(error instanceof Error ? error.message : error).includes("kostenlosen Konto");
}

interface ElevenLabsCardProps {
  prefs: AgentPrefs | undefined;
  update: (patch: Partial<AgentPrefs>) => void;
  /** The sample NOVA speaks with a voice (costs credits). */
  playing: string | null;
  onListen: (voice: string) => void;
}

/** Settings → Sprache auf diesem PC: ElevenLabs, NOVA's most natural voices. */
export function ElevenLabsCard({ prefs, update, playing, onListen }: ElevenLabsCardProps) {
  const { keys, elevenlabs } = useOnlineVoices();
  const connected = keys?.elevenlabs ?? false;
  const account = useQuery({ queryKey: ACCOUNT_KEY, queryFn: () => callNative<ElevenAccount | null>("elevenlabs_account"), enabled: isDesktop() && connected, staleTime: 60_000, retry: false });
  const problem = useVoice((s) => s.onlineVoiceProblem);
  const preview = usePreview();
  const current = prefs?.voice ?? "";
  const quality: VoiceQuality = prefs?.voiceQuality ?? "expressive";
  const onEleven = current.startsWith("online:elevenlabs:");
  // A free account learns here that library voices only play their samples (ElevenLabs' rule).
  const [libraryLocked, setLibraryLocked] = useState(false);
  const trying = useMutation({
    mutationFn: async (voiceId: string) => ({ voiceId, audio: await callNative<ArrayBuffer>("elevenlabs_try_voice", { voiceId }) }),
    onSuccess: ({ voiceId, audio }) => {
      update({ voice: `online:elevenlabs:${voiceId}` });
      void preview.play(`try:${voiceId}`, { bytes: audio });
    },
    onError: (error) => {
      if (needsPlan(error)) setLibraryLocked(true);
      notifyError("Diese Stimme kann NOVA nicht nehmen", error);
    },
  });
  const choose = (voiceId: string) => trying.mutate(voiceId);
  const tryingNow = trying.isPending ? trying.variables : null;

  return (
    <SettingCard
      title="ElevenLabs"
      description="NOVAs natürlichste Stimmen: so echt, dass man vergisst, dass es eine KI ist. Sie brauchen das Internet und ein kostenloses Konto. Fällt ElevenLabs aus oder ist das Guthaben leer, spricht NOVA mit seiner eigenen Stimme weiter."
      icon={VoiceIcon}
    >
      {problem && onEleven && (
        <p role="alert" className="pb-3.5 text-[12px] text-warning">
          ElevenLabs hat gerade nicht funktioniert, deshalb ist eine andere Stimme eingesprungen: {problem}
        </p>
      )}
      <OnlineVoiceKeyRow service="elevenlabs" />
      {connected && account.data && (
        <SettingLine label="Guthaben" description={`${account.data.tier === "free" ? "Kostenloses Konto" : `Tarif ${account.data.tier}`}: ${accountLine(account.data)}.`} stacked>
          <MeterBar percent={(account.data.used / Math.max(1, account.data.limit)) * 100} label="ElevenLabs-Guthaben genutzt" />
        </SettingLine>
      )}
      {connected && account.isError && <p className="py-3 text-[12px] leading-relaxed text-fg-muted">Guthaben: {account.error instanceof Error ? account.error.message : String(account.error)}</p>}
      {connected && (
        <SettingLine label="Qualität" description={QUALITY_HELP[quality]} stacked>
          <SegmentedControl label="Qualität der ElevenLabs-Stimme" value={quality} options={QUALITIES} onChange={(voiceQuality) => update({ voiceQuality })} />
        </SettingLine>
      )}
      {connected && (
        <div className="py-3.5">
          <div className="flex items-center justify-between gap-3 pb-2">
            <h4 className="text-[13px] font-medium text-fg">Deine Stimmen</h4>
            {onEleven && (
              <Button size="sm" variant="ghost" icon={<AudioLines size={13} aria-hidden />} onClick={() => onListen(current)}>
                {playing === current ? "Stopp" : "So klingt NOVA"}
              </Button>
            )}
          </div>
          <ul data-setting="ElevenLabs-Stimmen" className="space-y-1.5">
            {elevenlabs.map((voice) => {
              const value = `online:elevenlabs:${voice.id}`;
              const listen = voice.preview;
              return (
                <VoiceRow
                  key={voice.id}
                  name={voice.name}
                  detail={[voice.gender, voice.description, voice.accent].filter(Boolean).map((w) => word(w!)).join(" · ") || undefined}
                  chosen={current === value}
                  playing={preview.playing === value || preview.playing === `try:${voice.id}` || playing === value}
                  usable={tryingNow === null}
                  listenable
                  chooseLabel={tryingNow === voice.id ? "Spricht …" : "Nehmen"}
                  onListen={() => (listen ? void preview.toggle(value, listen) : onListen(value))}
                  onChoose={() => choose(voice.id)}
                />
              );
            })}
          </ul>
        </div>
      )}
      {connected && (
        <LibraryBrowser
          free={account.data?.tier === "free"}
          locked={libraryLocked || account.data?.tier === "free"}
          planKnown={account.data !== undefined && account.data !== null}
          current={current}
          preview={preview}
          busy={tryingNow !== null}
          onChoose={choose}
        />
      )}
    </SettingCard>
  );
}

const GENDERS = [
  { value: "all", label: "Alle" },
  { value: "female", label: "Frauen" },
  { value: "male", label: "Männer" },
] as const;

/** German voices from ElevenLabs' library: listen for free, take one with a click. */
interface LibraryBrowserProps {
  /** A free account: voices kept for paying ones are left out. */
  free: boolean;
  /** Library voices can only be listened to here (a free account). */
  locked: boolean;
  /** The plan is known (the key may read it). */
  planKnown: boolean;
  current: string;
  preview: ReturnType<typeof usePreview>;
  /** A voice is being tried. */
  busy: boolean;
  onChoose: (voiceId: string) => void;
}

function LibraryBrowser({ free, locked, planKnown, current, preview, busy, onChoose }: LibraryBrowserProps) {
  const client = useQueryClient();
  const [gender, setGender] = useState<(typeof GENDERS)[number]["value"]>("all");
  const [conversational, setConversational] = useState(true);
  const [typed, setTyped] = useState("");
  const [search, setSearch] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), 400);
    return () => clearTimeout(timer);
  }, [typed]);
  const library = useInfiniteQuery({
    queryKey: ["assistant", "elevenlabsLibrary", gender, conversational, search],
    queryFn: ({ pageParam }) => callNative<LibraryPage>("elevenlabs_library", { gender: gender === "all" ? null : gender, conversational, search: search || null, page: pageParam }),
    initialPageParam: 0,
    getNextPageParam: (last, pages) => (last.hasMore ? pages.length : undefined),
    enabled: isDesktop(),
    staleTime: 10 * 60_000,
    retry: false,
  });
  const take = useMutation({
    mutationFn: (voice: LibraryVoice) => callNative<string>("elevenlabs_add_voice", { ownerId: voice.ownerId, voiceId: voice.voiceId, name: voice.name }),
    onSuccess: (voiceId) => {
      onChoose(voiceId);
      void client.invalidateQueries({ queryKey: VOICES_KEY });
    },
    onError: (error) => notifyError("Die Stimme ließ sich nicht übernehmen", error),
  });
  // A free account can't use the voices their owners keep for paying ones.
  const voices = (library.data?.pages ?? []).flatMap((page) => page.voices).filter((voice) => !free || voice.free);

  return (
    <div className="border-t border-line pt-3.5">
      <h4 className="text-[13px] font-medium text-fg">Deutsche Stimmen entdecken</h4>
      <p className="mt-0.5 text-[12px] leading-relaxed text-fg-muted">
        Aus der ElevenLabs-Bibliothek, die beliebtesten zuerst. Anhören kostet nichts.{" "}
        {locked
          ? "Sprechen darf NOVA mit diesen Stimmen aber erst ab dem Starter-Abo, das ist ElevenLabs' Regel für kostenlose Konten. ElevenLabs' eigene Stimmen oben gehen immer."
          : planKnown
            ? "„Nehmen“ legt die Stimme in dein Konto, NOVA sagt einen Satz damit, und sie ist NOVAs Stimme."
            : "Mit dem kostenlosen ElevenLabs-Konto lassen sie sich nur anhören; sprechen darf NOVA mit ihnen ab dem Starter-Abo."}
      </p>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <SegmentedControl label="Stimmen von" value={gender} options={GENDERS} onChange={setGender} />
        <button
          type="button"
          aria-pressed={conversational}
          onClick={() => setConversational((on) => !on)}
          className={cn("h-8 rounded-full border px-3 text-[12px] transition-colors", conversational ? "border-accent/50 bg-accent/[0.12] text-fg" : "border-line text-fg-muted hover:text-fg")}
        >
          Für Gespräche
        </button>
        <label className="relative min-w-[160px] flex-1">
          <Search size={13} className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-fg-subtle" aria-hidden />
          <input type="search" aria-label="Stimmen suchen" value={typed} onChange={(event) => setTyped(event.target.value)} placeholder="Suchen, z. B. ruhig" className={cn(FIELD, "w-full pl-8")} />
        </label>
      </div>
      {library.isError && <p className="mt-3 text-[12px] text-warning">Die Bibliothek ließ sich nicht laden. Darf dein Schlüssel Stimmen lesen und hinzufügen (Voices)?</p>}
      <ul data-setting="ElevenLabs-Bibliothek" className="mt-3 space-y-1.5" aria-busy={library.isFetching}>
        {voices.map((voice) => {
          const id = `library:${voice.voiceId}`;
          const taking = take.isPending && take.variables?.voiceId === voice.voiceId;
          return (
            <VoiceRow
              key={`${voice.ownerId}/${voice.voiceId}`}
              name={voice.name}
              badges={voice.useCase === "conversational" ? <Badge>Gespräch</Badge> : undefined}
              detail={libraryDetail(voice)}
              chosen={current === `online:elevenlabs:${voice.voiceId}`}
              playing={preview.playing === id}
              usable={!taking && !busy}
              listenable={voice.preview !== null}
              choosable={!locked}
              chooseLabel={taking ? "Wird übernommen …" : "Nehmen"}
              onListen={() => voice.preview && void preview.toggle(id, voice.preview)}
              onChoose={() => take.mutate(voice)}
            />
          );
        })}
      </ul>
      {!library.isLoading && voices.length === 0 && !library.isError && <p className="mt-3 text-[12px] text-fg-muted">Keine Stimme gefunden. Versuch es ohne Suchwort oder ohne „Für Gespräche“.</p>}
      {library.hasNextPage && (
        <Button size="sm" variant="ghost" className="mt-2" disabled={library.isFetchingNextPage} onClick={() => void library.fetchNextPage()}>
          {library.isFetchingNextPage ? "Lädt …" : "Mehr Stimmen"}
        </Button>
      )}
    </div>
  );
}
