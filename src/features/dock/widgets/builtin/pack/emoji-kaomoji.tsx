import { Check, Laugh, Search, Smile, Star, X } from "lucide-react";
import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { CardHead, TileBox } from "../../kit";
import { copyText, useWidgetData } from "../../runtime";
import { defineWidget, type DockWidgetProps } from "../../types";
import "./emoji-kaomoji.css";

// ---------------------------------------------------------------------------
// Shared: search words, copying, the search field
// ---------------------------------------------------------------------------

/** Lower case, no accents, ß as ss: so "ueber", "über" and "Über" all find the same. */
function norm(text: string): string {
  return text
    .toLowerCase()
    .replace(/ß/g, "ss")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "");
}

function unique(list: readonly string[]): string[] {
  return [...new Set(list)];
}

/** Copies one thing and says for a moment whether it worked. The card gives the keyboard back when it goes. */
function useCopy(preview: boolean, keyboard: (on: boolean) => void) {
  const [copied, setCopied] = useState<{ text: string; ok: boolean } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  useEffect(
    () => () => {
      if (!preview) keyboard(false);
    },
    [preview, keyboard],
  );
  const copy = useCallback(
    async (text: string) => {
      const ok = await copyText(text, preview ? undefined : keyboard);
      setCopied({ text, ok });
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(null), 1500);
    },
    [preview, keyboard],
  );
  return [copied, copy] as const;
}

function SearchField({ value, onChange, placeholder, preview, keyboard }: { value: string; onChange: (value: string) => void; placeholder: string; preview: boolean; keyboard: (on: boolean) => void }) {
  const grab = () => {
    if (!preview) keyboard(true);
  };
  return (
    <label className="pk-emoji-kaomoji-search">
      <Search size={14} aria-hidden />
      <input value={value} placeholder={placeholder} aria-label="Suchen" maxLength={40} readOnly={preview} spellCheck={false} onPointerDown={grab} onFocus={grab} onBlur={() => {
          if (!preview) keyboard(false);
        }} onChange={(event) => onChange(event.target.value)} />
      {value !== "" && !preview && (
        <button type="button" aria-label="Suche leeren" onClick={() => onChange("")}>
          <X size={12} aria-hidden />
        </button>
      )}
    </label>
  );
}

// ---------------------------------------------------------------------------
// Emoji
// ---------------------------------------------------------------------------

interface Emo {
  e: string;
  name: string;
  hay: string;
}

/** These show as text without the emoji selector: it is added. */
const NEEDS_VS: ReadonlySet<number> = new Set([0x2764, 0x2600, 0x2601, 0x26a0, 0x2708, 0x270c, 0x261d, 0x270f, 0x2744, 0x2602, 0x2709, 0x2702, 0x2699, 0x267b, 0x2763, 0x2714, 0x2716, 0x27a1, 0x2b05, 0x2b06, 0x2b07, 0x270d, 0x1f3d4, 0x1f3d6, 0x1f5fa, 0x1f5a5, 0x2328, 0x1f5d1]);
/** Hands and fists: they take a skin tone. */
const SKINNABLE: ReadonlySet<number> = new Set([0x1f44d, 0x1f44e, 0x1f44c, 0x1f91e, 0x1f91f, 0x1f918, 0x1f919, 0x1f44b, 0x1f44f, 0x1f64c, 0x1f450, 0x1f64f, 0x1f4aa, 0x1f449, 0x1f448, 0x1f446, 0x1f447, 0x270b, 0x1f44a, 0x270a, 0x270d, 0x270c, 0x261d, 0x1f90f, 0x1f596]);
const SKIN_MODS: readonly string[] = ["", "\u{1F3FB}", "\u{1F3FC}", "\u{1F3FD}", "\u{1F3FE}", "\u{1F3FF}"];
const SKIN_COLORS: readonly string[] = ["#fbbf24", "#f9dcc4", "#e8bd96", "#c68b5c", "#8d5a3b", "#4a2f1e"];
const SKIN_NAMES: readonly string[] = ["Gelb", "Sehr hell", "Hell", "Mittel", "Dunkel", "Sehr dunkel"];

function withSelector(e: string): string {
  const first = e.codePointAt(0);
  return first !== undefined && NEEDS_VS.has(first) && !e.includes("\uFE0F") ? `${e}\uFE0F` : e;
}

function withSkin(e: string, skin: number): string {
  const first = e.codePointAt(0);
  if (skin <= 0 || first === undefined || !SKINNABLE.has(first)) return e;
  return String.fromCodePoint(first) + (SKIN_MODS[skin] ?? "");
}

/** One per line: the emoji, its name, ";" and more words to find it by. */
function parseEmoji(block: string): Emo[] {
  return block
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .flatMap((line) => {
      const cut = line.indexOf(" ");
      if (cut < 1) return [];
      const [name = "", words = ""] = line.slice(cut + 1).split(";");
      return [{ e: withSelector(line.slice(0, cut)), name: name.trim(), hay: norm(`${name} ${words}`) }];
    });
}

type EmojiTab = "smileys" | "gestures" | "hearts" | "nature" | "food" | "travel" | "objects" | "symbols";

const EMOJI_GROUPS: readonly { id: EmojiTab; label: string; glyph: string; list: readonly Emo[] }[] = [
  {
    id: "smileys",
    label: "Smileys",
    glyph: "😀",
    list: parseEmoji(`
😀 Grinsen;lachen froh
😃 Strahlen;glücklich offen
😄 Lachen;freude
😁 Breit grinsen;zähne
😆 Kringeln;lachen xd
😅 Erleichtert;schweiß puh
😂 Tränen gelacht;lol lustig witzig
🤣 Am Boden lachen;rofl lustig
😊 Lächeln;freundlich nett
😇 Engel;heilig brav
🙂 Leichtes Lächeln;ok
🙃 Kopfüber;ironie sarkasmus
😉 Zwinkern;flirt
😍 Herzaugen;verliebt toll
🥰 Verliebt;liebe herzen
😘 Kuss;küsschen
😋 Lecker;mmh essen
😜 Zunge zwinkern;frech albern
🤪 Verrückt;crazy albern
😎 Sonnenbrille;cool
🤓 Streber;nerd brille
🤔 Nachdenken;hmm überlegen
🤨 Skeptisch;augenbraue misstrauisch
😐 Neutral;ausdruckslos meh
😏 Schmunzeln;smirk
😌 Erleichtert;entspannt zufrieden
🤩 Sterne in den Augen;begeistert wow
😤 Schnauben;stolz trotz
😳 Erröten;rot peinlich
😴 Schlafen;müde zzz
🥱 Gähnen;müde langweilig
😮 Staunen;überrascht offen
😬 Grimasse;peinlich zähne
🙄 Augenrollen;genervt
😢 Weinen;traurig träne
😭 Heulen;laut traurig
😡 Wütend;sauer zornig
🥳 Party;feiern geburtstag
🤯 Kopf explodiert;mindblown wow
🤗 Umarmung;drücken
🥺 Flehen;bitte süß
😱 Schrei;schock angst
🥵 Hitze;heiß schwitzen
🥶 Frieren;kalt
😷 Maske;krank
🤒 Fieber;krank thermometer
💀 Totenkopf;tot lol
👻 Geist;gespenst halloween
🤖 Roboter;bot
💩 Haufen;kot scheiße
`),
  },
  {
    id: "gestures",
    label: "Gesten",
    glyph: "👋",
    list: parseEmoji(`
👍 Daumen hoch;gut ok like ja
👎 Daumen runter;schlecht dislike nein
👌 OK;perfekt in ordnung
✌ Victory;frieden peace sieg
🤞 Daumen drücken;glück hoffen
🤟 Liebesgruß;ily
🤘 Rock;metal
🤙 Ruf mich an;shaka
👋 Winken;hallo tschüss
👏 Klatschen;applaus bravo
🙌 Hände hoch;jubeln hurra
👐 Offene Hände;umarmen
🙏 Beten;danke bitte
🤝 Handschlag;deal einigung
💪 Bizeps;stark muskel
👉 Zeigen rechts;da dort
👈 Zeigen links;da dort
👆 Zeigen hoch;oben
👇 Zeigen runter;unten
☝ Zeigefinger;achtung moment
✋ Hand;stopp halt
👊 Faust;fausthieb
✊ Faust hoch;kraft
✍ Schreiben;stift unterschrift
🤏 Winzig;klein bisschen
🖖 Vulkanier;spock
🤷 Schulterzucken;keine ahnung egal
🤦 Facepalm;peinlich hand stirn
🙈 Nichts sehen;affe
🙉 Nichts hören;affe
🙊 Nichts sagen;affe
👀 Augen;schauen gucken
🧠 Gehirn;denken schlau
`),
  },
  {
    id: "hearts",
    label: "Herzen",
    glyph: "❤️",
    list: parseEmoji(`
❤ Rotes Herz;liebe
🧡 Oranges Herz;liebe
💛 Gelbes Herz;liebe
💚 Grünes Herz;liebe
💙 Blaues Herz;liebe
💜 Lila Herz;liebe
🤎 Braunes Herz;liebe
🖤 Schwarzes Herz;liebe
🤍 Weißes Herz;liebe
💖 Funkelndes Herz;liebe glitzer
💗 Wachsendes Herz;liebe
💓 Schlagendes Herz;liebe puls
💕 Zwei Herzen;liebe
💞 Kreisende Herzen;liebe
💘 Herz mit Pfeil;amor verliebt
💝 Herz mit Schleife;geschenk liebe
💔 Gebrochenes Herz;trennung traurig
❣ Herz-Ausrufezeichen;liebe
💌 Liebesbrief;mail post
💋 Kussmund;küsschen lippen
🌹 Rose;blume liebe
💍 Ring;hochzeit verlobung
💑 Paar;liebe
😻 Katze verliebt;herzaugen
💯 Hundert;perfekt top
`),
  },
  {
    id: "nature",
    label: "Tiere & Natur",
    glyph: "🌿",
    list: parseEmoji(`
🐶 Hund;haustier
🐱 Katze;haustier
🐭 Maus;tier
🐰 Hase;kaninchen
🦊 Fuchs;tier
🐻 Bär;tier
🐼 Panda;tier
🐨 Koala;tier
🐯 Tiger;tier
🦁 Löwe;tier
🐮 Kuh;tier
🐷 Schwein;tier
🐸 Frosch;tier
🐵 Affe;tier
🐔 Huhn;tier
🐧 Pinguin;tier
🐦 Vogel;tier
🦉 Eule;tier
🦄 Einhorn;fabel
🐝 Biene;insekt
🦋 Schmetterling;insekt
🐢 Schildkröte;tier
🐙 Krake;oktopus
🐬 Delfin;meer
🐳 Wal;meer
🦈 Hai;meer
🌸 Kirschblüte;blume frühling
🌼 Blume;blüte
🌻 Sonnenblume;blume
🌷 Tulpe;blume
🌱 Setzling;pflanze wachsen
🌿 Kraut;pflanze
🍀 Kleeblatt;glück
🍁 Ahornblatt;herbst
🌳 Baum;wald
🌵 Kaktus;wüste
🌊 Welle;meer wasser
🔥 Feuer;heiß flamme
⭐ Stern;favorit
🌙 Mond;nacht
☀ Sonne;sommer wetter
🌈 Regenbogen;bunt
❄ Schneeflocke;winter kalt
⚡ Blitz;strom energie
☁ Wolke;wetter
☂ Regenschirm;regen
🌍 Erde;welt globus
`),
  },
  {
    id: "food",
    label: "Essen & Trinken",
    glyph: "🍎",
    list: parseEmoji(`
🍎 Apfel;obst
🍐 Birne;obst
🍊 Orange;mandarine obst
🍋 Zitrone;obst
🍌 Banane;obst
🍉 Wassermelone;obst
🍇 Trauben;obst
🍓 Erdbeere;obst
🍒 Kirschen;obst
🍑 Pfirsich;obst
🥑 Avocado;gemüse
🥕 Karotte;möhre gemüse
🌽 Mais;gemüse
🍅 Tomate;gemüse
🥦 Brokkoli;gemüse
🥨 Brezel;gebäck
🥐 Croissant;gebäck
🍞 Brot;frühstück
🧀 Käse;essen
🥚 Ei;frühstück
🥓 Speck;frühstück
🍕 Pizza;essen
🍔 Burger;hamburger essen
🍟 Pommes;fastfood
🌭 Hotdog;wurst
🌮 Taco;essen
🍝 Spaghetti;nudeln pasta
🍣 Sushi;fisch
🍜 Nudelsuppe;ramen
🍰 Kuchen;torte
🎂 Geburtstagstorte;kuchen
🍫 Schokolade;süß
🍪 Keks;plätzchen
🍩 Donut;süß
🍦 Eis;sommer
🍿 Popcorn;kino
☕ Kaffee;heißgetränk
🍵 Tee;heißgetränk
🥤 Getränk;cola limo
🍺 Bier;prost
🍷 Wein;prost
🥂 Anstoßen;sekt prost
🍾 Sektflasche;silvester feiern
`),
  },
  {
    id: "travel",
    label: "Reisen & Freizeit",
    glyph: "✈️",
    list: parseEmoji(`
🚗 Auto;fahren
🚕 Taxi;auto
🚌 Bus;fahren
🚲 Fahrrad;rad
🛴 Roller;tretroller
🚂 Zug;bahn lok
✈ Flugzeug;fliegen urlaub
🚀 Rakete;start weltall
⛵ Segelboot;meer
🚢 Schiff;kreuzfahrt
🏠 Haus;zuhause
🏢 Bürogebäude;arbeit firma
🏰 Burg;schloss
🗼 Turm;paris
🏖 Strand;urlaub meer
🏔 Berg;wandern
⛺ Zelt;camping
🗺 Landkarte;karte reise
🧳 Koffer;reise urlaub
🎡 Riesenrad;kirmes
⛽ Tankstelle;benzin
⚽ Fußball;sport
🏀 Basketball;sport
🎾 Tennis;sport
🏆 Pokal;gewinner sieg
🥇 Goldmedaille;sieg erster
🎮 Videospiel;zocken controller
🎲 Würfel;spiel
🎯 Dartscheibe;ziel treffer
🎸 Gitarre;musik
🎤 Mikrofon;singen karaoke
🎧 Kopfhörer;musik
🎬 Filmklappe;kino film
🎨 Farbpalette;malen kunst
`),
  },
  {
    id: "objects",
    label: "Dinge",
    glyph: "💡",
    list: parseEmoji(`
💻 Laptop;computer notebook
🖥 Computer;pc monitor
⌨ Tastatur;tippen
📱 Smartphone;handy telefon
📷 Kamera;foto
🔋 Batterie;akku
💡 Glühbirne;idee licht
🔦 Taschenlampe;licht
📚 Bücher;lesen lernen
📖 Buch;lesen
📝 Notiz;memo schreiben
✏ Bleistift;schreiben
📌 Pinnnadel;merken wichtig
📎 Büroklammer;anhang
✂ Schere;schneiden
🔒 Schloss;sicher zu
🔑 Schlüssel;passwort
🔨 Hammer;werkzeug
🔧 Schraubenschlüssel;werkzeug reparatur
⚙ Zahnrad;einstellungen
💰 Geldsack;geld reich
💳 Kreditkarte;bezahlen
🎁 Geschenk;paket
🎈 Luftballon;party
🎉 Konfetti;party feiern
🛒 Einkaufswagen;shop kaufen
🗑 Papierkorb;löschen müll
⏰ Wecker;uhr zeit
⌚ Uhr;zeit
📅 Kalender;datum termin
📞 Telefon;anruf
✉ Umschlag;mail brief
📦 Paket;versand
🔔 Glocke;benachrichtigung klingel
📢 Lautsprecher;ansage
`),
  },
  {
    id: "symbols",
    label: "Symbole & Flaggen",
    glyph: "✨",
    list: parseEmoji(`
✅ Grüner Haken;erledigt ok fertig
❌ Kreuz;falsch nein
⚠ Warnung;achtung vorsicht
❓ Fragezeichen;frage
❗ Ausrufezeichen;wichtig
✔ Haken;check
✖ Malzeichen;kreuz
➕ Plus;mehr
➖ Minus;weniger
♻ Recycling;umwelt
🔁 Wiederholen;schleife
🔄 Aktualisieren;neu laden
➡ Pfeil rechts;weiter
⬅ Pfeil links;zurück
⬆ Pfeil hoch;nach oben
⬇ Pfeil runter;nach unten
✨ Funkeln;glitzer magie neu
💫 Schwindel;sterne
💥 Knall;explosion boom
💤 Zzz;schlafen
💬 Sprechblase;chat
💭 Gedankenblase;denken
🔴 Roter Punkt;kreis
🟢 Grüner Punkt;kreis
🔵 Blauer Punkt;kreis
🟡 Gelber Punkt;kreis
⭕ Roter Ring;kreis
🚫 Verboten;nicht erlaubt
🆗 OK-Feld;ok
🆕 Neu;new
🔝 Top;oben
🎵 Note;musik
🎶 Noten;musik
🏁 Zielflagge;ziel rennen
🚩 Fahne;markierung
🇩🇪 Deutschland;flagge
🇦🇹 Österreich;flagge
🇨🇭 Schweiz;flagge
🇪🇺 Europa;flagge eu
`),
  },
];

/** Every emoji whose words contain all words typed: the ones starting with the first word come first. */
function findEmoji(query: string): Emo[] {
  const words = norm(query).split(/\s+/).filter(Boolean);
  const first = words[0];
  if (first === undefined) return [];
  const seen = new Set<string>();
  const hits: { item: Emo; rank: number }[] = [];
  for (const group of EMOJI_GROUPS) {
    for (const item of group.list) {
      if (seen.has(item.e) || !words.every((word) => item.hay.includes(word))) continue;
      seen.add(item.e);
      hits.push({ item, rank: norm(item.name).startsWith(first) ? 0 : 1 });
    }
  }
  return hits.sort((a, b) => a.rank - b.rank).map((hit) => hit.item);
}

const EMOJI_NAME: ReadonlyMap<string, string> = new Map(EMOJI_GROUPS.flatMap((group) => group.list.map((item) => [item.e, item.name] as const)));
/** The name of a copied emoji, whichever skin tone it has. */
function emojiName(e: string): string | null {
  const first = e.codePointAt(0);
  if (first === undefined) return null;
  return EMOJI_NAME.get(e) ?? EMOJI_NAME.get(withSelector(String.fromCodePoint(first))) ?? null;
}

interface EmojiConfig {
  skin: number;
}
interface EmojiData {
  recent: string[];
  tab: EmojiTab;
}
const EMOJI_START: EmojiData = { recent: [], tab: "smileys" };
const EMOJI_FAVOURITES = ["😊", "👍", "\u2764\uFE0F", "😂", "🎉", "🙏"];
const EMOJI_SAMPLE = ["😂", "👍", "\u2764\uFE0F", "🎉", "🔥", "🙏"];

function EmojiTile({ widget, preview, size }: DockWidgetProps<EmojiConfig>) {
  const [data] = useWidgetData<EmojiData>(widget.id, EMOJI_START, !preview);
  const recent = preview ? EMOJI_SAMPLE : Array.isArray(data.recent) ? data.recent : [];
  const count = size === "l" ? 6 : 4;
  const shown = unique([...recent, ...EMOJI_FAVOURITES]).slice(0, count);
  return (
    <TileBox>
      <span className="pk-emoji-kaomoji-grid" data-size={size}>
        {shown.map((e) => (
          <i key={e}>{e}</i>
        ))}
      </span>
    </TileBox>
  );
}

function EmojiCard({ widget, config, setConfig, preview, keyboard }: DockWidgetProps<EmojiConfig>) {
  const [data, setData] = useWidgetData<EmojiData>(widget.id, EMOJI_START, !preview);
  const [query, setQuery] = useState("");
  const [hover, setHover] = useState<string | null>(null);
  const [copied, copy] = useCopy(preview, keyboard);
  const skin = typeof config.skin === "number" && config.skin >= 0 && config.skin < SKIN_MODS.length ? Math.floor(config.skin) : 0;
  const recent = preview ? EMOJI_SAMPLE : Array.isArray(data.recent) ? data.recent : [];
  const group = EMOJI_GROUPS.find((g) => g.id === data.tab);
  const searching = query.trim() !== "";
  const items = searching ? findEmoji(query) : (group ?? EMOJI_GROUPS[0])?.list ?? [];
  const tab = group?.id ?? "smileys";

  const pick = (item: Emo) => {
    const e = withSkin(item.e, skin);
    if (!preview) setData((now) => ({ ...now, recent: [e, ...(Array.isArray(now.recent) ? now.recent : []).filter((r) => r !== e)].slice(0, 16) }));
    void copy(e);
  };
  const cell = (item: Emo, key: string) => {
    const e = withSkin(item.e, skin);
    return (
      <button key={key} type="button" className="pk-emoji-kaomoji-cell" data-copied={copied?.text === e || undefined} aria-label={`${item.name} kopieren`} title={item.name} onClick={() => pick(item)} onPointerEnter={() => setHover(e)} onPointerLeave={() => setHover((now) => (now === e ? null : now))}>
        {e}
      </button>
    );
  };
  const focus = hover ?? copied?.text ?? null;
  const focusName = focus ? emojiName(focus) : null;
  return (
    <div className="nova-w-card pk-emoji-kaomoji-card">
      <CardHead icon={Smile} title="Emojis">
        <span className="pk-emoji-kaomoji-skins" role="radiogroup" aria-label="Hautfarbe der Hände">
          {SKIN_COLORS.map((color, index) => (
            <button key={color} type="button" role="radio" aria-checked={index === skin} aria-label={SKIN_NAMES[index]} title={SKIN_NAMES[index]} style={{ "--skin": color } as CSSProperties} onClick={() => setConfig({ skin: index })} />
          ))}
        </span>
      </CardHead>
      <SearchField value={query} onChange={setQuery} placeholder="Suchen: Herz, Katze, Party …" preview={preview} keyboard={keyboard} />
      {!searching && recent.length > 0 && (
        <div className="pk-emoji-kaomoji-recent" aria-label="Zuletzt">
          <span className="pk-emoji-kaomoji-label">Zuletzt</span>
          {recent.slice(0, 8).map((e) => (
            <button key={e} type="button" className="pk-emoji-kaomoji-cell" data-copied={copied?.text === e || undefined} aria-label={`${e} kopieren`} onClick={() => void copy(e)} onPointerEnter={() => setHover(e)} onPointerLeave={() => setHover((now) => (now === e ? null : now))}>
              {e}
            </button>
          ))}
        </div>
      )}
      {!searching && (
        <div className="pk-emoji-kaomoji-tabs" role="tablist" aria-label="Sammlung">
          {EMOJI_GROUPS.map((item) => (
            <button key={item.id} type="button" role="tab" aria-selected={item.id === tab} aria-label={item.label} title={item.label} onClick={() => setData((now) => ({ ...now, tab: item.id }))}>
              {item.glyph}
            </button>
          ))}
        </div>
      )}
      <div className="pk-emoji-kaomoji-list" role="tabpanel">
        {items.length === 0 ? <p className="pk-emoji-kaomoji-none">Dazu gibt es nichts. Probier „Herz“, „Katze“ oder „Party“.</p> : items.map((item) => cell(item, item.e))}
      </div>
      <div className="pk-emoji-kaomoji-foot" aria-live="polite">
        <span className="pk-emoji-kaomoji-big">{focus ?? "✦"}</span>
        <span className="nova-w-stack">
          <b>{copied && !hover ? (copied.ok ? "Kopiert" : "Kopieren ging nicht") : (focusName ?? "Klick kopiert")}</b>
          <span className="nova-w-small">{copied?.ok && !hover ? "Mit Strg+V einfügen" : "Ein Klick auf ein Emoji kopiert es"}</span>
        </span>
        {copied?.ok && <Check size={16} className="pk-emoji-kaomoji-ok" aria-hidden />}
      </div>
    </div>
  );
}

export const emojiWidget = defineWidget<EmojiConfig>({
  kind: "emoji",
  name: "Emoji-Auswahl",
  description: "Emojis suchen und kopieren: auf Deutsch finden, Hautfarbe wählen, die letzten bleiben griffbereit.",
  category: "creative",
  icon: Smile,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: { skin: 0 },
  keywords: "emoji smiley emoticon suchen kopieren herz daumen gesicht hautfarbe einfügen sticker symbole",
  cardWidth: 316,
  Tile: EmojiTile,
  Card: EmojiCard,
});

// ---------------------------------------------------------------------------
// Kaomoji
// ---------------------------------------------------------------------------

interface Kao {
  face: string;
  name: string;
  hay: string;
}

/** One per line: its name and search words, "|", the face. */
function parseKaomoji(lines: readonly string[]): Kao[] {
  return lines.flatMap((line) => {
    const cut = line.indexOf("|");
    if (cut < 1) return [];
    const name = line.slice(0, cut).trim();
    return [{ face: line.slice(cut + 1), name, hay: norm(name) }];
  });
}

type KaoTab = "mine" | "happy" | "sad" | "angry" | "love" | "surprise" | "animals" | "action";

const KAO_GROUPS: readonly { id: KaoTab; label: string; list: readonly Kao[] }[] = [
  {
    id: "happy",
    label: "Glücklich",
    list: parseKaomoji([
      "Glücklich froh|(◕‿◕)",
      "Lächeln nett|(•‿•)",
      "Strahlen|(＾▽＾)",
      "Jubeln hurra|ヽ(´▽`)/",
      "Freude|\\(^o^)/",
      "Funkeln magie|(ﾉ◕ヮ◕)ﾉ*:･ﾟ✧",
      "Lachen|(≧▽≦)",
      "Grinsen frech|(¬‿¬)",
      "Zufrieden|(´｡• ᵕ •｡`)",
      "Tanzen|┏(･o･)┛♪",
      "Zwinkern|(^_~)",
      "Cool Sonnenbrille|(⌐■_■)",
      "Stolz|(๑•̀ㅂ•́)و✧",
      "Daumen hoch gut|(b ᵔ▽ᵔ)b",
      "Umarmung|(づ｡◕‿‿◕｡)づ",
      "Winken hallo|(*・ω・)ﾉ",
      "Applaus klatschen|(((o(*ﾟ▽ﾟ*)o)))",
    ]),
  },
  {
    id: "sad",
    label: "Traurig",
    list: parseKaomoji([
      "Traurig|(╥﹏╥)",
      "Weinen|(T_T)",
      "Heulen|(ಥ﹏ಥ)",
      "Träne|(;_;)",
      "Enttäuscht|(︶︹︶)",
      "Müde schlafen|(－_－) zzZ",
      "Seufzen|(´-ω-`)",
      "Einsam allein|(つ﹏⊂)",
      "Niedergeschlagen|orz",
      "Bitte bitte flehen|(人•͈ᴗ•͈)",
      "Entschuldigung verbeugen|m(_ _)m",
      "Krank|(×_×;）",
      "Schmollen|(´・ω・`)",
    ]),
  },
  {
    id: "angry",
    label: "Wütend",
    list: parseKaomoji([
      "Wütend|(ಠ_ಠ)",
      "Sauer|(╬ Ò﹏Ó)",
      "Zornig|ヽ(`Д´)ﾉ",
      "Tisch umwerfen|(╯°□°)╯︵ ┻━┻",
      "Tisch zurückstellen|┬─┬ ノ( ゜-゜ノ)",
      "Genervt|(¬_¬)",
      "Skeptisch|(¬､¬)",
      "Kampfbereit|(ง •̀_•́)ง",
      "Fies grinsen|(｀∀´)Ψ",
      "Facepalm|(－‸ლ)",
      "Schnauben|(｀ε´)",
    ]),
  },
  {
    id: "love",
    label: "Verliebt",
    list: parseKaomoji([
      "Verliebt|(♡˙︶˙♡)",
      "Herzchen|(｡♥‿♥｡)",
      "Kuss|(づ￣ ³￣)づ",
      "Küsschen|(*˘︶˘*).｡*♡",
      "Schwärmen|(´∀｀)♡",
      "Verlegen schüchtern|(⁄ ⁄•⁄ω⁄•⁄ ⁄)",
      "Liebe|♡＼(￣▽￣)／♡",
      "Kuscheln|(つ≧▽≦)つ",
      "Herzaugen|(◍•ᴗ•◍)❤",
      "Herz werfen|(ﾉ´з`)ﾉ",
      "Umarmung groß|⊂(・ω・⊂)",
    ]),
  },
  {
    id: "surprise",
    label: "Überrascht",
    list: parseKaomoji([
      "Überrascht|(°o°)",
      "Schock|(ﾟдﾟ)",
      "Erstaunt|Σ(°ロ°)",
      "Wow staunen|(⊙_⊙)",
      "Verwirrt|(⊙_☉)",
      "Fragezeichen|(°ー°〃)",
      "Hmm nachdenken|(。-`ω´-)",
      "Achselzucken keine Ahnung|¯\\_(ツ)_/¯",
      "Peinlich|(^_^;)",
      "Nervös schwitzen|(°▽°;)",
      "Erschrocken|(ﾟoﾟ;)",
    ]),
  },
  {
    id: "animals",
    label: "Tiere",
    list: parseKaomoji([
      "Katze|(=^･ω･^=)",
      "Katze frech|(=｀ω´=)",
      "Katze Pfoten|ฅ^•ﻌ•^ฅ",
      "Katze Augen|(Φ ω Φ)",
      "Bär|ʕ•ᴥ•ʔ",
      "Hund|U･ᴥ･U",
      "Fisch|><(((º>",
      "Schmetterling|Ƹ̵̡Ӝ̵̨̄Ʒ",
      "Pinguin|<(' )",
      "Vogel|(•ө•)",
    ]),
  },
  {
    id: "action",
    label: "Aktion",
    list: parseKaomoji([
      "Salto Jubel|＼(^o^)／",
      "Hände hoch|＼(≧▽≦)／",
      "Salutieren|(｀･ω･´)ゞ",
      "Zaubern Magie|(ﾉ>ω<)ﾉ :｡･::･ﾟ’★,｡･:*:･ﾟ’☆",
      "Kaffee Tasse|c[~]",
      "Spähen verstecken|┬┴┬┴┤(･_├┬┴┬┴",
      "Laufen rennen|ε=ε=ε=┌(;*´Д`)ﾉ",
      "Schlafen|(－.－)...zzz",
      "Bitte danke|_(._.)_",
      "Kampf|(ง'̀-'́)ง",
    ]),
  },
];

const KAO_ALL: readonly Kao[] = (() => {
  const seen = new Set<string>();
  return KAO_GROUPS.flatMap((group) => group.list).filter((item) => !seen.has(item.face) && Boolean(seen.add(item.face)));
})();
const KAO_NAME: ReadonlyMap<string, string> = new Map(KAO_ALL.map((item) => [item.face, item.name] as const));
const KAO_BY_FACE: ReadonlyMap<string, Kao> = new Map(KAO_ALL.map((item) => [item.face, item] as const));

function findKaomoji(query: string): Kao[] {
  const words = norm(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [];
  return KAO_ALL.filter((item) => words.every((word) => item.hay.includes(word)));
}

interface KaoData {
  recent: string[];
  fav: string[];
  /** Null: "Meine" once there is something in it, else the happy ones. */
  tab: KaoTab | null;
}
const KAO_START: KaoData = { recent: [], fav: [], tab: null };
const KAO_BASIC = ["(•‿•)", "(◕‿◕)", "¯\\_(ツ)_/¯", "(╯°□°)╯︵ ┻━┻", "ʕ•ᴥ•ʔ", "(＾▽＾)"];
const KAO_SAMPLE = ["¯\\_(ツ)_/¯", "(◕‿◕)", "(╯°□°)╯︵ ┻━┻", "ʕ•ᴥ•ʔ"];

const strings = (value: unknown): string[] => (Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : []);

function KaomojiTile({ widget, preview, size }: DockWidgetProps) {
  const [data] = useWidgetData<KaoData>(widget.id, KAO_START, !preview);
  const own = preview ? KAO_SAMPLE : unique([...strings(data.fav), ...strings(data.recent)]);
  const all = unique([...own, ...KAO_BASIC]);
  // Small: the shortest face fits the square; bigger: as many lines as there is room for.
  const shown = size === "s" ? all.filter((face) => [...face].length <= 7).slice(0, 1) : all.slice(0, size === "l" ? 3 : 2);
  return (
    <TileBox>
      <span className="pk-emoji-kaomoji-lines" data-size={size}>
        {shown.map((face) => (
          <i key={face}>{face}</i>
        ))}
      </span>
    </TileBox>
  );
}

function KaomojiCard({ widget, preview, keyboard }: DockWidgetProps) {
  const [data, setData] = useWidgetData<KaoData>(widget.id, KAO_START, !preview);
  const [query, setQuery] = useState("");
  const [hover, setHover] = useState<string | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const [copied, copy] = useCopy(preview, keyboard);
  const fav = preview ? KAO_SAMPLE.slice(0, 1) : strings(data.fav);
  const recent = preview ? KAO_SAMPLE : strings(data.recent);
  const mine = unique([...fav, ...recent]);
  const tab: KaoTab = data.tab ?? (mine.length > 0 ? "mine" : "happy");
  const searching = query.trim() !== "";
  // What is in "Meine" may be one of ours or one that got copied elsewhere before: both are faces.
  const asKao = (face: string): Kao => KAO_BY_FACE.get(face) ?? { face, name: "", hay: "" };
  const items = searching ? findKaomoji(query) : tab === "mine" ? mine.map(asKao) : (KAO_GROUPS.find((g) => g.id === tab)?.list ?? []);

  const pick = (face: string) => {
    setSel(face);
    if (!preview) setData((now) => ({ ...now, recent: [face, ...strings(now.recent).filter((r) => r !== face)].slice(0, 20) }));
    void copy(face);
  };
  const toggleFav = () => {
    if (preview || !sel) return;
    setData((now) => {
      const list = strings(now.fav);
      return { ...now, fav: list.includes(sel) ? list.filter((f) => f !== sel) : [sel, ...list].slice(0, 40) };
    });
  };
  const focus = hover ?? sel;
  const focusName = focus ? (KAO_NAME.get(focus) ?? "") : "";
  const isFav = sel !== null && fav.includes(sel);
  return (
    <div className="nova-w-card pk-emoji-kaomoji-card">
      <CardHead icon={Laugh} title="Kaomoji" />
      <SearchField value={query} onChange={setQuery} placeholder="Suchen: Katze, Tisch, Freude …" preview={preview} keyboard={keyboard} />
      {!searching && (
        <div className="pk-emoji-kaomoji-pills" role="tablist" aria-label="Sammlung">
          {[{ id: "mine" as const, label: "Meine" }, ...KAO_GROUPS].map((item) => (
            <button key={item.id} type="button" role="tab" aria-selected={item.id === tab} onClick={() => setData((now) => ({ ...now, tab: item.id }))}>
              {item.label}
            </button>
          ))}
        </div>
      )}
      <div className="pk-emoji-kaomoji-list" role="tabpanel" data-faces>
        {items.length === 0 ? (
          <p className="pk-emoji-kaomoji-none">{searching ? "Dazu gibt es nichts. Probier „Katze“, „Tisch“ oder „Freude“." : "Hier landen deine Favoriten (der Stern) und die zuletzt kopierten."}</p>
        ) : (
          items.map((item) => (
            <button key={item.face} type="button" className="pk-emoji-kaomoji-cell" data-copied={copied?.text === item.face || undefined} aria-label={`${item.name || item.face} kopieren`} title={item.name || undefined} onClick={() => pick(item.face)} onPointerEnter={() => setHover(item.face)} onPointerLeave={() => setHover((now) => (now === item.face ? null : now))}>
              {item.face}
            </button>
          ))
        )}
      </div>
      <div className="pk-emoji-kaomoji-foot" data-faces aria-live="polite">
        <span className="pk-emoji-kaomoji-big">{focus ?? "(•‿•)"}</span>
        <span className="pk-emoji-kaomoji-foot-row">
          <span className="nova-w-stack" style={{ flex: 1 }}>
            <b>{copied && !hover ? (copied.ok ? "Kopiert" : "Kopieren ging nicht") : focusName || "Klick kopiert"}</b>
            <span className="nova-w-small">{copied?.ok && !hover ? "Mit Strg+V einfügen" : "Der Stern merkt sich das zuletzt gewählte"}</span>
          </span>
          {copied?.ok && !hover && <Check size={16} className="pk-emoji-kaomoji-ok" aria-hidden />}
          <button type="button" className="pk-emoji-kaomoji-star" aria-pressed={isFav} aria-label={isFav ? "Favorit entfernen" : "Als Favorit merken"} title={isFav ? "Favorit entfernen" : "Als Favorit merken"} disabled={preview || sel === null} onClick={toggleFav}>
            <Star size={14} fill={isFav ? "currentColor" : "none"} aria-hidden />
          </button>
        </span>
      </div>
    </div>
  );
}

export const kaomojiWidget = defineWidget<Record<string, unknown>>({
  kind: "kaomoji",
  name: "Kaomoji",
  description: "Textgesichter wie ¯\\_(ツ)_/¯ und (╯°□°)╯︵ ┻━┻: suchen, kopieren, Favoriten merken.",
  category: "creative",
  icon: Laugh,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "kaomoji textgesicht emoticon smiley ascii shrug achselzucken tischflip japanisch kopieren gesicht lenny",
  cardWidth: 330,
  Tile: KaomojiTile,
  Card: KaomojiCard,
});
