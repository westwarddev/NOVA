import { useQuery } from "@tanstack/react-query";
import { Plus, X } from "lucide-react";
import { Menu, type MenuEntry } from "@/components/ui/Menu";
import { isDesktop } from "@/lib/native";
import { islandOpenApps } from "../api";
import { type IslandPrefs, LIMITS } from "../types";
import type { UpdatePrefs } from "./useStudioPrefs";

/** Names people know for programs whose file name says little. */
const KNOWN: Record<string, string> = {
  msedge: "Microsoft Edge",
  chrome: "Google Chrome",
  firefox: "Firefox",
  brave: "Brave",
  opera: "Opera",
  spotify: "Spotify",
  discord: "Discord",
  code: "Visual Studio Code",
  explorer: "Explorer",
  windowsterminal: "Terminal",
  winword: "Word",
  excel: "Excel",
  powerpnt: "PowerPoint",
  outlook: "Outlook",
  obs64: "OBS Studio",
  vlc: "VLC",
  steam: "Steam",
};

/** "spotify" → "Spotify": the program's name as people say it. */
export function appName(app: string): string {
  return KNOWN[app] ?? app.charAt(0).toUpperCase() + app.slice(1);
}

/** Island Studio: the apps the island stays out for, even with their window under it. */
export function TuckNeverList({ prefs, update }: { prefs: IslandPrefs; update: UpdatePrefs }) {
  const open = useQuery({ queryKey: ["island", "open-apps"], queryFn: islandOpenApps, enabled: isDesktop(), staleTime: 3_000 });
  const listed = new Set(prefs.tuckNever);
  const choices = (open.data ?? []).filter((app) => !listed.has(app.app));
  const full = prefs.tuckNever.length >= LIMITS.tuckNever;
  const add = (app: string) => update((now) => (now.tuckNever.includes(app) ? now : { ...now, tuckNever: [...now.tuckNever, app] }), "tuckNever");
  const remove = (app: string) => update((now) => ({ ...now, tuckNever: now.tuckNever.filter((a) => a !== app) }), "tuckNever");
  const entries: MenuEntry[] =
    choices.length > 0
      ? choices.map((app) => ({ kind: "item", id: app.app, label: `${appName(app.app)} · ${app.title.length > 34 ? `${app.title.slice(0, 33)}…` : app.title}`, onSelect: () => add(app.app) }))
      : [{ kind: "item", id: "none", label: isDesktop() ? "Keine weiteren offenen Apps" : "Nur in der NOVA-App", disabled: true, onSelect: () => {} }];

  return (
    <div className="flex flex-wrap items-center gap-1.5" aria-label="Nie einfahren bei">
      {prefs.tuckNever.map((app) => (
        <span key={app} className="inline-flex items-center gap-1 rounded-full border border-line bg-white/[0.05] py-1 pr-1 pl-2.5 text-[12px] text-fg">
          {appName(app)}
          <button
            type="button"
            aria-label={`${appName(app)} entfernen`}
            onClick={() => remove(app)}
            className="grid size-[18px] place-items-center rounded-full text-fg-subtle transition-colors hover:bg-white/[0.1] hover:text-fg"
          >
            <X size={11} aria-hidden />
          </button>
        </span>
      ))}
      {!full && (
        <Menu
          label="Offene Apps"
          entries={entries}
          trigger={(props) => (
            <button
              type="button"
              {...props}
              onClick={() => {
                if (isDesktop()) void open.refetch();
                props.onClick();
              }}
              disabled={!prefs.edge || !prefs.tuck}
              className="inline-flex items-center gap-1 rounded-full border border-dashed border-line-strong py-1 pr-2.5 pl-2 text-[12px] text-fg-muted transition-colors hover:bg-white/[0.06] hover:text-fg disabled:opacity-40 disabled:hover:bg-transparent"
            >
              <Plus size={12} aria-hidden />
              App hinzufügen
            </button>
          )}
        />
      )}
    </div>
  );
}
