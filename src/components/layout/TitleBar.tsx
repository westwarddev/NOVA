import { Check, Layers, Search, Settings } from "lucide-react";
import { NovaGlyph } from "@/components/icons";
import { NovaMark } from "@/components/brand/NovaMark";
import { Kbd } from "@/components/ui/Badge";
import { Menu, type MenuEntry } from "@/components/ui/Menu";
import { NotificationButton } from "@/features/notifications/NotificationUI";
import { useProfile } from "@/features/profile/useProfile";
import { useProfiles } from "@/features/profiles/store";
import { cn } from "@/lib/cn";
import { uiLocale, useNow } from "@/lib/time";
import { type TitleBarClock as TitleBarClockMode, useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";
import { clockParts } from "@/widgets/builtin/clocks/time";
import { WindowControls } from "./WindowControls";

const ROUND_BUTTON = "flex size-9 items-center justify-center rounded-full text-fg-muted transition-colors hover:bg-white/[0.08] hover:text-fg";

/**
 * NOVA 2.0's top bar: one floating pill across the window. The mark and the name, the
 * search in the middle (it is how most things are found), and on the right NOVA AI, the
 * notifications and the profile. The window's own buttons sit outside it. Everything that
 * isn't a control moves the window.
 */
export function TitleBar() {
  const setPaletteOpen = useUi((s) => s.setPaletteOpen);
  const navigate = useUi((s) => s.navigate);
  const route = useUi((s) => s.route);
  const titleBarClock = useSettings((s) => s.titleBarClock);

  return (
    <header data-tauri-drag-region className="relative z-30 flex h-[70px] shrink-0 items-center gap-3 px-3">
      <div data-tauri-drag-region className="glass flex h-[52px] min-w-0 flex-1 items-center gap-3 rounded-full pr-2 pl-3">
        <div data-tauri-drag-region className="flex shrink-0 items-center gap-2.5 pr-1">
          <NovaMark size={30} />
          <div data-tauri-drag-region className="hidden min-[1120px]:block">
            <p data-tauri-drag-region className="text-[14px] leading-none font-semibold tracking-[0.2em] text-fg">
              NOVA
            </p>
            <p data-tauri-drag-region className="mt-1 text-[10.5px] leading-none whitespace-nowrap text-fg-subtle" title={`Installierte Version: ${__NOVA_VERSION__}`}>
              Dein PC, dein Stil · v{__NOVA_VERSION__}
            </p>
          </div>
        </div>
        <span aria-hidden className="hidden h-7 w-px shrink-0 bg-white/[0.08] min-[1120px]:block" />

        <div data-tauri-drag-region className="flex min-w-0 flex-1 justify-center">
          <button
            type="button"
            onClick={() => setPaletteOpen(true)}
            className="flex h-9 w-full max-w-[620px] min-w-0 items-center gap-2.5 rounded-full border border-white/[0.08] bg-white/[0.035] px-4 text-left text-[13px] text-fg-subtle transition-colors duration-200 hover:border-white/[0.14] hover:bg-white/[0.06] hover:text-fg-muted"
          >
            <Search size={15} aria-hidden className="shrink-0" />
            <span className="flex-1 truncate">Befehl suchen oder ausführen …</span>
            <span className="hidden items-center gap-1 min-[860px]:flex" aria-hidden>
              <Kbd>Strg</Kbd>
              <Kbd>K</Kbd>
            </span>
          </button>
        </div>

        <div data-tauri-drag-region className="flex shrink-0 items-center gap-1">
          {titleBarClock !== "off" && <TitleBarClock mode={titleBarClock} />}
          <button type="button" aria-label="NOVA AI" title="NOVA AI" aria-current={route === "ai" ? "page" : undefined} onClick={() => navigate("ai")} className={cn(ROUND_BUTTON, route === "ai" && "bg-white/[0.08] text-accent-text")}>
            <NovaGlyph size={17} aria-hidden />
          </button>
          <NotificationButton />
          <ProfileMenu />
        </div>
      </div>
      <WindowControls />
    </header>
  );
}

/** The profile: who is using NOVA, and the switch between saved profiles. */
function ProfileMenu() {
  const profile = useProfile();
  const profiles = useProfiles((s) => s.profiles);
  const activeId = useProfiles((s) => s.activeId);
  const apply = useProfiles((s) => s.apply);
  const navigate = useUi((s) => s.navigate);
  const openSettings = useUi((s) => s.openSettings);
  const active = profiles.find((p) => p.id === activeId);
  const name = profile.fullName ?? "Lokaler Nutzer";
  const entries: MenuEntry[] = [
    ...profiles.map(
      (p): MenuEntry => ({ kind: "item", id: p.id, label: p.name, checked: p.id === activeId, icon: p.id === activeId ? <Check size={14} /> : null, onSelect: () => apply(p.id) }),
    ),
    { kind: "separator", id: "sep" },
    { kind: "item", id: "manage", label: "Profile verwalten …", icon: <Layers size={14} />, onSelect: () => openSettings("profiles") },
    { kind: "item", id: "settings", label: "Einstellungen", icon: <Settings size={14} />, onSelect: () => navigate("settings") },
  ];

  return (
    <Menu
      label="Profile"
      align="end"
      entries={entries}
      trigger={(props) => (
        <button
          type="button"
          {...props}
          aria-label={`Profil: ${name}${active ? `, Profil ${active.name}` : ""}`}
          title={active ? `${name} · Profil ${active.name}` : name}
          className="ml-0.5 flex size-9 items-center justify-center rounded-full transition-[box-shadow] hover:shadow-[0_0_0_3px_rgb(255_255_255/0.08)]"
        >
          <span className="accent-gradient flex size-8 items-center justify-center rounded-full text-[12px] font-semibold text-on-accent">{profile.initials}</span>
        </button>
      )}
    />
  );
}

/** Its own component, so no minute timer runs and the bar stays still while the clock is off. */
function TitleBarClock({ mode }: { mode: Exclude<TitleBarClockMode, "off"> }) {
  const now = useNow(60_000);
  const use24Hour = useSettings((s) => s.use24HourClock);
  const locale = uiLocale();
  const clock = clockParts(now, use24Hour, locale);
  const date = new Intl.DateTimeFormat(locale, { weekday: "short", day: "numeric", month: "short" }).format(now);

  return (
    <span data-tauri-drag-region className="mr-1.5 text-[12px] whitespace-nowrap text-fg-muted tabular-nums">
      {mode === "time-date" ? `${date} · ` : ""}
      {clock.time}
      {clock.period ? ` ${clock.period}` : ""}
    </span>
  );
}
