import { novaIcon } from "./base";

// NOVA's own symbols: a quiet line of one weight, round corners, a soft second tone in the
// body. Each says one thing, so it still reads at 16 px. What lucide already does well
// (arrows, play, plus, check …) stays lucide's.

// --- NOVA -------------------------------------------------------------------

/**
 * NOVA's mark in one colour: the logo's folded N, the band in front, the two stems behind it.
 * For wherever a symbol stands for NOVA; the logo itself is NovaMark.
 */
export const NovaGlyph = novaIcon("nova", () => (
  <>
    <path data-tone="back" d="M2.6 8v12.6l4.6-4.3v-3.8zM21.4 16V3.4l-4.6 4.3v3.8z" />
    <path data-tone="ink" d="M2.6 3.4h6.2l12.6 12.2v5h-6.2L2.6 8.4z" />
  </>
));

/** Talking with NOVA: a speech bubble with a voice in it. */
export const TalkIcon = novaIcon("talk", ({ small }) => {
  const bubble = "M8.2 3.7h7.6a5.2 5.2 0 0 1 5.2 5.2v3.6a5.2 5.2 0 0 1-5.2 5.2h-3l-3.9 3c-.6.45-1.4.05-1.4-.7v-2.4A5.2 5.2 0 0 1 3 12.5V8.9a5.2 5.2 0 0 1 5.2-5.2z";
  return (
    <>
      <path data-tone="soft" d={bubble} />
      <path d={bubble} />
      <path d={small ? "M8.4 9h7.2M8.4 12.6h3.8" : "M7.7 9.8v1.8M12 7.7v6M16.3 9.8v1.8"} />
    </>
  );
});

/** A voice: bars of sound. */
export const VoiceIcon = novaIcon("voice", (pen) => <path strokeWidth={pen.w * 1.2} d={pen.small ? "M4.8 9.2v5.6M12 4.2v15.6M19.2 9.2v5.6" : "M3.4 10.8v2.4M7.7 7.4v9.2M12 3.9v16.2M16.3 7.4v9.2M20.6 10.8v2.4"} />);

// --- The main areas ---------------------------------------------------------

/** Start: home. */
export const StartIcon = novaIcon("start", () => {
  const house = "M3.8 11.3c0-.95.42-1.85 1.15-2.46l5.2-4.36a2.9 2.9 0 0 1 3.7 0l5.2 4.36a3.2 3.2 0 0 1 1.15 2.46v5.6a3.6 3.6 0 0 1-3.6 3.6H7.4a3.6 3.6 0 0 1-3.6-3.6z";
  return (
    <>
      <path data-tone="soft" d={house} />
      <path d={house} />
      <path data-tone="ink" d="M9.5 20.5v-3.9a2.5 2.5 0 0 1 5 0v3.9z" />
    </>
  );
});

/** Mail: an envelope, its flap closed. */
export const MailIcon = novaIcon("mail", ({ box }) => {
  const body = box(2.8, 5, 18.4, 14, 4);
  return (
    <>
      <rect data-tone="soft" {...body} />
      <rect {...body} />
      <path d="M4.4 7.9l5.5 4.5a3.3 3.3 0 0 0 4.2 0l5.5-4.5" />
    </>
  );
});

/** Gestalten: a brush with paint on it. */
export const DesignIcon = novaIcon("design", () => {
  const tip = "M10.4 12.6c1.9.25 3 1.6 2.8 3.4-.3 2.8-2.7 4.5-5.8 4.5-1.8 0-3.3-.4-4.5-1.3 1.35-.45 2-1.3 2.1-2.7.2-2.7 2.5-4.3 5.4-3.9z";
  return (
    <>
      <path data-tone="soft" d={tip} />
      <path data-tone="solid" d={tip} />
      <path d={tip} />
      <path d="M9.7 12.4l7.6-7.9a2.35 2.35 0 0 1 3.35 3.3l-7.5 7.8" />
    </>
  );
});

/** Aufräumen: a broom. */
export const TidyIcon = novaIcon("tidy", () => {
  const skirt = "M6.6 13.2 4.7 18.8a1.3 1.3 0 0 0 1.23 1.7h12.14a1.3 1.3 0 0 0 1.23-1.7l-1.9-5.6z";
  return (
    <>
      <path data-tone="soft" d={skirt} />
      <path d="M12 3.2v6" />
      <path d="M8.4 9.3h7.2a1.8 1.8 0 0 1 1.8 1.8v2.1H6.6v-2.1a1.8 1.8 0 0 1 1.8-1.8z" />
      <path data-tone="solid" d="M8.4 9.3h7.2a1.8 1.8 0 0 1 1.8 1.8v2.1H6.6v-2.1a1.8 1.8 0 0 1 1.8-1.8z" />
      <path d={skirt} />
      <path d="M10 20.4v-3M14 20.4v-3" />
    </>
  );
});

/** Routinen: runs by itself, again and again. */
export const RoutineIcon = novaIcon("routine", () => (
  <>
    <circle data-tone="soft" cx="12" cy="12" r="8.4" />
    <path d="M20.4 12a8.4 8.4 0 1 1-2.5-6l2.3 2.3" />
    <path d="M20.5 4v4.5H16" />
    <path data-tone="ink" d="M10 9.35c0-.75.8-1.2 1.43-.82l4.2 2.6c.6.37.6 1.25 0 1.63l-4.2 2.6A.95.95 0 0 1 10 14.55z" />
  </>
));

/** Mehr: there is more. */
export const MoreIcon = novaIcon("more", () => (
  <>
    <circle data-tone="ink" cx="5" cy="12" r="1.9" />
    <circle data-tone="ink" cx="12" cy="12" r="1.9" />
    <circle data-tone="ink" cx="19" cy="12" r="1.9" />
  </>
));

const TEETH = [0, 45, 90, 135, 180, 225, 270, 315];

/** Einstellungen: a gear. The teeth are full, so they stay apart at 16 px. */
export const SettingsIcon = novaIcon("settings", ({ small }) => (
  <>
    <circle data-tone="soft" cx="12" cy="12" r="6.5" />
    <circle cx="12" cy="12" r="6.6" />
    {TEETH.map((turn) => (
      <rect key={turn} data-tone="ink" x="10.35" y="2" width="3.3" height="3.6" rx="1.1" transform={`rotate(${turn} 12 12)`} />
    ))}
    {small ? <circle data-tone="ink" cx="12" cy="12" r="2.2" /> : <circle cx="12" cy="12" r="2.3" />}
    <circle data-tone="solid" cx="12" cy="12" r="2.3" />
  </>
));

// --- What you design --------------------------------------------------------

/** Stil: a palette. */
export const StyleIcon = novaIcon("style", ({ small }) => {
  const palette = "M12 3.3c-4.9 0-8.8 3.8-8.8 8.7 0 4.9 3.8 8.8 8.6 8.8 1.6 0 2.4-1.05 2.15-2.35-.15-.8-.5-1.35-.3-2.15.25-1 1.1-1.5 2.25-1.5h1.6c2 0 3.3-1.4 3.3-3.4 0-4.6-4-8.1-8.8-8.1z";
  return (
    <>
      <path data-tone="soft" d={palette} />
      <path d={palette} />
      {(small
        ? [
            [8.2, 11.4],
            [14.4, 8.6],
          ]
        : [
            [7.6, 12.2],
            [10.7, 7.9],
            [15.8, 8.9],
          ]
      ).map(([x, y]) => (
        <circle key={x} data-tone="ink" cx={x} cy={y} r={small ? 1.8 : 1.55} />
      ))}
    </>
  );
});

/** Island: the pill at the top of the screen. */
export const IslandIcon = novaIcon("island", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect data-tone="ink" {...pen.fill(8, 7.2, 8, 3.3, 1.65)} />
  </>
));

/** Dock: the bar floating above the bottom of the screen. */
export const DockIcon = novaIcon("dock", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect data-tone="ink" {...pen.fill(6.6, 13.4, 10.8, 3.3, 1.65)} />
  </>
));

/** Windows' taskbar: the strip along the whole edge. */
export const TaskbarIcon = novaIcon("taskbar", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <path data-tone="ink" d="M2.8 14.7h18.4v.9a4.2 4.2 0 0 1-4.2 4.2H7a4.2 4.2 0 0 1-4.2-4.2z" />
  </>
));

/** Desktop: the screen with icons on it. */
export const DesktopIcon = novaIcon("desktop", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 3.6, 18.4, 13.2, 3.6)} />
    <rect {...pen.box(2.8, 3.6, 18.4, 13.2, 3.6)} />
    <path d="M12 16.8v3.4M8.4 20.4h7.2" />
    <rect data-tone="ink" {...pen.fill(6, 6.4, 3, 3, 0.9)} />
    <rect data-tone="ink" {...pen.fill(6, 11, 3, 3, 0.9)} />
  </>
));

/** Fenster: a window with its buttons. */
export const WindowIcon = novaIcon("window", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <path d="M3.4 10.6h17.2" />
    <circle data-tone="ink" cx="7.1" cy="7.5" r="1.25" />
    <circle data-tone="ink" cx="10.9" cy="7.5" r="1.25" />
  </>
));

/** Widgets: tiles of different sizes. */
export const WidgetsIcon = novaIcon("widgets", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(3.2, 3.2, 8, 17.6, 2.7)} />
    <rect data-tone="solid" {...pen.box(3.2, 3.2, 8, 17.6, 2.7)} />
    <rect {...pen.box(3.2, 3.2, 8, 17.6, 2.7)} />
    <circle data-tone="ink" cx="17.7" cy="6.6" r="4" />
    <rect data-tone="soft" {...pen.box(14.6, 13.6, 6.2, 7.2, 2.3)} />
    <rect {...pen.box(14.6, 13.6, 6.2, 7.2, 2.3)} />
  </>
));

// --- The pages under "Mehr" -------------------------------------------------

/** System: the PC's pulse on a screen. */
export const SystemIcon = novaIcon("system", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 3.4, 18.4, 17.2, 4.6)} />
    <rect {...pen.box(2.8, 3.4, 18.4, 17.2, 4.6)} />
    <path d="M6.4 12.6h2.1l2-4.6 3 8 2-3.4h2.1" />
  </>
));

/** Apps: a grid of them. */
export const AppsIcon = novaIcon("apps", (pen) => (
  <>
    {(
      [
        [3.2, 3.2, "soft"],
        [14, 3.2, "soft"],
        [3.2, 14, "soft"],
        [14, 14, "ink"],
      ] as const
    ).map(([x, y, tone]) => (
      <g key={`${x}-${y}`}>
        <rect data-tone={tone} {...pen.box(x, y, 6.8, 6.8, 2.2)} />
        <rect {...pen.box(x, y, 6.8, 6.8, 2.2)} />
      </g>
    ))}
  </>
));

/** Aufgaben & Notizen: one done, one to do. */
export const TasksIcon = novaIcon("tasks", () => (
  <>
    <circle data-tone="ink" cx="6.4" cy="7" r="3.7" />
    <path d="M13.4 7h7.2" />
    <circle data-tone="soft" cx="6.4" cy="17" r="3" />
    <circle cx="6.4" cy="17" r="3" />
    <path d="M13.4 17h7.2" />
  </>
));

/** Discord: people talking. */
export const ChatsIcon = novaIcon("chats", () => {
  const front = "M13.2 9.6h4a3.9 3.9 0 0 1 3.9 3.9v5.9c0 .75-.9 1.15-1.45.65l-2.05-1.85h-4.4a3.9 3.9 0 0 1-3.9-3.9v-.8a3.9 3.9 0 0 1 3.9-3.9z";
  return (
    <>
      <path d="M6.6 13.6 4.4 15.5c-.6.5-1.5.1-1.5-.65V7.7a4.1 4.1 0 0 1 4.1-4.1h5.2a4.1 4.1 0 0 1 4 3.1" />
      <path data-tone="soft" d={front} />
      <path data-tone="solid" d={front} />
      <path d={front} />
    </>
  );
});

/** Live-Infos: a newspaper. */
export const NewsIcon = novaIcon("news", (pen) => (
  <>
    <path data-tone="soft" d="M3 7a3 3 0 0 1 3-3h8.6a3 3 0 0 1 3 3v10.4a2.6 2.6 0 0 0 .6 2.6H6a3 3 0 0 1-3-3z" />
    <path d="M17.6 9.4h.9A2.5 2.5 0 0 1 21 11.9v5.5a2.6 2.6 0 0 1-2.6 2.6H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3h8.6a3 3 0 0 1 3 3v12" />
    <rect data-tone="ink" {...pen.fill(6.2, 7.2, 4.6, 4.6, 1.3)} />
    <path d="M6.9 15.9h6.8M13.6 8v3" />
  </>
));

/** Medien: music. */
export const MediaIcon = novaIcon("media", () => (
  <>
    <path data-tone="soft" d="M9.6 6.9c0-.8.55-1.45 1.3-1.6l7-1.4c.9-.2 1.8.5 1.8 1.45v2.6L9.6 10z" />
    <path d="M9.6 17.4V6.9c0-.8.55-1.45 1.3-1.6l7-1.4c.9-.2 1.8.5 1.8 1.45v10.4" />
    <path d="M9.7 10l9.9-2" />
    <circle data-tone="ink" cx="6.9" cy="17.4" r="3.4" />
    <circle data-tone="ink" cx="17" cy="15.8" r="3.4" />
  </>
));

const FOLDER = "M3 7.2a3.2 3.2 0 0 1 3.2-3.2h2.6c.85 0 1.65.34 2.25.94l.8.8c.6.6 1.4.94 2.25.94h3.7A3.2 3.2 0 0 1 21 9.9v6.9a3.2 3.2 0 0 1-3.2 3.2H6.2A3.2 3.2 0 0 1 3 16.8z";

/** Dateien: a folder. */
export const FilesIcon = novaIcon("files", () => (
  <>
    <path data-tone="soft" d={FOLDER} />
    <path data-tone="solid" d="M3 10.8h18v6a3.2 3.2 0 0 1-3.2 3.2H6.2A3.2 3.2 0 0 1 3 16.8z" />
    <path d={FOLDER} />
    <path d="M3.2 10.8h17.6" />
  </>
));

/** NOVA Finder: looking through folders. */
export const FinderIcon = novaIcon("finder", () => (
  <>
    <path data-tone="soft" d={FOLDER} />
    <path d="M9.8 20H6.2A3.2 3.2 0 0 1 3 16.8V7.2A3.2 3.2 0 0 1 6.2 4h2.6c.85 0 1.65.34 2.25.94l.8.8c.6.6 1.4.94 2.25.94h3.7A3.2 3.2 0 0 1 21 9.9v.6" />
    <circle cx="15.9" cy="15.9" r="3.5" />
    <path d="M18.6 18.6 21 21" />
  </>
));

/** Plugins: a piece that fits. */
export const PluginIcon = novaIcon("plugin", () => {
  const piece = "M3.4 10.5a2.6 2.6 0 0 1 2.6-2.6h1.5c.65 0 1-.65.8-1.27a2.65 2.65 0 1 1 5 0c-.2.62.15 1.27.8 1.27h1.4a2.6 2.6 0 0 1 2.6 2.6v1.3c0 .65.65 1 1.27.8a2.55 2.55 0 1 1 0 4.8c-.62-.2-1.27.15-1.27.8v.2a2.6 2.6 0 0 1-2.6 2.6H6a2.6 2.6 0 0 1-2.6-2.6z";
  return (
    <>
      <path data-tone="soft" d={piece} />
      <path d={piece} />
    </>
  );
});

// --- Settings ---------------------------------------------------------------

/** You. */
export const PersonIcon = novaIcon("person", () => {
  const body = "M12 13.8c-3.9 0-6.8 1.95-7.5 4.9-.2.95.5 1.8 1.45 1.8h12.1c.95 0 1.65-.85 1.45-1.8-.7-2.95-3.6-4.9-7.5-4.9z";
  return (
    <>
      <path data-tone="soft" d={body} />
      <path d={body} />
      <circle data-tone="soft" cx="12" cy="7.5" r="3.9" />
      <circle cx="12" cy="7.5" r="3.9" />
    </>
  );
});

/** Profile: one look laid over another. */
export const LayersIcon = novaIcon("layers", () => {
  const top = "M10.6 3.7a2.9 2.9 0 0 1 2.8 0l6.9 3.8c.9.5.9 1.8 0 2.3l-6.9 3.8a2.9 2.9 0 0 1-2.8 0L3.7 9.8c-.9-.5-.9-1.8 0-2.3z";
  return (
    <>
      <path data-tone="soft" d={top} />
      <path data-tone="solid" d={top} />
      <path d={top} />
      <path d="M3.4 14.6l7.2 4a2.9 2.9 0 0 0 2.8 0l7.2-4" />
    </>
  );
});

/** Navigation: the bar at the window's side. */
export const SidebarIcon = novaIcon("sidebar", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect {...pen.box(2.8, 4.2, 18.4, 15.6, 4.2)} />
    <rect data-tone="ink" {...pen.fill(6, 7.4, 3.3, 9.2, 1.4)} />
  </>
));

/** Gedächtnis: a notebook with a ribbon in it. */
export const MemoryIcon = novaIcon("memory", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(4.2, 3.2, 15.6, 17.6, 3.8)} />
    <rect {...pen.box(4.2, 3.2, 15.6, 17.6, 3.8)} />
    <path data-tone="ink" d="M11.6 3.2h4.8v7.3c0 .5-.58.78-.97.46L14 9.8l-1.43 1.16a.6.6 0 0 1-.97-.46z" />
    {!pen.small && <path d="M8 16.4h8" />}
  </>
));

/** Spiele: a controller. */
export const GamesIcon = novaIcon("games", ({ small }) => {
  const pad = "M7.6 6.4h8.8a5.1 5.1 0 0 1 5 4.1l.95 4.9a2.9 2.9 0 0 1-4.95 2.55L15.2 15.6H8.8l-2.2 2.35a2.9 2.9 0 0 1-4.95-2.55l.95-4.9a5.1 5.1 0 0 1 5-4.1z";
  return (
    <>
      <path data-tone="soft" d={pad} />
      <path d={pad} />
      <path d={small ? "M8.2 8.8v4.4M6 11h4.4" : "M8.4 9.2v3.6M6.6 11h3.6"} />
      {small ? <circle data-tone="ink" cx="16.2" cy="11" r="1.8" /> : <circle data-tone="ink" cx="15" cy="12.1" r="1.25" />}
      {!small && <circle data-tone="ink" cx="17.4" cy="9.8" r="1.25" />}
    </>
  );
});

/** KI-Anbieter: the key. */
export const KeyIcon = novaIcon("key", ({ small }) => (
  <>
    <circle data-tone="soft" cx="8" cy="16" r="4.8" />
    <circle cx="8" cy="16" r="4.8" />
    <path d="M11.5 12.5 20.4 3.6M16.2 7.8l3 3" />
    {!small && <circle data-tone="ink" cx="8" cy="16" r="1.4" />}
  </>
));

/** Sprache auf diesem PC, the processor: a chip. */
export const ChipIcon = novaIcon("chip", (pen) => (
  <>
    <path d="M9.2 2.8v2.6M14.8 2.8v2.6M9.2 18.6v2.6M14.8 18.6v2.6M2.8 9.2h2.6M2.8 14.8h2.6M18.6 9.2h2.6M18.6 14.8h2.6" />
    <rect data-tone="soft" {...pen.box(5.6, 5.6, 12.8, 12.8, 3.2)} />
    <rect {...pen.box(5.6, 5.6, 12.8, 12.8, 3.2)} />
    {!pen.small && <rect data-tone="ink" {...pen.fill(9.4, 9.4, 5.2, 5.2, 1.4)} />}
  </>
));

/** Aussprache: how letters sound. */
export const PronounceIcon = novaIcon("pronounce", () => (
  <>
    <path d="M3 17.8 7.4 6.6c.25-.6 1.1-.6 1.35 0l4.4 11.2M4.7 13.9h6.8" />
    <path d="M16.4 9.2a4.7 4.7 0 0 1 0 5.6M19.2 6.8a8.6 8.6 0 0 1 0 10.4" />
  </>
));

/** Start mit Windows, power. */
export const PowerIcon = novaIcon("power", () => (
  <>
    <circle data-tone="soft" cx="12" cy="12.8" r="7.8" />
    <path d="M7.4 6.5a7.8 7.8 0 1 0 9.2 0" />
    <path d="M12 3.4v7.4" />
  </>
));

/** Updates: something new comes in. */
export const UpdateIcon = novaIcon("update", () => (
  <>
    <circle data-tone="soft" cx="12" cy="12" r="8.8" />
    <circle cx="12" cy="12" r="8.8" />
    <path d="M12 7.4v8.8M8.3 12.7l3.7 3.7 3.7-3.7" />
  </>
));

/** Integrationen: plugged in. */
export const PlugIcon = novaIcon("plug", () => {
  const body = "M6.4 8.8h11.2v3a5.6 5.6 0 0 1-11.2 0z";
  return (
    <>
      <path data-tone="soft" d={body} />
      <path data-tone="solid" d={body} />
      <path d={body} />
      <path d="M9.2 8.6V3.6M14.8 8.6V3.6M12 17.6v3.2" />
    </>
  );
});

/** Leistung, at a glance: a gauge. */
export const GaugeIcon = novaIcon("gauge", () => (
  <>
    <path data-tone="soft" d="M5.7 19.2a9 9 0 1 1 12.6 0z" />
    <path d="M5.7 19.2a9 9 0 1 1 12.6 0" />
    <path d="M12 13.2l3.7-4.4" />
    <circle data-tone="ink" cx="12" cy="13.4" r="1.9" />
  </>
));

/** Steuerung: the pointer. */
export const PointerIcon = novaIcon("pointer", () => {
  const arrow = "M4 5.6C3.6 4.6 4.6 3.6 5.6 4l14 5.4c1.05.4 1 1.9-.08 2.23l-5.3 1.65c-.45.14-.8.5-.94.94l-1.65 5.3c-.33 1.08-1.83 1.13-2.23.08z";
  return (
    <>
      <path data-tone="soft" d={arrow} />
      <path data-tone="solid" d={arrow} />
      <path d={arrow} />
    </>
  );
});

/** Fernsteuerung: the phone in front of the PC. */
export const RemoteIcon = novaIcon("remote", (pen) => (
  <>
    <path d="M10.6 16.4H6a3.2 3.2 0 0 1-3.2-3.2V6.8A3.2 3.2 0 0 1 6 3.6h10a3.2 3.2 0 0 1 3.2 3.2v.4M7.4 20.2h3.2" />
    <rect data-tone="soft" {...pen.box(14, 10.4, 7.2, 10.4, 2.4)} />
    <rect data-tone="solid" {...pen.box(14, 10.4, 7.2, 10.4, 2.4)} />
    <rect {...pen.box(14, 10.4, 7.2, 10.4, 2.4)} />
  </>
));

/** Tastenkürzel: a keyboard. */
export const KeysIcon = novaIcon("keys", (pen) => (
  <>
    <rect data-tone="soft" {...pen.box(2, 5.6, 20, 12.8, 3.6)} />
    <rect {...pen.box(2, 5.6, 20, 12.8, 3.6)} />
    <path d="M8.4 14.6h7.2" />
    {(pen.small ? [7, 12, 17] : [6.3, 10.1, 13.9, 17.7]).map((x) => (
      <circle key={x} data-tone="ink" cx={x} cy="10" r="1.15" />
    ))}
  </>
));

/** Datenschutz: protected. */
export const ShieldIcon = novaIcon("shield", () => {
  const shield = "M11.2 3.1a2.4 2.4 0 0 1 1.6 0l5.4 1.95a2.4 2.4 0 0 1 1.6 2.26v4.2c0 4.4-2.8 7.6-7.1 9.2-.45.16-.95.16-1.4 0-4.3-1.6-7.1-4.8-7.1-9.2v-4.2c0-1.01.63-1.91 1.6-2.26z";
  return (
    <>
      <path data-tone="soft" d={shield} />
      <path d={shield} />
      <path d="M8.5 11.9l2.5 2.5 4.6-4.8" />
    </>
  );
});

// --- Small ones -------------------------------------------------------------

/** Orakel: a crystal ball. */
export const CrystalIcon = novaIcon("crystal", () => (
  <>
    <circle data-tone="soft" cx="12" cy="10.2" r="7" />
    <circle cx="12" cy="10.2" r="7" />
    <path d="M8.6 9.4a3.8 3.8 0 0 1 2.9-2.9" />
    <path data-tone="ink" d="M7.2 17.4h9.6l1.1 2.4a1 1 0 0 1-.9 1.4H7a1 1 0 0 1-.9-1.4z" />
  </>
));

/** Begrüßung: a friendly hello. */
export const HelloIcon = novaIcon("hello", ({ small }) => {
  const bubble = "M8.2 3.7h7.6a5.2 5.2 0 0 1 5.2 5.2v3.6a5.2 5.2 0 0 1-5.2 5.2h-3l-3.9 3c-.6.45-1.4.05-1.4-.7v-2.4A5.2 5.2 0 0 1 3 12.5V8.9a5.2 5.2 0 0 1 5.2-5.2z";
  return (
    <>
      <path data-tone="soft" d={bubble} />
      <path d={bubble} />
      <path d="M8.4 11.2a4.3 4.3 0 0 0 7.2 0" />
      {!small && <path d="M9.2 7.9v.3M14.8 7.9v.3" />}
    </>
  );
});

/** Papierkorb; `icon-on` shows that something is in there. */
export const TrashIcon = novaIcon("trash", ({ small }) => (
  <>
    <path data-tone="soft" d="M5.4 7.4h13.2l-.85 10.7a2.8 2.8 0 0 1-2.8 2.6h-5.9a2.8 2.8 0 0 1-2.8-2.6z" />
    <path d="M3.8 6.8h16.4M8.8 6.6V5.3a2.1 2.1 0 0 1 2.1-2.1h2.2a2.1 2.1 0 0 1 2.1 2.1v1.3" />
    <path d="M5.5 7l.75 11.1a2.8 2.8 0 0 0 2.8 2.6h5.9a2.8 2.8 0 0 0 2.8-2.6L18.5 7" />
    <path d={small ? "M12 11v5.4" : "M10 11v5.4M14 11v5.4"} />
  </>
));
