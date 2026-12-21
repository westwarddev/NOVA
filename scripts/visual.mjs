#!/usr/bin/env node
// Picture tests: takes screenshots of NOVA's pages in a headless browser and compares them
// with the pictures kept in tests/visual/baseline, so a redesign can't change a page unseen.
//
//   npm run test:visual            compare; exits 1 when a page looks different
//   npm run test:visual:update     keep what the pages look like now as the new baseline
//   node scripts/visual.mjs --only design     one page only
//   node scripts/visual.mjs --size 1024x680   another window size, to look at by hand:
//                                             the pictures go to tests/visual/current only
//
// Uses the Edge that ships with Windows (no download) and NOVA's browser preview, where
// native data shows its "desktop runtime required" state. Aufräumen would be an empty page
// that way, so it alone gets sample answers (SAMPLE_PC). The clock is frozen and motion is
// off, so two runs give the same pixels. What a run saw is in tests/visual/current.

import { spawn, spawnSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const args = process.argv.slice(2);
const update = args.includes("--update");
const only = args.includes("--only") ? args[args.indexOf("--only") + 1] : null;
const customSize = args.includes("--size")
  ? args[args.indexOf("--size") + 1]
  : null;

const APP_PORT = 1427;
const CDP_PORT = 9337;
const [width, height] = (customSize ?? "1280x800").split("x").map(Number);
if (!(width > 0 && height > 0))
  throw new Error("--size wants a width and a height, like 1024x680");
const SIZE = { width, height };
/** A pixel counts as different when a color channel is further apart than this (of 255). */
const CHANNEL_TOLERANCE = 24;
/** A page counts as changed when more than this share of its pixels is different. */
const ALLOWED_SHARE = 0.003;

const baselineDir = join(root, "tests", "visual", "baseline");
const currentDir = join(root, "tests", "visual", "current");

/** The looks to photograph, by the name their button carries on the Gestalten page. */
const LOOKS = [
  { id: "klassisch", label: "Klassisch" },
  { id: "nova2", label: "NOVA 2.0" },
];
/** The pages to photograph, by the sidebar button that opens them. */
const PAGES = ["home", "design", "routines", "settings", "cleanup"].filter(
  (page) => !only || page === only,
);
/** The pages that are photographed with sample answers, and what shows that they arrived. */
const WITH_SAMPLE_PC = {
  home: `document.querySelector('[aria-label="Systemübersicht"] [role="meter"]') && document.querySelector('[aria-label="Deine Routinen"]')`,
  cleanup: `document.querySelector('[aria-label="Überblick"]')`,
};

const EDGE = [
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
].find(existsSync);

/** Runs in the page before anything else: one fixed moment in time. */
const FREEZE = `(() => {
  const fixed = new Date(2026, 0, 15, 10, 30, 0).getTime();
  const Real = Date;
  class Frozen extends Real {
    constructor(...parts) { if (parts.length === 0) super(fixed); else super(...parts); }
    static now() { return fixed; }
  }
  globalThis.Date = Frozen;
  // Start shows the widget overview here: the Start designs are still being chosen.
  try { localStorage.setItem("nova.start.design", "overview"); } catch {}
})();`;

/**
 * Runs in the page: answers the way the desktop app would, with made-up numbers, so a page
 * that needs a PC behind it has something to show. Nothing here can reach a real PC: every
 * other command is refused, and clearing is not among the answers.
 */
const SAMPLE_PC = `(() => {
  const GB = 1024 ** 3;
  const MB = 1024 ** 2;
  const answers = {
    tidy_scan: {
      freeBytes: 212.4 * GB,
      groups: [
        { id: "temp", bytes: 3.1 * GB, items: 1284, readable: true },
        { id: "windows_temp", bytes: 0, items: 0, readable: false },
        { id: "crash_dumps", bytes: 0, items: 0, readable: true },
        { id: "recycle_bin", bytes: 1.9 * GB, items: 17, readable: true },
      ],
      installers: [
        { name: "DaVinci_Resolve_19.1_Windows.exe", bytes: 2.6 * GB, daysOld: 120 },
        { name: "blender-4.2.3-windows-x64.msi", bytes: 340 * MB, daysOld: 34 },
        { name: "rustup-init.exe", bytes: 9 * MB, daysOld: 3 },
      ],
      installerBytes: 2.95 * GB,
      largeOld: [
        { name: "aufnahme-2025-11-02.mkv", bytes: 4.2 * GB, daysOld: 400 },
        { name: "backup-fotos.zip", bytes: 812 * MB, daysOld: 143 },
      ],
      startup: [
        { name: "Discord", scope: "user", enabled: true, own: false },
        { name: "NOVA", scope: "user", enabled: true, own: true },
        { name: "OneDrive", scope: "user", enabled: false, own: false },
        { name: "SecurityHealth", scope: "machine", enabled: true, own: false },
        { name: "Spotify", scope: "user", enabled: false, own: false },
        { name: "Steam", scope: "user", enabled: true, own: false },
      ],
    },
    files_known_folders: [{ id: "downloads", name: "Downloads", path: "C:/Users/Beispiel/Downloads" }],
    tidy_places: {
      folders: [["desktop", "Desktop"], ["downloads", "Downloads"], ["documents", "Dokumente"], ["pictures", "Bilder"], ["videos", "Videos"], ["music", "Musik"]].map(([id, name]) => ({ id, name, own: false })),
      drives: [{ id: "drive-c", name: "Windows (C:)", totalBytes: 930 * GB, freeBytes: 574 * GB }],
    },
    tidy_duplicates_status: { phase: "done", paused: false, files: 48211, doneBytes: 0, totalBytes: 0, cloud: 0, places: ["pictures"], finishedAt: 1768465800000, groupCount: 4, extraCount: 5, extraBytes: 1.43 * GB, groups: [] },
    tidy_desktop_plan: { count: 2, targets: [{ library: "pictures", folder: "Bilder › Vom Desktop › 2026", items: [{ id: "1-0", name: "Skizze.png", kind: "image", bytes: 2 * MB, days: 34 }, { id: "1-1", name: "Berge.jpg", kind: "image", bytes: 2 * MB, days: 80 }] }], staying: [], rounds: [] },
    tidy_space_status: { phase: "done", paused: false, files: 512000, bytes: 356 * GB, root: "drive-c", rootName: "Windows (C:)", usedBytes: 356 * GB },
    tidy_regular_get: { enabled: true, weekday: 0, time: "18:00", temp: true, duplicates: true, desktop: true, leftovers: false, lastRun: null, running: false, report: null },
    autostart_get: true,
    // Start: the PC, routines and today's tasks (the picture's clock says 15 January 2026, 10:30).
    system_snapshot: { timestampMs: 1768469400000, cpuUsage: 28, cpuPerCore: [], cpuFrequencyMhz: 3600, memoryUsed: 17.2 * GB, memoryTotal: 32 * GB, swapUsed: 0, swapTotal: 0, uptimeSeconds: 15120, gpus: [], network: null },
    system_info: { osName: "Windows 11 Pro", osVersion: "26200", kernelVersion: null, hostName: "BEISPIEL-PC", arch: "x86_64", cpuBrand: "AMD Ryzen 7 7800X3D", physicalCores: 8, logicalCores: 16, totalMemory: 32 * GB, userName: null },
    storage_volumes: [{ name: "Windows", mountPoint: "C:/", fileSystem: "NTFS", totalBytes: 930 * GB, availableBytes: 574 * GB, kind: "ssd", removable: false }],
    automation_list: {
      routines: [
        { id: "morning", name: "Guten Morgen", steps: [{ tool: "open_app", input: { name: "Spotify" } }, { tool: "open_website", input: { url: "wetter.de" } }], prompt: null, time: "08:00", days: [1, 2, 3, 4, 5] },
        { id: "gaming", name: "Gaming-Modus", steps: [{ tool: "end_process", input: { name: "chrome" } }, { tool: "app_volume", input: { program: "discord", level: 30 } }, { tool: "start_game", input: { name: "Fortnite" } }], prompt: null, time: null, days: [] },
        { id: "evening", name: "Feierabend", steps: [{ tool: "media_control", input: { action: "pause" } }], prompt: null, time: "18:00", days: [] },
      ],
      watchers: [{ id: "w1", say: "Fortnite ist fertig", condition: { type: "gameReady", game: "Fortnite" }, repeat: false, routine: null }],
    },
    productivity_load: {
      projects: [],
      notes: [],
      tasks: [
        { id: "t1", title: "Release-Notizen schreiben", notes: "", projectId: null, priority: 2, dueDate: "2026-01-15", dueTime: "14:00", remind: false, completedAt: null, createdAt: 1, updatedAt: 1 },
        { id: "t2", title: "Paket abholen", notes: "", projectId: null, priority: 0, dueDate: "2026-01-15", dueTime: null, remind: false, completedAt: null, createdAt: 2, updatedAt: 2 },
        { id: "t3", title: "Rechnung bezahlen", notes: "", projectId: null, priority: 1, dueDate: "2026-01-14", dueTime: null, remind: false, completedAt: null, createdAt: 3, updatedAt: 3 },
      ],
    },
  };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => 0,
    unregisterCallback: () => {},
    convertFileSrc: (path) => path,
    invoke: async (command) => {
      if (command in answers) return answers[command];
      if (command.startsWith("plugin:")) return null;
      throw "not in the picture test: " + command;
    },
  };
  window.isTauri = true;
  // The page loaded NOVA's tasks before there was a PC to ask: once more, from the sample.
  void import("/src/features/productivity/store.ts").then((module) => module.useProductivity.getState().load());
  return true;
})()`;

/** Runs in the page: back to a plain browser. */
const NO_PC = `(() => { delete window.isTauri; delete window.__TAURI_INTERNALS__; return true; })()`;

/** Runs in the page: how many pixels of two PNGs differ. */
const COMPARE = async (first, second, tolerance) => {
  const load = (data) =>
    new Promise((done, fail) => {
      const image = new Image();
      image.onload = () => done(image);
      image.onerror = () => fail(new Error("not a picture"));
      image.src = "data:image/png;base64," + data;
    });
  const [a, b] = await Promise.all([load(first), load(second)]);
  if (a.width !== b.width || a.height !== b.height)
    return {
      sized: false,
      different: a.width * a.height,
      total: a.width * a.height,
    };
  const canvas = new OffscreenCanvas(a.width, a.height);
  const pen = canvas.getContext("2d", { willReadFrequently: true });
  pen.drawImage(a, 0, 0);
  const left = pen.getImageData(0, 0, a.width, a.height).data;
  pen.clearRect(0, 0, a.width, a.height);
  pen.drawImage(b, 0, 0);
  const right = pen.getImageData(0, 0, a.width, a.height).data;
  let different = 0;
  for (let i = 0; i < left.length; i += 4) {
    if (
      Math.abs(left[i] - right[i]) > tolerance ||
      Math.abs(left[i + 1] - right[i + 1]) > tolerance ||
      Math.abs(left[i + 2] - right[i + 2]) > tolerance
    )
      different++;
  }
  return { sized: true, different, total: left.length / 4 };
};

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

async function waitFor(url, what, seconds = 40) {
  for (let i = 0; i < seconds * 4; i++) {
    try {
      const response = await fetch(url);
      if (response.ok) return response;
    } catch {
      // Not up yet.
    }
    await sleep(250);
  }
  throw new Error(`${what} did not come up at ${url}`);
}

function endTree(child) {
  if (child?.pid)
    spawnSync("taskkill", ["/pid", String(child.pid), "/T", "/F"], {
      stdio: "ignore",
    });
}

async function connect() {
  const pages = await (await fetch(`http://127.0.0.1:${CDP_PORT}/json`)).json();
  const page = pages.find((target) => target.type === "page");
  if (!page) throw new Error("The browser has no page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((done, fail) => {
    socket.onopen = done;
    socket.onerror = fail;
  });
  let nextId = 1;
  const pending = new Map();
  /** What the page complained about, for when a run goes wrong. */
  const complaints = [];
  socket.onmessage = (message) => {
    const data = JSON.parse(message.data);
    if (data.id && pending.has(data.id)) {
      pending.get(data.id)(data);
      pending.delete(data.id);
    } else if (data.method === "Runtime.exceptionThrown") {
      complaints.push(data.params.exceptionDetails.exception?.description ?? data.params.exceptionDetails.text);
    } else if (data.method === "Runtime.consoleAPICalled" && data.params.type === "error") {
      complaints.push(data.params.args.map((arg) => arg.value ?? arg.description ?? "").join(" "));
    }
  };
  const send = (method, params = {}) =>
    new Promise((done) => {
      const id = nextId++;
      pending.set(id, done);
      socket.send(JSON.stringify({ id, method, params }));
    });
  /** Evaluates in the page, awaits promises, and throws what the page threw. */
  const run = async (expression) => {
    const answer = await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (answer.result?.exceptionDetails)
      throw new Error(
        answer.result.exceptionDetails.exception?.description ??
          answer.result.exceptionDetails.text,
      );
    return answer.result?.result?.value;
  };
  return { send, run, complaints, close: () => socket.close() };
}

/** Resolves in the page once the condition holds; fails after the given seconds. */
const until = (condition, seconds = 25) =>
  `new Promise((done, fail) => { const start = performance.now(); const look = () => { try { if (${condition}) return done(true); } catch {} if (performance.now() - start > ${seconds * 1000}) return fail(new Error(${JSON.stringify("timed out waiting for: " + condition)})); setTimeout(look, 100); }; look(); })`;

/** Clicks the first element the selector finds; says whether there was one. */
const click = (selector) =>
  `(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; el.click(); return true; })()`;

async function main() {
  if (!EDGE)
    throw new Error("Microsoft Edge was not found; it ships with Windows 11.");
  mkdirSync(baselineDir, { recursive: true });
  mkdirSync(currentDir, { recursive: true });
  const profile = mkdtempSync(join(tmpdir(), "nova-visual-"));
  let server;
  let browser;
  const results = [];
  try {
    // One command line: npx is a .cmd shim on Windows and needs the shell.
    server = spawn(`npx vite --port ${APP_PORT} --strictPort`, {
      cwd: root,
      shell: true,
      stdio: "ignore",
    });
    await waitFor(`http://localhost:${APP_PORT}/`, "NOVA's preview");
    browser = spawn(
      EDGE,
      [
        "--headless=new",
        `--remote-debugging-port=${CDP_PORT}`,
        `--user-data-dir=${profile}`,
        `--window-size=${SIZE.width},${SIZE.height}`,
        "--force-device-scale-factor=1",
        "--hide-scrollbars",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "about:blank",
      ],
      { stdio: "ignore" },
    );
    await waitFor(`http://127.0.0.1:${CDP_PORT}/json/version`, "The browser");
    const page = await connect();
    await page.send("Page.enable");
    await page.send("Runtime.enable");
    await page.send("Emulation.setDeviceMetricsOverride", {
      ...SIZE,
      deviceScaleFactor: 1,
      mobile: false,
    });
    // NOVA follows the system here: no motion, so nothing is caught halfway.
    await page.send("Emulation.setEmulatedMedia", {
      features: [{ name: "prefers-reduced-motion", value: "reduce" }],
    });
    await page.send("Page.addScriptToEvaluateOnNewDocument", {
      source: FREEZE,
    });
    await page.send("Page.navigate", { url: `http://localhost:${APP_PORT}/` });
    await page.run(until(`document.querySelector('[data-nav="home"]')`, 40));
    await page.run("document.fonts.ready.then(() => true)");
    // With a PC behind it NOVA greets a new user with its tour, a few seconds later. The
    // pictures are of someone who has had it, so no picture depends on when it would open.
    await page.run(
      `import("/src/stores/settings.ts").then((module) => { module.useSettings.setState({ tourSeen: true }); return true; })`,
    );

    const shoot = async () => {
      // Lazy pages and their data settle; then one more frame.
      await sleep(900);
      await page.run(
        "document.fonts.ready.then(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done(true)))))",
      );
      return (await page.send("Page.captureScreenshot", { format: "png" }))
        .result.data;
    };

    const open = async (name) => {
      if (!(await page.run(click(`[data-nav="${name}"]`))))
        throw new Error(`The sidebar has no "${name}"`);
      await page.run(
        until(
          `document.querySelector('[data-nav="${name}"]')?.getAttribute("aria-current") === "page" && (document.querySelector("main")?.innerText.trim().length ?? 0) > 30`,
        ),
      );
    };

    try {
      for (const look of LOOKS) {
        if (!(await page.run(click('[data-nav="design"]'))))
          throw new Error("The sidebar has no Gestalten");
        // The page is loaded on first use: wait for its looks instead of guessing a time.
        await page.run(
          until(
            `document.querySelector('button[aria-label^="Design ${look.label}"]')`,
          ),
        );
        if (
          !(await page.run(click(`button[aria-label^="Design ${look.label}"]`)))
        )
          throw new Error(`Gestalten has no look "${look.label}"`);
        await sleep(300);
        for (const name of PAGES) {
          const arrived = WITH_SAMPLE_PC[name];
          if (arrived) await page.run(SAMPLE_PC);
          await open(name);
          if (arrived) await page.run(until(arrived));
          const shot = await shoot();
          if (arrived) await page.run(NO_PC);
          const file = customSize
            ? `${look.id}-${name}-${customSize}.png`
            : `${look.id}-${name}.png`;
          writeFileSync(join(currentDir, file), Buffer.from(shot, "base64"));
          if (customSize) {
            // Only the baseline's size is compared; other sizes are for a look by hand.
            results.push({ file, state: "taken", share: 0 });
            continue;
          }
          const baseline = join(baselineDir, file);
          if (update || !existsSync(baseline)) {
            writeFileSync(baseline, Buffer.from(shot, "base64"));
            results.push({ file, state: update ? "updated" : "new", share: 0 });
            continue;
          }
          const before = readFileSync(baseline).toString("base64");
          const { sized, different, total } = await page.run(
            `(${COMPARE})(${JSON.stringify(before)}, ${JSON.stringify(shot)}, ${CHANNEL_TOLERANCE})`,
          );
          const share = different / total;
          results.push({
            file,
            state: !sized
              ? "other size"
              : share > ALLOWED_SHARE
                ? "CHANGED"
                : "same",
            share,
          });
        }
      }
    } catch (error) {
      // What the page showed when it went wrong, to see why: tests/visual/current/failure.png.
      const seen = await page.send("Page.captureScreenshot", { format: "png" });
      if (seen.result?.data)
        writeFileSync(
          join(currentDir, "failure.png"),
          Buffer.from(seen.result.data, "base64"),
        );
      for (const complaint of page.complaints.slice(-8)) console.error(`page: ${String(complaint).slice(0, 500)}`);
      const inside = await page.run(`(() => { const main = document.querySelector("main"); const first = main?.firstElementChild; return { route: document.querySelector("[data-nav][aria-current=page]")?.dataset.nav, children: main?.children.length, style: first?.getAttribute("style"), html: main?.innerHTML.slice(0, 300) }; })()`).catch(() => null);
      console.error(`main: ${JSON.stringify(inside)}`);
      throw error;
    }

    // The comparison must be able to see: two looks of the same page are not the same picture.
    if (LOOKS.length > 1 && PAGES.length > 0 && !customSize) {
      const [one, other] = LOOKS.map((look) =>
        readFileSync(join(currentDir, `${look.id}-${PAGES[0]}.png`)).toString(
          "base64",
        ),
      );
      const { different, total } = await page.run(
        `(${COMPARE})(${JSON.stringify(one)}, ${JSON.stringify(other)}, ${CHANNEL_TOLERANCE})`,
      );
      if (different / total <= ALLOWED_SHARE)
        throw new Error(
          "The comparison is blind: two different looks counted as the same picture.",
        );
    }
    await page.send("Browser.close").catch(() => {});
    page.close();
  } finally {
    endTree(browser);
    endTree(server);
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }

  for (const { file, state, share } of results)
    console.log(
      `${state.padEnd(10)} ${file}${state === "CHANGED" || state === "other size" ? `  (${(share * 100).toFixed(2)} % of the pixels differ)` : ""}`,
    );
  const changed = results.filter(
    (result) => result.state === "CHANGED" || result.state === "other size",
  );
  if (changed.length > 0) {
    console.error(
      `\n✖ ${changed.length} page(s) look different. Compare tests/visual/current with tests/visual/baseline; if the change is wanted: npm run test:visual:update\n`,
    );
    process.exit(1);
  }
  console.log(
    `\n✔ ${results.length} picture(s) ${customSize ? "taken, see tests/visual/current" : update ? "kept as the new baseline" : "match the baseline"}.\n`,
  );
}

main().catch((error) => {
  console.error(`\n✖ ${error.message}\n`);
  process.exit(1);
});
