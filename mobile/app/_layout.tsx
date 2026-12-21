import "../src/polyfills";
import "../src/background";
import { Inter_200ExtraLight } from "@expo-google-fonts/inter/200ExtraLight";
import { Inter_300Light } from "@expo-google-fonts/inter/300Light";
import { Inter_400Regular } from "@expo-google-fonts/inter/400Regular";
import { Inter_500Medium } from "@expo-google-fonts/inter/500Medium";
import { Inter_600SemiBold } from "@expo-google-fonts/inter/600SemiBold";
import { useFonts } from "expo-font";
import { Stack } from "expo-router";
import { StatusBar } from "expo-status-bar";
import * as SystemUI from "expo-system-ui";
import { useEffect } from "react";
import { View } from "react-native";
import { GestureHandlerRootView } from "react-native-gesture-handler";
import { registerBackground } from "../src/background";
import { prepareNotifications } from "../src/notify";
import { useCompanion } from "../src/store";
import { useTheme } from "../src/theme";
import { DesignVeil, ToastHost } from "../src/ui";

export default function RootLayout() {
  const init = useCompanion((s) => s.init);
  const { colors } = useTheme();
  // Inter under the names the type scale uses (src/theme.ts). If loading fails the app
  // still works: Android then draws its own font.
  const [fontsLoaded, fontsFailed] = useFonts({ Inter_200ExtraLight, Inter_300Light, Inter_400Regular, Inter_500Medium, Inter_600SemiBold });

  useEffect(() => {
    void init();
    void prepareNotifications();
    void registerBackground().catch(() => {});
  }, [init]);

  // The window behind the app: what shows through while a screen slides in or the keyboard moves.
  useEffect(() => {
    void SystemUI.setBackgroundColorAsync(colors.background).catch(() => {});
  }, [colors.background]);

  const frame = { flex: 1, backgroundColor: colors.background };
  // A moment of plain background instead of text that jumps from one font to another.
  if (!fontsLoaded && !fontsFailed) return <View style={frame} />;

  return (
    <GestureHandlerRootView style={frame}>
      <StatusBar style={colors.scheme === "dark" ? "light" : "dark"} />
      <Stack screenOptions={{ headerShown: false, contentStyle: { backgroundColor: colors.background }, animation: "fade" }}>
        <Stack.Screen name="(tabs)" />
        <Stack.Screen name="pair" />
        <Stack.Screen name="settings" options={{ animation: "slide_from_right" }} />
        <Stack.Screen name="design" options={{ animation: "slide_from_right" }} />
        <Stack.Screen name="remote" options={{ animation: "slide_from_right" }} />
        <Stack.Screen name="capture" options={{ presentation: "modal", animation: "slide_from_bottom" }} />
        <Stack.Screen name="approval/[id]" options={{ presentation: "modal", animation: "slide_from_bottom" }} />
        <Stack.Screen name="shot" options={{ presentation: "fullScreenModal", animation: "fade", contentStyle: { backgroundColor: "#000000" } }} />
      </Stack>
      <DesignVeil />
      <ToastHost />
    </GestureHandlerRootView>
  );
}
