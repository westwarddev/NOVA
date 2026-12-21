import { Layers, Palette, Wind } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import type { RouteId } from "@/app/navigation";
import { type Choice, ChoiceCards, PreviewStage, ResetButton, SettingCard } from "@/components/settings-kit";
import { type AccentSetting, accentStyleVariables, deriveAccentTokens, resolveAccentColor, sameAccent } from "@/design/accent";
import { tintedGlass } from "@/design/backdrop";
import { currentLook, type Look, type LookId, lookBackground, LOOKS } from "@/design/looks";
import { useWallpaperPalette } from "@/design/wallpaper";
import { defaultSettings, type MotionPreference, useSettings } from "@/stores/settings";
import { AccentCard, accentName } from "./AccentSettings";
import { BackgroundCard, GlassCard, ShapeCard } from "./BackdropSettings";
import { MiniNova } from "./MiniNova";
import { SettingsSection } from "./SettingsLayout";

/** How something arrives with each motion setting, as a small curve. */
function Curve({ path }: { path: string }) {
  return (
    <svg viewBox="0 0 64 40" className="h-10 w-16 text-accent-text" aria-hidden>
      <path d="M4 34 H60" stroke="currentColor" strokeOpacity="0.2" strokeWidth="1" />
      <path d={path} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

const MOTION_OPTIONS: readonly { value: MotionPreference; label: string; description: string; preview: ReactNode }[] = [
  { value: "system", label: "Wie Windows", description: "Folgt deinem PC", preview: <Curve path="M4 34 C20 34 24 8 60 8" /> },
  { value: "reduced", label: "Reduziert", description: "Wechselt ohne Gleiten", preview: <Curve path="M4 34 H30 V8 H60" /> },
  { value: "full", label: "Voll", description: "Alles gleitet und federt", preview: <Curve path="M4 34 C18 34 22 2 36 4 C44 5 46 9 60 8" /> },
];

/** A look in small: its background, a pane of its glass and a dot of its accent. */
function LookPreview({ look }: { look: Look }) {
  const { settings } = look;
  return (
    <span aria-hidden className="relative block h-12 w-24 overflow-hidden rounded-[10px] border border-line" style={{ backgroundImage: lookBackground(look) }}>
      <span className="absolute inset-0" style={{ backgroundColor: `rgb(0 0 0 / ${settings.backdropDim / 200})` }} />
      <span
        className="absolute inset-x-2.5 top-2.5 bottom-2.5 flex items-center gap-1.5 border border-white/15 px-2"
        style={{ backgroundColor: tintedGlass(settings.glassTint, settings.glassOpacity + 20), borderRadius: (7 * settings.cornerScale) / 100 }}
      >
        <span className="size-2 rounded-full" style={{ backgroundColor: resolveAccentColor(settings.accent) }} />
        <span className="h-1 flex-1 rounded-full bg-white/35" />
      </span>
    </span>
  );
}

const LOOK_OPTIONS: readonly Choice<LookId>[] = LOOKS.map((look) => ({ value: look.id, label: look.label, description: look.description, preview: <LookPreview look={look} /> }));

/** One click dresses NOVA in a whole design; changing anything by hand afterwards leaves no look chosen. */
function LookCard() {
  const current = useSettings((s) => currentLook(s));
  return (
    <SettingCard title="Look" description="Ein Design als Paket: Farbe, Hintergrund, Glas und Ecken auf einmal. Danach kannst du alles einzeln weiter anpassen." icon={Layers}>
      <div data-setting="Look">
        <ChoiceCards
          label="Look"
          columns={4}
          value={current}
          options={LOOK_OPTIONS}
          onChange={(id) => {
            const look = LOOKS.find((entry) => entry.id === id);
            if (look) useSettings.setState(look.settings);
          }}
        />
      </div>
    </SettingCard>
  );
}

/** Everything this page sets, back to how NOVA ships it. */
function resetAppearance() {
  const { accent, transparency, motion, wallpaperBackdrop, backdropGradient, backdropDim, glassOpacity, backdropImage, backdropBlur, backdropAnimated, glassTint, cornerScale, uiFont } = defaultSettings();
  useSettings.setState({ accent, transparency, motion, wallpaperBackdrop, backdropGradient, backdropDim, glassOpacity, backdropImage, backdropBlur, backdropAnimated, glassTint, cornerScale, uiFont });
}

/**
 * Settings → Darstellung. A small NOVA window on a stage shows what is being set:
 * background, glass, corners, font and motion as they are, the accent as a draft
 * that only the stage wears until it is applied.
 */
export function AppearanceSettings() {
  const applied = useSettings((s) => s.accent);
  const setAccent = useSettings((s) => s.setAccent);
  const motion = useSettings((s) => s.motion);
  const setMotion = useSettings((s) => s.setMotion);
  const wallpaper = useWallpaperPalette();
  const [draft, setDraft] = useState<AccentSetting>(applied);
  const [page, setPage] = useState<RouteId>("home");

  // Follows an accent set elsewhere (the command palette, a profile, a background preset).
  useEffect(() => setDraft(applied), [applied]);

  // A new motion setting shows itself: the small window changes its page once.
  const shownMotion = useRef(motion);
  useEffect(() => {
    if (shownMotion.current === motion) return;
    shownMotion.current = motion;
    setPage((now) => (now === "home" ? "system" : "home"));
  }, [motion]);

  const tokens = useMemo(() => deriveAccentTokens(resolveAccentColor(draft)), [draft]);
  const dirty = !sameAccent(draft, applied);

  return (
    <SettingsSection
      id="appearance"
      title="Darstellung"
      description="Akzentfarbe, Hintergrund, Glas, Ecken, Schrift und Bewegung. Die Vorschau zeigt jede Änderung sofort."
      icon={Palette}
      actions={<ResetButton label="Zurücksetzen …" onReset={resetAppearance} />}
    >
      <PreviewStage
        label="Vorschau: ein kleines NOVA-Fenster mit deiner Darstellung"
        backdrop="dusk"
        taskbar
        height={304}
        sticky
        // The draft accent, for the small window only.
        style={accentStyleVariables(tokens) as CSSProperties}
        corner={dirty ? <span className="rounded-full border border-warning/30 bg-black/50 px-2.5 py-1 text-[11.5px] font-medium text-warning backdrop-blur-md">Vorschau: {accentName(draft)}</span> : undefined}
      >
        <div className="flex h-full items-start justify-center px-4 pt-4">
          <MiniNova page={page} onPage={setPage} />
        </div>
      </PreviewStage>

      <LookCard />
      <AccentCard applied={applied} draft={draft} tokens={tokens} wallpaper={wallpaper} onDraft={setDraft} onApply={() => setAccent(draft)} />
      <BackgroundCard />
      <GlassCard />
      <ShapeCard />
      <SettingCard title="Bewegung" description="Wie Seiten wechseln, Schalter gleiten und Karten federn." icon={Wind}>
        <div data-setting="Bewegung">
          <ChoiceCards label="Bewegung" value={motion} options={MOTION_OPTIONS} onChange={setMotion} />
        </div>
      </SettingCard>
    </SettingsSection>
  );
}
