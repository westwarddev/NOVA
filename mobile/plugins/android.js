// Android build settings the app needs, applied during `expo prebuild` (EAS runs it).
const fs = require("node:fs");
const path = require("node:path");
const { withAndroidManifest, withAndroidStyles, withDangerousMod, withGradleProperties } = require("expo/config-plugins");

// One CPU architecture: arm64 covers practically every phone from the last years
// and keeps the APK small enough for GitHub (all four made it 122 MB).
function withArm64Only(config) {
  return withGradleProperties(config, (mod) => {
    mod.modResults = mod.modResults.filter((item) => !(item.type === "property" && item.key === "reactNativeArchitectures"));
    mod.modResults.push({ type: "property", key: "reactNativeArchitectures", value: "arm64-v8a" });
    return mod;
  });
}

// The phone talks to the PC over ws:// inside the home network. Android blocks
// plain-text connections in release builds unless the app allows them. That is fine
// here: every message is end-to-end encrypted before it reaches the socket.
function withLocalNetwork(config) {
  return withAndroidManifest(config, (mod) => {
    const application = mod.modResults.manifest.application?.[0];
    if (application) application.$["android:usesCleartextTraffic"] = "true";
    return mod;
  });
}

// Release builds shrink the code with R8. Room creates its databases by reflection,
// so R8 dropped WorkManager's WorkDatabase_Impl constructor and the app crashed at
// start (expo-background-task uses WorkManager). Keep Room's generated databases.
const KEEP_ROOM = `
# NOVA Companion: Room databases are created by reflection (WorkManager, expo-background-task).
-keep class * extends androidx.room.RoomDatabase { <init>(...); }
-keep class androidx.work.impl.WorkDatabase_Impl { *; }
`;

function withRoomKept(config) {
  return withDangerousMod(config, [
    "android",
    async (mod) => {
      const file = path.join(mod.modRequest.platformProjectRoot, "app", "proguard-rules.pro");
      const current = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
      if (!current.includes("NOVA Companion: Room")) fs.writeFileSync(file, current + KEEP_ROOM);
      return mod;
    },
  ]);
}

// Expo's Android template starts with a placeholder picture (grey rings on white), and
// that is what the app showed for a moment at every start. NOVA starts dark: its N without
// a tile on the ground of NOVA 2.0 (src/design/palette.ts), so nothing flashes before the
// first screen. Android 12 and newer draw the picture themselves, 288 dp large, and show its
// middle circle of 192; the older ones get the same size from the layer list.
const GROUND = "#08090B";
const PICTURE = "drawable-xxxhdpi/nova_splash.png"; // 1152 pixels: 288 dp at this density
const START = {
  "values/nova_start.xml": `<?xml version="1.0" encoding="utf-8"?>
<resources>
  <color name="nova_ground">${GROUND}</color>
</resources>
`,
  "drawable/nova_start.xml": `<?xml version="1.0" encoding="utf-8"?>
<layer-list xmlns:android="http://schemas.android.com/apk/res/android">
  <item android:drawable="@color/nova_ground" />
  <item android:width="288dp" android:height="288dp" android:gravity="center" android:drawable="@drawable/nova_splash" />
</layer-list>
`,
  "values-v31/nova_start.xml": `<?xml version="1.0" encoding="utf-8"?>
<resources>
  <style name="Theme.App.SplashScreen" parent="AppTheme">
    <item name="android:windowBackground">@color/nova_ground</item>
    <item name="android:windowSplashScreenBackground">@color/nova_ground</item>
    <item name="android:windowSplashScreenAnimatedIcon">@drawable/nova_splash</item>
  </style>
</resources>
`,
};

function withDarkStart(config) {
  const files = withDangerousMod(config, [
    "android",
    async (mod) => {
      const res = path.join(mod.modRequest.platformProjectRoot, "app", "src", "main", "res");
      for (const [name, text] of Object.entries(START)) {
        const file = path.join(res, name);
        fs.mkdirSync(path.dirname(file), { recursive: true });
        fs.writeFileSync(file, text);
      }
      fs.mkdirSync(path.dirname(path.join(res, PICTURE)), { recursive: true });
      fs.copyFileSync(path.join(mod.modRequest.projectRoot, "assets", "splash-icon.png"), path.join(res, PICTURE));
      return mod;
    },
  ]);
  return withAndroidStyles(files, (mod) => {
    const splash = mod.modResults.resources.style?.find((style) => style.$.name === "Theme.App.SplashScreen");
    const background = splash?.item?.find((item) => item.$.name === "android:windowBackground");
    if (background) background._ = "@drawable/nova_start";
    return mod;
  });
}

module.exports = (config) => withArm64Only(withRoomKept(withLocalNetwork(withDarkStart(config))));
