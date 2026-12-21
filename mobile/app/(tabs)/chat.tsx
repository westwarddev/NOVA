import type { ChatEntry } from "@nova/companion-protocol/state";
import * as Clipboard from "expo-clipboard";
import { Image } from "expo-image";
import { memo, useCallback, useMemo, useRef, useState } from "react";
import { FlatList, KeyboardAvoidingView, Pressable, StyleSheet, TextInput, useWindowDimensions, View } from "react-native";
import { router } from "expo-router";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import { useDictation } from "../../src/dictation";
import { haptic } from "../../src/haptics";
import { appendDictation, displayName, screenshotsOf } from "../../src/logic";
import { powerIntent } from "../../src/remote-logic";
import { useCompanion } from "../../src/store";
import { space, TAB_BAR_ROOM, themed, TOUCH, useTheme } from "../../src/theme";
import { toast } from "../../src/toast";
import { ApprovalBanner, Button, Dot, Icon, linkText, OfflineBanner, Orb, Press, TabScene, Text, useKeyboardVisible, useLinkColor } from "../../src/ui";

const STATE_TEXT: Partial<Record<ChatEntry["state"], string>> = {
  sending: "Wartet auf deinen PC",
  queued: "Wartet, bis NOVA frei ist",
  scheduled: "Geplant",
  running: "NOVA arbeitet …",
  done: "Erledigt",
  failed: "Nicht erledigt",
  cancelled: "Abgebrochen",
  missed: "Verpasst, der PC war aus",
};

const WORKING: readonly ChatEntry["state"][] = ["running", "queued", "sending", "scheduled"];
const RETRYABLE: readonly ChatEntry["state"][] = ["failed", "cancelled", "missed"];
const SUGGESTIONS = ["Wie lange geht der Steam-Download noch?", "Wie geht es meinem PC?", "Starte Spotify", "Sag Bescheid, wenn der Download fertig ist"];
const NOW = { kind: "now" } as const;

async function copy(text: string) {
  if (!text) return;
  await Clipboard.setStringAsync(text);
  haptic("success");
  toast("Kopiert", { tone: "success", durationMs: 1800 });
}

interface RowProps {
  entry: ChatEntry;
  onRetry: (taskId: string) => void;
}

const NovaReply = memo(function NovaReply({ entry, onRetry }: RowProps) {
  const styles = useStyles();
  const { colors } = useTheme();
  const working = WORKING.includes(entry.state);
  const shots = screenshotsOf(entry);
  const status = entry.state === "running" ? (entry.activity ?? STATE_TEXT.running) : STATE_TEXT[entry.state];
  return (
    <View style={styles.novaRow}>
      <Orb size={28} active={entry.state === "running"} />
      {/* A plain pressable, not Press: a bubble that shrank under every scrolling finger would be restless. */}
      <Pressable accessibilityHint={entry.text ? "Gedrückt halten zum Kopieren" : undefined} onLongPress={entry.text ? () => void copy(entry.text) : undefined} style={styles.novaBubble}>
        {entry.steps.length > 0 && (
          <View style={styles.steps}>
            {entry.steps.map((step) => (
              <View key={step.toolId} style={styles.step}>
                <View style={[styles.stepIcon, { backgroundColor: step.ok === false ? colors.tints.red.bg : colors.surfaceStrong }]}>
                  <Icon name={step.ok === false ? "x" : "check"} size={11} strokeWidth={2.4} color={step.ok === undefined ? colors.subtle : step.ok ? colors.accentText : colors.danger} />
                </View>
                <Text variant="footnote" style={styles.stepText} numberOfLines={2}>
                  {step.title}
                  {step.tier === "approve" ? " · mit Freigabe" : ""}
                </Text>
              </View>
            ))}
          </View>
        )}
        {entry.text ? <Text>{entry.text}</Text> : null}
        {shots.map((shot, i) => (
          <Pressable
            key={i}
            accessibilityRole="imagebutton"
            accessibilityLabel={`Screenshot: ${displayName(i, shots.length)}`}
            accessibilityHint="Öffnet ihn groß zum Zoomen"
            onPress={() => router.push({ pathname: "/shot", params: { task: entry.taskId, index: String(i) } })}
            style={styles.shotButton}
          >
            {shots.length > 1 && <Text variant="caption">{displayName(i, shots.length)}</Text>}
            <Image source={{ uri: `data:${shot.mime};base64,${shot.data}` }} style={[styles.shot, { aspectRatio: shot.width / shot.height }]} contentFit="contain" transition={160} />
          </Pressable>
        ))}
        {entry.error ? (
          <Text variant="footnote" tone="danger">
            {entry.error}
          </Text>
        ) : null}
        {/* While NOVA writes, the status stays under the text so far; afterwards only if there is nothing else to show. */}
        {(working || (!entry.text && !entry.error)) && status ? <Text variant="footnote">{status}</Text> : null}
        {RETRYABLE.includes(entry.state) && <Button label="Noch einmal senden" icon="refresh" kind="secondary" size="sm" stretch={false} onPress={() => onRetry(entry.taskId)} />}
      </Pressable>
    </View>
  );
});

const UserBubble = memo(function UserBubble({ entry }: { entry: ChatEntry }) {
  const styles = useStyles();
  const { colors } = useTheme();
  return (
    <Pressable accessibilityHint="Gedrückt halten zum Kopieren" onLongPress={() => void copy(entry.text)} style={styles.userBubble}>
      <Text style={{ color: colors.onBubble }}>{entry.text}</Text>
    </Pressable>
  );
});

export default function ChatScreen() {
  const styles = useStyles();
  const { colors, type } = useTheme();
  const insets = useSafeAreaInsets();
  const keyboard = useKeyboardVisible();
  const tall = useWindowDimensions().height >= 740;
  const chat = useCompanion((s) => s.chat);
  const send = useCompanion((s) => s.send);
  const pcName = useCompanion((s) => s.status?.pcName ?? s.pc?.pcName ?? null);
  const busy = useCompanion((s) => Boolean(s.status?.busy));
  const link = useCompanion((s) => s.link);
  const linkColor = useLinkColor(link);
  const [text, setText] = useState("");
  const [screenshot, setScreenshot] = useState(false);
  const spoken = useRef(false);
  // What was typed before the microphone was tapped; dictation continues it.
  const typed = useRef("");
  const dictation = useDictation((heard, final) => {
    setText(appendDictation(typed.current, heard));
    if (final) spoken.current = true;
  });

  // Newest first for the inverted list, and only rebuilt when the chat really changed.
  const entries = useMemo(() => [...chat].reverse(), [chat]);

  const submit = (value = text) => {
    if (!value.trim()) return;
    // "Fahr meinen PC herunter" is not a task for NOVA (a PC that is off can't run it):
    // the remote screen does it, with its confirmation.
    const intent = powerIntent(value);
    if (intent) {
      haptic("tap");
      setText("");
      spoken.current = false;
      router.push({ pathname: "/remote", params: { action: intent, at: String(Date.now()) } });
      return;
    }
    send(value, { schedule: NOW, wantScreenshot: screenshot, voice: spoken.current });
    haptic("tap");
    setText("");
    spoken.current = false;
  };

  const retry = useCallback(
    (taskId: string) => {
      const asked = useCompanion.getState().chat.find((entry) => entry.taskId === taskId && entry.role === "user");
      if (asked) send(asked.text, { schedule: NOW, wantScreenshot: false, voice: false });
    },
    [send],
  );

  const renderItem = useCallback(({ item }: { item: ChatEntry }) => (item.role === "user" ? <UserBubble entry={item} /> : <NovaReply entry={item} onRetry={retry} />), [retry]);

  return (
    <TabScene>
      {/* "padding" adds only what the keyboard really covers, so it is right whether or not Android resizes the window itself. */}
      <KeyboardAvoidingView style={styles.fill} behavior="padding">
        <View style={[styles.topBar, { marginTop: insets.top + 10 }]}>
          <Orb size={42} active={link === "online" && busy} />
          <View style={styles.fill}>
            <Text variant="headline" accessibilityRole="header">
              NOVA
            </Text>
            <View style={styles.link}>
              <Dot color={linkColor} size={6} />
              <Text variant="footnote" numberOfLines={1} style={styles.fill}>
                {pcName ? `${pcName} · ${linkText(link)}` : linkText(link)}
              </Text>
            </View>
          </View>
        </View>
        <View style={styles.approval}>
          <ApprovalBanner />
        </View>
        <FlatList
          data={entries}
          inverted
          fadingEdgeLength={20}
          keyExtractor={(entry) => `${entry.taskId}:${entry.role}`}
          renderItem={renderItem}
          contentContainerStyle={styles.list}
          keyboardShouldPersistTaps="handled"
          keyboardDismissMode="interactive"
          initialNumToRender={12}
          windowSize={9}
          ListEmptyComponent={
            <View style={styles.empty}>
              <Orb size={tall ? 96 : 56} />
              <Text variant="display" center style={styles.emptyTitle}>
                Was soll NOVA tun?
              </Text>
              <Text variant="callout" center>
                Sie arbeitet auf deinem PC und antwortet hier.
              </Text>
              <View style={styles.suggestions}>
                {SUGGESTIONS.map((suggestion) => (
                  <Press key={suggestion} label={suggestion} onPress={() => submit(suggestion)} style={styles.suggestion}>
                    <Text variant="footnote" tone="text">
                      {suggestion}
                    </Text>
                  </Press>
                ))}
              </View>
            </View>
          }
        />
        <View style={[styles.composer, { marginBottom: keyboard ? space.sm : TAB_BAR_ROOM - 26 + insets.bottom }]}>
          {link !== "online" && !keyboard && <OfflineBanner />}
          {dictation.error && (
            <Text variant="footnote" tone="warning" style={styles.hint}>
              {dictation.error}
            </Text>
          )}
          <View style={styles.field}>
            <Press
              role="switch"
              state={{ checked: screenshot }}
              label="Screenshot mitschicken"
              haptic="select"
              onPress={() => setScreenshot((on) => !on)}
              style={[styles.inline, screenshot && { backgroundColor: colors.tints.accent.bg }]}
            >
              <Icon name="image" size={19} color={screenshot ? colors.tints.accent.fg : colors.subtle} />
            </Press>
            <TextInput
              style={[type.body, styles.input]}
              value={text}
              onChangeText={setText}
              placeholder={dictation.listening ? "Ich höre zu …" : "Auftrag an NOVA"}
              placeholderTextColor={colors.subtle}
              selectionColor={colors.accent}
              keyboardAppearance={colors.scheme}
              multiline
              maxLength={4000}
              accessibilityLabel="Auftrag an NOVA"
            />
            {text.trim() ? (
              <Press label="Senden" onPress={() => submit()} haptic={false} style={[styles.send, { backgroundColor: colors.primary }]}>
                <Icon name="send" size={19} color={colors.onPrimary} />
              </Press>
            ) : (
              <Press
                label={dictation.listening ? "Diktat beenden" : "Diktieren"}
                onPress={() => {
                  if (dictation.listening) return dictation.stop();
                  typed.current = text;
                  void dictation.start();
                }}
                style={[styles.send, { backgroundColor: dictation.listening ? colors.accent : colors.surfaceHigh }]}
              >
                <Icon name="mic" size={20} color={dictation.listening ? colors.onAccent : colors.text} />
              </Press>
            )}
          </View>
          {screenshot && (
            <Text variant="footnote" style={styles.hint}>
              NOVA schickt mit der Antwort einen Screenshot von jedem Bildschirm. Antippen zum Vergrößern.
            </Text>
          )}
        </View>
      </KeyboardAvoidingView>
    </TabScene>
  );
}

const useStyles = themed(({ colors, radius }) => ({
  fill: { flex: 1 },
  topBar: { flexDirection: "row", alignItems: "center", gap: space.md, marginHorizontal: space.lg, paddingLeft: 10, paddingRight: space.lg, paddingVertical: 9, borderRadius: radius.control === 999 ? 32 : radius.control, backgroundColor: colors.surface, backgroundImage: colors.sheen, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop },
  approval: { marginHorizontal: space.lg, marginTop: space.sm },
  link: { flexDirection: "row", alignItems: "center", gap: 6 },
  list: { padding: space.lg, gap: space.md, flexGrow: 1 },
  // The list is upside down; its empty state has to be turned back.
  empty: { flex: 1, alignItems: "center", justifyContent: "center", gap: space.md, padding: space.lg, transform: [{ scaleY: -1 }] },
  emptyTitle: { marginTop: space.md },
  suggestions: { flexDirection: "row", flexWrap: "wrap", justifyContent: "center", gap: space.sm, marginTop: space.sm + 2 },
  suggestion: { minHeight: TOUCH, justifyContent: "center", paddingHorizontal: 16, paddingVertical: space.sm, borderRadius: radius.control, backgroundColor: colors.surface, borderWidth: 1, borderColor: colors.border },
  userBubble: { alignSelf: "flex-end", maxWidth: "80%", borderRadius: radius.lg + 2, borderBottomRightRadius: 6, paddingHorizontal: space.lg, paddingVertical: space.md, overflow: "hidden", backgroundColor: colors.bubble },
  novaRow: { flexDirection: "row", gap: space.sm, alignItems: "flex-start", maxWidth: "94%" },
  novaBubble: { flexShrink: 1, gap: space.sm + 2, paddingHorizontal: space.lg, paddingVertical: 14, borderRadius: radius.lg + 2, borderTopLeftRadius: 6, backgroundColor: colors.surface, backgroundImage: colors.sheen, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop },
  steps: { gap: 6, paddingBottom: space.sm, borderBottomWidth: StyleSheet.hairlineWidth, borderBottomColor: colors.border },
  step: { flexDirection: "row", gap: space.sm, alignItems: "center" },
  stepIcon: { width: 18, height: 18, borderRadius: 9, alignItems: "center", justifyContent: "center" },
  stepText: { flex: 1 },
  shot: { width: "100%", borderRadius: radius.md, backgroundColor: "#000000" },
  shotButton: { gap: space.xs },
  composer: { paddingHorizontal: 14, paddingTop: space.sm, gap: 6 },
  hint: { paddingHorizontal: space.sm },
  field: { flexDirection: "row", alignItems: "flex-end", gap: 4, padding: 7, paddingLeft: 9, borderRadius: radius.control === 999 ? 32 : radius.control + 6, backgroundColor: colors.barSolid, borderWidth: 1, borderColor: colors.border, borderTopColor: colors.borderTop },
  inline: { width: TOUCH, height: TOUCH, borderRadius: radius.control, alignItems: "center", justifyContent: "center" },
  input: { flex: 1, color: colors.text, maxHeight: 130, minHeight: TOUCH, paddingVertical: 10, paddingHorizontal: 4 },
  send: { width: 48, height: 48, borderRadius: radius.control, alignItems: "center", justifyContent: "center" },
}));
