// The design picker: choose how NOVA looks on this phone. Small pictures of the start
// screen show every design before it is worn; a tap puts it on, softly (ui/DesignVeil.tsx).
import { useState } from "react";
import { ScrollView, useWindowDimensions, View } from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { type Appearance, useAppearance } from "../src/appearance";
import { fromHsl, isHex, normalizeHex, toHsl } from "../src/design/color";
import { ACCENTS, CORNERS, type DesignChoice, PRESETS, resolveDesign } from "../src/design/design";
import { haptic } from "../src/haptics";
import { useCompanion } from "../src/store";
import { fonts, space, themed, themeFor, TOUCH, useScheme, useTheme } from "../src/theme";
import { Button, Card, DesignPreview, goBack, Icon, IconButton, Press, PreviewFrame, Screen, ScreenHeader, SectionHeader, type Segment, SegmentedControl, Sheet, Slider, Text, TextField } from "../src/ui";

const APPEARANCE: readonly Segment<Appearance>[] = [
  { value: "dark", label: "Dunkel" },
  { value: "light", label: "Hell" },
  { value: "system", label: "Wie Handy" },
];

const RAINBOW = `linear-gradient(90deg, ${[0, 60, 120, 180, 240, 300, 360].map((h, i) => `${fromHsl({ h: h % 360, s: 85, l: 72 })} ${Math.round((i * 100) / 6)}%`).join(", ")})`;

const PREVIEW = 116;

/** Mixing an own accent: a hue to slide along, or the exact value. The preview wears it at once, the app on "Übernehmen". */
function AccentSheet({ visible, start, choice, onClose, onPick }: { visible: boolean; start: string; choice: DesignChoice; onClose: () => void; onPick: (accent: string) => void }) {
  const styles = useStyles();
  const pc = useAppearance((s) => s.wanted.pc);
  const scheme = useScheme(useAppearance((s) => s.wanted.mode));
  const [color, setColor] = useState(start);
  const [typed, setTyped] = useState<string | null>(null);
  const wrong = typed !== null && !normalizeHex(typed);
  // Every hue as bright and clear as NOVA's own accents: that reads on dark and on light.
  const slide = (h: number) => {
    setTyped(null);
    setColor(fromHsl({ h, s: 85, l: 72 }));
  };
  return (
    <Sheet
      visible={visible}
      onClose={onClose}
      title="Eigener Akzent"
      footer={
        <>
          <Button label="Übernehmen" icon="check" disabled={wrong} onPress={() => onPick(color)} />
          <Button label="Abbrechen" kind="ghost" onPress={onClose} />
        </>
      }
    >
      <View style={styles.mix}>
        <DesignPreview theme={themeFor({ choice: { ...choice, accent: color }, pc }, scheme)} width={96} height={148} />
        <View style={styles.mixText}>
          <TextField
            label="Farbwert"
            value={typed ?? color}
            onChangeText={(text) => {
              setTyped(text);
              const hex = normalizeHex(text);
              if (hex) setColor(hex);
            }}
            autoCapitalize="none"
            autoCorrect={false}
            maxLength={7}
            error={wrong ? "Zum Beispiel #8fb6ff" : null}
          />
        </View>
      </View>
      <Slider label="Farbton" quiet value={Math.round(toHsl(color).h)} min={0} max={359} step={1} text={(h) => `${h} Grad`} track={RAINBOW} thumb={color} onChange={slide} onDone={slide} />
    </Sheet>
  );
}

export default function DesignScreen() {
  const styles = useStyles();
  const { colors, design } = useTheme();
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  const { mode, choice, pc } = useAppearance((s) => s.wanted);
  const scheme = useScheme(mode);
  const paired = useCompanion((s) => s.pc !== null);
  const setSettings = useCompanion((s) => s.setSettings);
  const [corners, setCorners] = useState<number | null>(null);
  const [mixing, setMixing] = useState(false);

  const keep = (next: DesignChoice) => void setSettings({ design: next });
  const same = resolveDesign({ ...choice, accent: null, corners: null }, pc);
  const bases = [
    { id: "pc" as const, title: "Wie am PC", note: pc ? resolveDesign({ base: "pc", accent: null, corners: null }, pc).name : "wartet auf den PC" },
    ...PRESETS.map((preset) => ({ id: preset.id, title: preset.name, note: preset.mood })),
  ];
  const selected = Math.max(0, bases.findIndex((base) => base.id === choice.base));
  const step = PREVIEW + 12 + space.sm;
  const [start] = useState(() => ({ x: Math.max(0, selected * step - (width - step) / 2), y: 0 }));
  const ownAccent = choice.accent !== null && !ACCENTS.some((accent) => accent.color === choice.accent);
  const shownCorners = corners ?? design.corners;

  return (
    <Screen>
      <ScrollView contentContainerStyle={[styles.page, { paddingTop: insets.top + space.lg, paddingBottom: insets.bottom + space.xxl }]} showsVerticalScrollIndicator={false}>
        <View style={styles.inset}>
          <ScreenHeader title="Design" left={<IconButton icon="back" label="Zurück" onPress={goBack} />} />
        </View>

        <ScrollView
          horizontal
          showsHorizontalScrollIndicator={false}
          contentContainerStyle={styles.strip}
          snapToInterval={step}
          decelerationRate="fast"
          accessibilityRole="radiogroup"
          accessibilityLabel="Design"
          // Starts at the design in use, so its neighbours are one swipe away.
          contentOffset={start}
        >
          {bases.map((base) => {
            const active = base.id === choice.base;
            // The design in use with the user's own accent and corners, every other as it comes.
            const look = { choice: active ? { ...choice, corners: corners ?? choice.corners } : { base: base.id, accent: null, corners: null }, pc };
            return (
              <Press
                key={base.id}
                role="radio"
                label={`${base.title}. ${base.note}`}
                state={{ selected: active }}
                haptic="select"
                onPress={() => {
                  if (!active) keep({ base: base.id, accent: null, corners: null });
                }}
                style={styles.choice}
              >
                <PreviewFrame selected={active} radius={28}>
                  <DesignPreview theme={themeFor(look, scheme)} width={PREVIEW} height={206} />
                </PreviewFrame>
                <View style={styles.choiceText}>
                  <Text variant="callout" tone="text" style={active && styles.strong} numberOfLines={1} maxFontSizeMultiplier={1.2}>
                    {base.title}
                  </Text>
                  <Text variant="footnote" numberOfLines={2} maxFontSizeMultiplier={1.2}>
                    {base.note}
                  </Text>
                </View>
              </Press>
            );
          })}
        </ScrollView>

        <View style={styles.inset}>
          {choice.base === "pc" && (
            <Text variant="footnote" style={styles.hint}>
              {pc
                ? "Änderst du das Design am PC, zieht dein Handy mit. Ist der PC aus, bleibt das letzte."
                : paired
                  ? "Dein PC schickt sein Design, sobald dort NOVA 2.0 läuft und er verbunden ist. Bis dahin trägt die App NOVA 2.0."
                  : "Sobald ein PC mit NOVA 2.0 gekoppelt ist, trägt die App sein Design."}
            </Text>
          )}

          <SectionHeader title="Akzentfarbe" />
          <Card style={styles.swatches}>
            <Swatch label="Wie im Design" color={same.design.accent} active={choice.accent === null} onPress={() => keep({ ...choice, accent: null })} from />
            {ACCENTS.map((accent) => (
              <Swatch key={accent.color} label={accent.name} color={accent.color} active={choice.accent === accent.color} onPress={() => keep({ ...choice, accent: accent.color })} />
            ))}
            <Press label="Eigene Farbe mischen" state={{ selected: ownAccent }} onPress={() => setMixing(true)} containerStyle={styles.fifth} style={styles.swatch}>
              <View style={[styles.dot, styles.own, ownAccent && isHex(choice.accent ?? "") ? { backgroundColor: choice.accent ?? undefined, backgroundImage: "none" } : null]}>
                <Icon name="plus" size={18} color={ownAccent ? colors.onAccent : "#06070a"} strokeWidth={2} />
              </View>
              {ownAccent && <View style={styles.ring} />}
            </Press>
          </Card>

          <SectionHeader title="Form" />
          <Card>
            <Slider
              label="Ecken"
              value={shownCorners}
              min={CORNERS.min}
              max={CORNERS.max}
              step={CORNERS.step}
              text={(value) => (value < 80 ? "Kantig" : value < 100 ? "Sanft" : value < 120 ? "Rund" : "Sehr rund")}
              onChange={setCorners}
              onDone={(value) => {
                setCorners(null);
                keep({ ...choice, corners: value === same.design.corners ? null : value });
              }}
            />
          </Card>

          <SectionHeader title="Helligkeit" />
          <SegmentedControl label="Helligkeit" options={APPEARANCE} value={mode} onChange={(appearance) => void setSettings({ appearance })} />

          {(choice.accent !== null || choice.corners !== null) && (
            <View style={styles.reset}>
              <Button label={`Zurück zu ${choice.base === "pc" ? "„Wie am PC“" : `„${same.name}“`}`} icon="refresh" kind="ghost" size="sm" onPress={() => keep({ base: choice.base, accent: null, corners: null })} />
            </View>
          )}
        </View>
      </ScrollView>

      {mixing && (
        <AccentSheet
          visible
          start={choice.accent ?? design.accent}
          choice={choice}
          onClose={() => setMixing(false)}
          onPick={(accent) => {
            setMixing(false);
            haptic("success");
            keep({ ...choice, accent });
          }}
        />
      )}
    </Screen>
  );
}

function Swatch({ label, color, active, onPress, from }: { label: string; color: string; active: boolean; onPress: () => void; from?: boolean }) {
  const styles = useStyles();
  return (
    <Press role="radio" label={label} state={{ selected: active }} haptic="select" onPress={onPress} containerStyle={styles.fifth} style={styles.swatch}>
      <View style={[styles.dot, { backgroundColor: color }]}>{from && <Icon name="palette" size={17} color="#06070a" />}</View>
      {active && <View style={styles.ring} />}
    </Press>
  );
}

const useStyles = themed(({ colors }) => ({
  page: { gap: space.md },
  inset: { paddingHorizontal: space.page, gap: space.md },
  strip: { paddingHorizontal: space.page - 6, gap: space.sm },
  choice: { gap: space.sm, width: PREVIEW + 12 },
  choiceText: { paddingHorizontal: 6, gap: 1 },
  strong: { fontFamily: fonts.semibold },
  hint: { paddingHorizontal: space.xs },
  swatches: { flexDirection: "row", flexWrap: "wrap", rowGap: space.xs, paddingVertical: space.md, paddingHorizontal: space.md },
  // Ten of them: two even rows on any phone.
  fifth: { width: "20%", alignItems: "center" },
  swatch: { width: TOUCH + 4, height: TOUCH + 4, alignItems: "center", justifyContent: "center" },
  dot: { width: 36, height: 36, borderRadius: 18, borderWidth: 1, borderColor: colors.border, alignItems: "center", justifyContent: "center" },
  ring: { position: "absolute", width: 48, height: 48, borderRadius: 24, borderWidth: 2, borderColor: colors.text },
  own: { backgroundImage: "linear-gradient(135deg, #ffb27a 0%, #ff9bb3 35%, #a78bfa 65%, #7fd4ff 100%)" },
  reset: { marginTop: space.sm },
  mix: { flexDirection: "row", gap: space.lg, alignItems: "center" },
  mixText: { flex: 1 },
}));
