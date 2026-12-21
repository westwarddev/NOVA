import { useMutation, useQueryClient } from "@tanstack/react-query";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AppWindow, Camera, CircleCheck, Hash, Hourglass, Image as ImageIcon, Info, LoaderCircle, RefreshCw, RotateCcw, Send, Trash2, TriangleAlert } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useId, useRef, useState } from "react";
import { type Choice, ChoiceCards } from "@/components/settings-kit";
import { Button } from "@/components/ui/Button";
import { StatusMessage } from "@/components/ui/StatusMessage";
import { FIELD } from "@/features/settings/SettingsLayout";
import { cn } from "@/lib/cn";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { ME_KEY, useRelayMe } from "./api";
import { DiscordPreview } from "./DiscordPreview";
import { EditedPicture, ShotEditor } from "./ShotEditor";
import {
  currentShot,
  dropShot,
  MAX_SHOT_TEXT,
  NO_EDIT,
  pauseLeft,
  screenName,
  sendShot,
  sentSize,
  type Shot,
  SHOT_CHECK_KEY,
  SHOT_GIVEN_EVENT,
  SHOT_OPTIONS_KEY,
  type ShotEdit,
  type ShotOptions,
  type ShotPlace,
  type ShotWanted,
  takenAgo,
  takeShot,
  useRelayCheck,
  useShotOptions,
} from "./shot";

const LAST_PLACE_KEY = "nova.discord.shotPlace";

const clock = (at: number) => new Date(at).toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
const said = (error: unknown) => (error instanceof Error && error.message ? error.message : typeof error === "string" && error ? error : "Das hat nicht geklappt.");

function rememberedPlace(): string | null {
  try {
    return localStorage.getItem(LAST_PLACE_KEY);
  } catch {
    return null;
  }
}

/** What went out, as it went out. */
interface Done {
  shot: Shot;
  edit: ShotEdit;
  place: string;
  at: number;
}

/**
 * "Screenshot senden": take one, look at it, black out what nobody should see, pick the channel,
 * send. Nothing leaves the PC before the click on "Senden".
 */
export function ScreenshotCard({ className, hint }: { className?: string; /** Where a channel comes from, while there is none. */ hint?: string }) {
  const client = useQueryClient();
  const options = useShotOptions();
  const [shot, setShot] = useState<Shot | null>(null);
  const [edit, setEdit] = useState<ShotEdit>(NO_EDIT);
  const [done, setDone] = useState<Done | null>(null);
  const card = useRef<HTMLElement>(null);
  /** The picture on show, for what comes in from outside React. */
  const showing = useRef<string | null>(null);

  const show = useCallback((next: Shot | null) => {
    showing.current = next?.id ?? null;
    setDone(null);
    setEdit(NO_EDIT);
    setShot(next);
  }, []);

  // A picture the dock handed over, or the one left here before looking at another page.
  useEffect(() => {
    if (!isDesktop()) return;
    let gone = false;
    const look = () =>
      currentShot().then(
        (waiting) => {
          if (gone || !waiting) return;
          // The same picture again keeps its black bars.
          if (showing.current !== waiting.id) show(waiting);
          card.current?.scrollIntoView?.({ block: "start", behavior: "smooth" });
        },
        () => {},
      );
    void look();
    const stop = isTauri() ? listen(SHOT_GIVEN_EVENT, () => void look()) : null;
    return () => {
      gone = true;
      void stop?.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [show]);

  const take = useMutation({
    mutationFn: (wanted: ShotWanted) => takeShot(wanted),
    onSuccess: (next) => show(next),
  });
  const discard = () => {
    if (shot) void dropShot(shot.id).catch(() => {});
    take.reset();
    show(null);
  };

  return (
    <section ref={card} aria-label="Screenshot senden" className={cn("glass scroll-mt-4 rounded-widget p-5", className)}>
      <header className="mb-4 flex items-start gap-3">
        <span className="flex size-8 shrink-0 items-center justify-center rounded-[10px] border border-line bg-white/[0.04] text-accent-text">
          <Camera size={15} aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <h2 id="discord-screenshot" className="text-[14px] font-semibold text-fg">
            Screenshot senden
          </h2>
          <p className="mt-0.5 truncate text-[12.5px] leading-relaxed text-fg-muted">
            {shot && !done ? `${shot.label} · ${shot.width} × ${shot.height}` : "Aufnehmen, anschauen, schwärzen, was keiner sehen soll – und erst dann geht es raus."}
          </p>
        </div>
        {shot && !done && (
          <Button size="sm" variant="ghost" icon={<Trash2 size={13} aria-hidden />} onClick={discard}>
            Verwerfen
          </Button>
        )}
      </header>

      {done ? (
        <Sent done={done} onAgain={() => setDone(null)} />
      ) : shot ? (
        <Compose
          key={shot.id}
          shot={shot}
          edit={edit}
          onEdit={setEdit}
          options={options.data}
          hint={hint}
          onGone={() => show(null)}
          onSent={(place) => {
            show(null);
            setDone({ shot, edit, place, at: Date.now() });
            void client.invalidateQueries({ queryKey: ME_KEY });
            void client.invalidateQueries({ queryKey: SHOT_OPTIONS_KEY });
          }}
        />
      ) : options.isError ? (
        <StatusMessage compact error={options.error} subject="deine Bildschirme" onRetry={() => void options.refetch()} />
      ) : !options.data ? (
        <div aria-busy className="grid grid-cols-[repeat(auto-fit,minmax(150px,1fr))] gap-2.5">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="h-[126px] animate-pulse rounded-[16px] border border-line bg-white/[0.03] motion-reduce:animate-none" />
          ))}
        </div>
      ) : options.data.places.length === 0 ? (
        <NoChannel hint={hint} />
      ) : (
        <Sources options={options.data} busy={take.isPending ? take.variables : null} error={take.error} onTake={(wanted) => take.mutate(wanted)} />
      )}
    </section>
  );
}

function NoChannel({ hint }: { hint?: string }) {
  return (
    <div className="flex items-start gap-3 rounded-2xl border border-dashed border-line-strong bg-white/[0.02] px-4 py-3.5">
      <Hash size={16} className="mt-0.5 shrink-0 text-fg-subtle" aria-hidden />
      <div>
        <p className="text-[13px] font-medium text-fg">Noch kein Kanal, in den das Bild könnte</p>
        <p className="mt-0.5 text-[12.5px] leading-relaxed text-fg-muted">{hint ?? "Gib oben unter „Deine Kanäle“ einem Textkanal einen Namen. Dann taucht er hier auf."}</p>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// What to take
// ---------------------------------------------------------------------------

/** A monitor, drawn: the one this tile is about lights up. */
function Screens({ screens, lit }: { screens: ShotOptions["targets"]["screens"]; lit: number | "all" }) {
  return (
    <span aria-hidden className="flex items-end justify-center gap-1.5">
      {screens.map((screen) => {
        const on = lit === "all" || lit === screen.index;
        const height = screen.width >= screen.height ? 30 : 42;
        return (
          <span key={screen.index} className="flex flex-col items-center">
            <span
              className={cn("flex items-center justify-center rounded-[5px] border text-[11px] font-semibold transition-colors", on ? "border-accent/70 bg-accent/25 text-fg" : "border-white/15 bg-white/[0.04] text-fg-subtle")}
              style={{ height, width: Math.max(20, Math.min(58, (height * screen.width) / screen.height)) }}
            >
              {screens.length > 1 && screen.index + 1}
            </span>
            <span className={cn("h-1 w-2", on ? "bg-accent/50" : "bg-white/12")} />
            <span className={cn("h-px w-4", on ? "bg-accent/60" : "bg-white/15")} />
          </span>
        );
      })}
    </span>
  );
}

function Sources({ options, busy, error, onTake }: { options: ShotOptions; busy: ShotWanted | null | undefined; error: unknown; onTake: (wanted: ShotWanted) => void }) {
  const { screens, window } = options.targets;
  const many = screens.length > 1;
  const same = (wanted: ShotWanted) => JSON.stringify(wanted) === JSON.stringify(busy);
  const tile = (wanted: ShotWanted, title: string, detail: string, art: ReactNode) => (
    <button
      key={JSON.stringify(wanted)}
      type="button"
      disabled={Boolean(busy)}
      onClick={() => onTake(wanted)}
      className="group flex min-w-0 flex-col gap-2 rounded-[16px] border border-line bg-white/[0.02] p-2.5 text-left transition-[border-color,background-color,transform] duration-200 ease-nova hover:border-line-strong hover:bg-white/[0.05] active:scale-[0.985] disabled:pointer-events-none aria-busy:border-accent/60 [&:disabled:not([aria-busy=true])]:opacity-45"
      aria-busy={same(wanted)}
    >
      <span className="flex h-[68px] items-center justify-center overflow-hidden rounded-[10px] bg-black/30">{same(wanted) ? <LoaderCircle size={20} className="animate-spin text-accent-text motion-reduce:animate-none" aria-hidden /> : art}</span>
      <span className="min-w-0 px-0.5">
        <span className="block truncate text-[12.5px] font-medium text-fg">{title}</span>
        <span className="block truncate text-[11.5px] text-fg-subtle">{detail}</span>
      </span>
    </button>
  );
  return (
    <div>
      <div role="group" aria-label="Was soll aufs Bild?" className="grid grid-cols-[repeat(auto-fit,minmax(150px,1fr))] gap-2.5">
        {screens.map((screen) => tile({ kind: "screen", index: screen.index }, screenName(screen.index, screens.length), many && screen.primary ? "Hauptbildschirm" : `${screen.width} × ${screen.height}`, <Screens screens={screens} lit={screen.index} />))}
        {many && tile({ kind: "all" }, "Alle Bildschirme", "auf einem Bild", <Screens screens={screens} lit="all" />)}
        {window && tile({ kind: "window" }, "Dein Fenster", window, <AppWindow size={30} strokeWidth={1.4} className="text-accent-text" aria-hidden />)}
        {options.newest &&
          tile(
            { kind: "newest" },
            "Letzter Screenshot",
            takenAgo(options.newest.at, Date.now()),
            options.newest.thumb ? <img src={options.newest.thumb} alt="" className="size-full object-cover" draggable={false} /> : <ImageIcon size={26} strokeWidth={1.4} className="text-accent-text" aria-hidden />,
          )}
      </div>
      {error ? (
        <Note tone="warn" className="mt-3">
          {said(error)}
        </Note>
      ) : (
        <p className="mt-3 text-[12px] text-fg-subtle">Ein Klick nimmt auf. NOVAs Fenster und die Island sind nicht mit drauf, und verschickt wird noch nichts.</p>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Look, black out, send
// ---------------------------------------------------------------------------

function Note({ tone, className, children }: { tone: "warn" | "info" | "wait"; className?: string; children: ReactNode }) {
  const Icon = tone === "warn" ? TriangleAlert : tone === "wait" ? Hourglass : Info;
  return (
    <div role={tone === "warn" ? "alert" : "status"} className={cn("flex items-start gap-2.5 rounded-xl border px-3 py-2.5 text-[12.5px] leading-relaxed", tone === "info" ? "border-line bg-white/[0.03] text-fg-muted" : "border-warning/30 bg-warning/10 text-warning", className)}>
      <Icon size={15} className="mt-0.5 shrink-0" aria-hidden />
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

/** Ticks while there is a pause to count down. */
function useNow(active: boolean): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 5_000);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

interface ComposeProps {
  shot: Shot;
  edit: ShotEdit;
  onEdit: (edit: ShotEdit) => void;
  options: ShotOptions | undefined;
  hint?: string;
  onSent: (place: string) => void;
  /** The picture ran out of time in NOVA's memory. */
  onGone: () => void;
}

function Compose({ shot, edit, onEdit, options, hint, onSent, onGone }: ComposeProps) {
  const client = useQueryClient();
  const places = options?.places ?? [];
  const [chosen, setChosen] = useState(rememberedPlace);
  const [text, setText] = useState("");
  const textId = useId();
  const place: ShotPlace | undefined = places.find((p) => p.id === chosen) ?? places[0];

  const overRelay = place?.relay ?? false;
  const me = useRelayMe(overRelay);
  const check = useRelayCheck(overRelay);
  const tooOld = overRelay && check.data?.takesPictures === false;
  const detour = tooOld && check.data!.detours.includes(place!.id);
  const blocked = tooOld && !detour;

  const displayName = useSettings((s) => s.displayName).trim();
  const author = (overRelay && !detour && me.data?.shownAs) || (displayName ? `${displayName} · via Nova` : "NOVA");

  const now = useNow(overRelay);
  const pause = overRelay && !tooOld ? pauseLeft(me.data ? { seconds: me.data.unlimited ? 0 : (me.data.cooldowns?.text ?? 0), at: me.dataUpdatedAt } : null, options?.pause ?? null, now) : 0;
  const minutes = Math.ceil(pause / 60);

  const send = useMutation({
    mutationFn: () => sendShot(shot.id, edit, place!.id, text),
    onSuccess: (answer) => {
      if (answer.state === "sent") {
        try {
          localStorage.setItem(LAST_PLACE_KEY, place!.id);
        } catch {
          // Without storage the first channel is offered next time.
        }
        onSent(place!.name);
        return;
      }
      // What the relay just said counts for the next look, too.
      if (answer.state === "relayOld") void client.invalidateQueries({ queryKey: SHOT_CHECK_KEY });
      if (answer.state === "cooldown") void client.invalidateQueries({ queryKey: ME_KEY });
    },
  });
  const refused = send.data && send.data.state !== "sent" ? send.data.message : send.error ? said(send.error) : null;
  const lost = send.error && /nicht mehr da/.test(said(send.error));
  const size = sentSize(shot, edit.crop);

  return (
    <div className="space-y-5">
      <ShotEditor shot={shot} edit={edit} onChange={onEdit} disabled={send.isPending} />

      <div className="grid gap-5 lg:grid-cols-[minmax(0,1fr)_minmax(0,340px)]">
        <form
          className="min-w-0 space-y-4"
          onSubmit={(event) => {
            event.preventDefault();
            if (place && !blocked && pause <= 0 && !send.isPending) send.mutate();
          }}
        >
          {places.length === 0 ? (
            options ? <NoChannel hint={hint} /> : null
          ) : places.length === 1 ? (
            <p className="flex items-center gap-2 text-[13px] text-fg">
              <Hash size={15} className="text-fg-subtle" aria-hidden />
              <span className="font-medium">{place!.name}</span>
              <span className="truncate text-fg-subtle">{place!.detail}</span>
            </p>
          ) : (
            <div>
              <p className="mb-2 text-[13px] font-medium text-fg">Wohin?</p>
              <ChoiceCards label="Kanal" columns={2} value={place?.id ?? null} options={places.map((p): Choice<string> => ({ value: p.id, label: p.name, description: p.detail }))} onChange={setChosen} disabled={send.isPending} />
            </div>
          )}
          <div>
            <label htmlFor={textId} className="mb-2 block text-[13px] font-medium text-fg">
              Ein Satz dazu <span className="font-normal text-fg-subtle">(wenn du magst)</span>
            </label>
            <input id={textId} value={text} maxLength={MAX_SHOT_TEXT} autoComplete="off" placeholder="Schaut mal!" disabled={send.isPending} onChange={(event) => setText(event.target.value)} className={cn(FIELD, "w-full")} />
          </div>

          {blocked && !refused && (
            <Note tone="warn">
              <p>Dein NOVA-Relay kennt noch keine Bilder: Es braucht einmal sein Update auf dem Server. Nachrichten und Ansagen gehen weiter wie immer.</p>
              <button type="button" className="mt-1.5 inline-flex items-center gap-1.5 font-medium underline underline-offset-2 disabled:opacity-50" disabled={check.isFetching} onClick={() => void check.refetch()}>
                <RefreshCw size={12} className={cn(check.isFetching && "animate-spin motion-reduce:animate-none")} aria-hidden />
                {check.isFetching ? "Schaue nach …" : "Nochmal nachsehen"}
              </button>
            </Note>
          )}
          {detour && <Note tone="info">Geht über den Webhook dieses Kanals, weil dein NOVA-Relay noch keine Bilder kennt.</Note>}
          {pause > 0 && !refused && <Note tone="wait">Über NOVA-Relay geht alle 20 Minuten eine Nachricht raus, als Schutz vor Spam. {pause > 600 ? "So lange hebt NOVA kein Bild auf (höchstens 10 Minuten): Mach nachher einfach ein neues." : "Dein Bild wartet so lange hier."}</Note>}
          {refused && <Note tone="warn">{refused}</Note>}

          <div className="flex flex-wrap items-center gap-3">
            {lost ? (
              <Button variant="primary" icon={<Camera size={15} aria-hidden />} onClick={onGone}>
                Neues Bild
              </Button>
            ) : (
              <Button type="submit" variant="primary" disabled={!place || blocked || pause > 0 || send.isPending} icon={send.isPending ? <LoaderCircle size={15} className="animate-spin motion-reduce:animate-none" aria-hidden /> : refused ? <RotateCcw size={15} aria-hidden /> : <Send size={15} aria-hidden />}>
                {send.isPending ? "Geht raus …" : pause > 0 ? `Geht in ${minutes} Min` : refused ? "Nochmal versuchen" : place ? `An ${place.name} senden` : "Senden"}
              </Button>
            )}
            <span className="text-[12px] text-fg-subtle">
              {size.width} × {size.height}
              {edit.black.length > 0 && ` · ${edit.black.length === 1 ? "1 Stelle" : `${edit.black.length} Stellen`} geschwärzt`}
            </span>
          </div>
        </form>

        <div className="min-w-0">
          <p className="mb-2 text-[12px] text-fg-subtle">So kommt es an</p>
          <DiscordPreview
            author={author}
            avatar={overRelay && !detour ? (me.data?.avatar ?? null) : null}
            channel={place?.name}
            text={text.trim()}
            picture={<EditedPicture shot={shot} edit={edit} most={{ width: 400, height: 240 }} className="rounded-lg" />}
          />
        </div>
      </div>
    </div>
  );
}

function Sent({ done, onAgain }: { done: Done; onAgain: () => void }) {
  return (
    <div role="status" className="flex flex-wrap items-center gap-5 rounded-2xl border border-success/25 bg-success/[0.07] p-4">
      <EditedPicture shot={done.shot} edit={done.edit} most={{ width: 176, height: 120 }} className="rounded-xl shadow-[0_14px_34px_-18px_rgb(0_0_0/0.9)]" />
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-2 text-[15px] font-semibold text-fg">
          <CircleCheck size={18} className="text-success" aria-hidden />
          Ist raus!
        </p>
        <p className="mt-1 text-[12.5px] leading-relaxed text-fg-muted">
          Dein Bild ist um {clock(done.at)} Uhr in „{done.place}“ angekommen. NOVA hat es danach vergessen.
        </p>
      </div>
      {/* The button that was just pressed is gone: the keyboard goes on here. */}
      <Button autoFocus variant="secondary" size="sm" icon={<Camera size={14} aria-hidden />} onClick={onAgain}>
        Nochmal
      </Button>
    </div>
  );
}
