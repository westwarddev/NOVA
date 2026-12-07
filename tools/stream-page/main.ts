// NOVA Stream (1.14): the PC's screen in the phone's browser, with mouse and keyboard.
// NOVA serves this page itself (src-tauri/src/stream.rs); scripts/build-stream-page.mjs
// bundles it into one HTML file. The protocol:
//
//   page → PC  text   { v: 1, id, nonce }            id: the link's or this browser's
//   PC → page  text   { v: 1, nonce }                 or nothing (then it closes)
//   both ways  binary SecureChannel frames with keys from streamKeys(secret, nonces, id)
//   page → PC  { t: "hi" } first, then input: move, button, click, wheel, key, mod, text,
//              display, quality, ack, ping, bye
//   PC → page  enroll (a link's browser gets a secret of its own), ready, cursor, note,
//              ended, and pictures: 0x01 · u32 header length · header JSON · JPEG
//
// SECURITY: the secret comes from the link's fragment (never sent anywhere) or from this
// browser's storage, and never leaves this page; every frame is AES-GCM encrypted.

import { b64, randomBytes, SecureChannel, streamKeys, unb64, utf8 } from "../../packages/companion-protocol/src/crypto";

type Mode = "view" | "mouse" | "blender";
type MouseButton = "left" | "right" | "middle";
interface Creds {
  id: string;
  secret: string;
}
interface Point {
  x: number;
  y: number;
}
interface Header {
  s: number;
  w: number;
  h: number;
  d: number;
  x: number | null;
  y: number | null;
}
interface Action {
  label: string;
  run: () => void;
}

const STORE = "nova-stream";
const PREFS = "nova-stream-prefs";
const MAX_ZOOM = 8;

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const canvas = $<HTMLCanvasElement>("screen");
const ctx = canvas.getContext("2d")!;
const decoder = new TextDecoder();

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

// ---------------------------------------------------------------------------
// Preferences and access

interface Prefs {
  mode: Mode;
  quality: number;
  display: number;
  tipShown: boolean;
}

function loadPrefs(): Prefs {
  const fallback: Prefs = { mode: "mouse", quality: 1, display: 0, tipShown: false };
  try {
    return { ...fallback, ...(JSON.parse(localStorage.getItem(PREFS) ?? "{}") as Partial<Prefs>) };
  } catch {
    return fallback;
  }
}

const prefs = loadPrefs();
const savePrefs = () => localStorage.setItem(PREFS, JSON.stringify(prefs));

function linkCreds(): Creds | null {
  const match = /^#s=([A-Za-z0-9_-]{1,64})\.([A-Za-z0-9_-]{43})$/.exec(location.hash);
  return match ? { id: match[1]!, secret: match[2]! } : null;
}

function savedCreds(): Creds | null {
  try {
    const value = JSON.parse(localStorage.getItem(STORE) ?? "null") as Partial<Creds> | null;
    return value && typeof value.id === "string" && typeof value.secret === "string" ? { id: value.id, secret: value.secret } : null;
  } catch {
    return null;
  }
}

// ---------------------------------------------------------------------------
// Screens around the stream

function showPanel(title: string, text: string, action: Action | null) {
  $("panelTitle").textContent = title;
  $("panelText").textContent = text;
  const button = $<HTMLButtonElement>("panelButton");
  button.style.display = action ? "" : "none";
  button.textContent = action?.label ?? "";
  button.onclick = action ? () => action.run() : null;
  $("panel").classList.remove("gone");
}

const hidePanel = () => $("panel").classList.add("gone");

let toastTimer: number | undefined;
function toast(text: string) {
  const box = $("toast");
  box.textContent = text;
  box.style.display = "block";
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (box.style.display = "none"), 3500);
}

function setStatus(text: string, tone: "ok" | "bad" | "") {
  $("statusText").textContent = text;
  $("dot").className = tone;
}

// ---------------------------------------------------------------------------
// The connection

let ws: WebSocket | null = null;
let channel: SecureChannel | null = null;
let creds: Creds | null = null;
let usingLink = false;
let pageNonce: Uint8Array = new Uint8Array(16);
let welcomed = false;
let ready = false;
/** The user or the PC ended it: no reconnecting by itself. */
let ended = false;
let retry: number | undefined;
let pcName = "PC";
let displayCount = 1;

function send(message: object) {
  if (!ws || !channel || ws.readyState !== WebSocket.OPEN) return;
  ws.send(channel.frame(utf8(JSON.stringify(message))) as Uint8Array<ArrayBuffer>);
}

function connect() {
  clearTimeout(retry);
  const link = linkCreds();
  creds = link ?? savedCreds();
  usingLink = Boolean(link);
  if (!creds) {
    showPanel("Kein Zugang", "Öffne den Link aus der NOVA-App. Schreib dort zum Beispiel: „Starte den Stream“.", null);
    return;
  }
  welcomed = false;
  ready = false;
  channel = null;
  setStatus("Verbinde …", "");
  const socket = new WebSocket(`ws://${location.host}/stream`);
  socket.binaryType = "arraybuffer";
  ws = socket;
  socket.onopen = () => {
    pageNonce = randomBytes(16);
    socket.send(JSON.stringify({ v: 1, id: creds!.id, nonce: b64(pageNonce) }));
  };
  socket.onmessage = (event) => {
    if (ws !== socket) return;
    try {
      if (typeof event.data === "string") welcome(event.data);
      else if (channel) receive(channel.unframe(new Uint8Array(event.data as ArrayBuffer)));
    } catch {
      // A frame that doesn't decrypt in order ends the connection; it comes back by itself.
      socket.close();
    }
  };
  socket.onclose = (event) => {
    if (ws !== socket) return;
    ws = null;
    channel = null;
    releaseLatches(false);
    if (ended) return;
    if (!welcomed && event.code !== 1006) {
      // The PC answered and turned this browser away.
      if (usingLink) {
        history.replaceState(null, "", location.pathname);
        // An old link again, on a browser that already has its own access: use that.
        if (savedCreds()) {
          connect();
          return;
        }
        showPanel("Link abgelaufen", "Dieser Link ist abgelaufen oder wurde schon benutzt. Lass dir in der NOVA-App einen neuen geben: „Starte den Stream“.", null);
      } else {
        showPanel("Kein Zugang mehr", "Dein PC kennt diesen Browser nicht mehr. Lass dir in der NOVA-App einen neuen Link geben.", {
          label: "Zugang hier löschen",
          run: () => {
            localStorage.removeItem(STORE);
            location.reload();
          },
        });
      }
      return;
    }
    setStatus("PC nicht erreichbar …", "bad");
    if (!ready) showPanel("Verbinde …", "Dein PC antwortet gerade nicht. NOVA muss am PC laufen und dein Handy im selben WLAN sein.", null);
    retry = window.setTimeout(connect, 3000);
  };
}

function welcome(text: string) {
  const reply = JSON.parse(text) as { v?: number; nonce?: string };
  if (reply.v !== 1 || typeof reply.nonce !== "string" || channel || !creds) throw new Error("bad welcome");
  const keys = streamKeys(unb64(creds.secret), pageNonce, unb64(reply.nonce), creds.id);
  channel = new SecureChannel(keys.up, keys.down);
  welcomed = true;
  send({ t: "hi", w: screen.width, h: screen.height });
}

function receive(plain: Uint8Array) {
  if (plain[0] === 1) {
    void picture(plain);
    return;
  }
  const message = JSON.parse(decoder.decode(plain)) as Record<string, unknown>;
  switch (message.t) {
    case "enroll":
      localStorage.setItem(STORE, JSON.stringify({ id: message.id, secret: message.secret }));
      history.replaceState(null, "", location.pathname);
      if (!prefs.tipShown) $("tip").classList.add("open");
      break;
    case "ready": {
      ready = true;
      pcName = typeof message.pc === "string" ? message.pc : "PC";
      displayCount = Array.isArray(message.displays) ? Math.max(1, message.displays.length) : 1;
      if (prefs.display >= displayCount) prefs.display = 0;
      renderDisplays();
      send({ t: "quality", q: prefs.quality });
      send({ t: "display", i: prefs.display });
      hidePanel();
      setStatus(pcName, "ok");
      break;
    }
    case "cursor":
      cursor = typeof message.x === "number" && typeof message.y === "number" ? { x: message.x, y: message.y } : null;
      draw();
      break;
    case "note":
      if (typeof message.text === "string") toast(message.text);
      break;
    case "ended":
      ended = true;
      showPanel("Stream beendet", typeof message.why === "string" ? message.why : "Der Stream wurde beendet.", { label: "Neu verbinden", run: reconnect });
      break;
  }
}

function reconnect() {
  ended = false;
  connect();
}

// ---------------------------------------------------------------------------
// The picture

let image: ImageBitmap | null = null;
let imageSize: { w: number; h: number } | null = null;
let cursor: Point | null = null;
const view = { zoom: 1, x: 0, y: 0 };
let shown = 0;

async function picture(plain: Uint8Array) {
  const length = new DataView(plain.buffer, plain.byteOffset, plain.byteLength).getUint32(1);
  const header = JSON.parse(decoder.decode(plain.subarray(5, 5 + length))) as Header;
  try {
    const bitmap = await createImageBitmap(new Blob([plain.slice(5 + length)], { type: "image/jpeg" }));
    image?.close();
    image = bitmap;
    if (!imageSize || imageSize.w !== header.w || imageSize.h !== header.h) {
      imageSize = { w: header.w, h: header.h };
      clampView();
    }
    cursor = header.x === null || header.y === null ? null : { x: header.x, y: header.y };
    shown++;
    draw();
  } finally {
    // The PC sends the next picture only after this one.
    send({ t: "ack", s: header.s });
  }
}

/** Where the picture lies on the page (CSS pixels). */
function layout() {
  if (!imageSize) return null;
  const fit = Math.min(innerWidth / imageSize.w, innerHeight / imageSize.h);
  const w = imageSize.w * fit * view.zoom;
  const h = imageSize.h * fit * view.zoom;
  return { x: (innerWidth - w) / 2 + view.x, y: (innerHeight - h) / 2 + view.y, w, h };
}

function clampView() {
  if (!imageSize) return;
  const fit = Math.min(innerWidth / imageSize.w, innerHeight / imageSize.h);
  const maxX = Math.max(0, (imageSize.w * fit * view.zoom - innerWidth) / 2);
  const maxY = Math.max(0, (imageSize.h * fit * view.zoom - innerHeight) / 2);
  view.x = clamp(view.x, -maxX, maxX);
  view.y = clamp(view.y, -maxY, maxY);
}

/** Zooms the view to `zoom`, keeping the spot under (cx, cy) in place. */
function zoomAt(cx: number, cy: number, zoom: number) {
  const box = layout();
  if (!box) return;
  const before = view.zoom;
  const after = clamp(zoom, 1, MAX_ZOOM);
  const centerX = box.x + box.w / 2;
  const centerY = box.y + box.h / 2;
  view.zoom = after;
  view.x += cx - (cx - centerX) * (after / before) - centerX;
  view.y += cy - (cy - centerY) * (after / before) - centerY;
  clampView();
  draw();
}

let drawing = false;
function draw() {
  if (drawing) return;
  drawing = true;
  requestAnimationFrame(() => {
    drawing = false;
    const dpr = devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.fillStyle = "#000";
    ctx.fillRect(0, 0, innerWidth, innerHeight);
    const box = layout();
    if (!box || !image) return;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(image, box.x, box.y, box.w, box.h);
    if (cursor) drawCursor(box.x + cursor.x * box.w, box.y + cursor.y * box.h);
  });
}

function drawCursor(x: number, y: number) {
  ctx.save();
  ctx.translate(x, y);
  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.lineTo(0, 17);
  ctx.lineTo(4.5, 13);
  ctx.lineTo(8, 20);
  ctx.lineTo(10.5, 19);
  ctx.lineTo(7, 12);
  ctx.lineTo(12.5, 12);
  ctx.closePath();
  ctx.fillStyle = "#fff";
  ctx.strokeStyle = "#000";
  ctx.lineWidth = 1.5;
  ctx.fill();
  ctx.stroke();
  ctx.restore();
}

function resize() {
  const dpr = devicePixelRatio || 1;
  canvas.width = Math.round(innerWidth * dpr);
  canvas.height = Math.round(innerHeight * dpr);
  clampView();
  draw();
}

/** A spot on the page as a point on the PC's display (0..1), or null outside the picture. */
function onScreen(px: number, py: number, inside = true): Point | null {
  const box = layout();
  if (!box) return null;
  const x = (px - box.x) / box.w;
  const y = (py - box.y) / box.h;
  if (inside && (x < 0 || x > 1 || y < 0 || y > 1)) return null;
  return { x: clamp(x, 0, 1), y: clamp(y, 0, 1) };
}

// ---------------------------------------------------------------------------
// Input

let mode: Mode = prefs.mode;
const latched = new Set<string>();
let pendingMove: Point | null = null;

function flushMove() {
  if (!pendingMove) return;
  const point = onScreen(pendingMove.x, pendingMove.y, false);
  pendingMove = null;
  if (point) send({ t: "move", ...point });
}

function press(button: MouseButton, down: boolean, px: number, py: number) {
  flushMove();
  send({ t: "button", b: button, down, ...(onScreen(px, py, false) ?? {}) });
}

function click(button: MouseButton, px: number, py: number) {
  const point = onScreen(px, py);
  if (point) send({ t: "click", b: button, n: 1, ...point });
}

function wheel(notches: number, px: number, py: number) {
  send({ t: "wheel", n: notches, ...(onScreen(px, py, false) ?? {}) });
}

function setModifier(key: string, down: boolean) {
  send({ t: "mod", k: key, down });
}

/** Lets go of the latched modifier keys (when the page goes to the background, too). */
function releaseLatches(tell: boolean) {
  if (tell) for (const key of latched) setModifier(key, false);
  latched.clear();
  for (const button of document.querySelectorAll<HTMLButtonElement>("#latches button")) button.classList.remove("on");
}

type Gesture =
  | { kind: "idle" }
  | { kind: "one"; id: number; startX: number; startY: number; viewX: number; viewY: number; moved: boolean; long: boolean; timer: number | undefined; pressed: MouseButton | null }
  | { kind: "two"; d0: number; zoom0: number; lastC: Point; lastD: number; startC: Point; decided: "pinch" | "scroll" | "pan" | null; acc: number; shift: boolean };

const pointers = new Map<number, Point>();
let gesture: Gesture = { kind: "idle" };
let lastTap = { t: 0, x: 0, y: 0 };

const centroid = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);

function startOne(id: number, x: number, y: number) {
  const timer =
    mode === "view"
      ? undefined
      : window.setTimeout(() => {
          if (gesture.kind !== "one" || gesture.moved) return;
          gesture.long = true;
          navigator.vibrate?.(20);
          click("right", gesture.startX, gesture.startY);
        }, 550);
  gesture = { kind: "one", id, startX: x, startY: y, viewX: view.x, viewY: view.y, moved: false, long: false, timer, pressed: null };
}

function moveOne(g: Extract<Gesture, { kind: "one" }>, x: number, y: number) {
  const dx = x - g.startX;
  const dy = y - g.startY;
  if (!g.moved && Math.hypot(dx, dy) > 10) {
    g.moved = true;
    clearTimeout(g.timer);
    if (g.long) return;
    if (mode === "mouse" && onScreen(g.startX, g.startY)) {
      press("left", true, g.startX, g.startY);
      g.pressed = "left";
    } else if (mode === "blender" && onScreen(g.startX, g.startY)) {
      // Blender turns the view with the middle button (with Shift latched: moves it).
      press("middle", true, g.startX, g.startY);
      g.pressed = "middle";
    }
  }
  if (!g.moved || g.long) return;
  if (mode === "view" || !g.pressed) {
    view.x = g.viewX + dx;
    view.y = g.viewY + dy;
    clampView();
    draw();
  } else {
    pendingMove = { x, y };
  }
}

function endOne(g: Extract<Gesture, { kind: "one" }>, x: number, y: number) {
  clearTimeout(g.timer);
  if (g.pressed) {
    pendingMove = { x, y };
    press(g.pressed, false, x, y);
    return;
  }
  if (g.moved || g.long) return;
  const now = Date.now();
  const double = now - lastTap.t < 320 && Math.hypot(x - lastTap.x, y - lastTap.y) < 30;
  lastTap = double ? { t: 0, x: 0, y: 0 } : { t: now, x, y };
  if (mode === "view") {
    if (double) zoomAt(x, y, view.zoom > 1.05 ? 1 : 2.5);
  } else {
    // Two quick taps are two quick clicks: Windows makes a double-click of them.
    click("left", x, y);
  }
}

function startTwo() {
  if (gesture.kind === "one") {
    clearTimeout(gesture.timer);
    if (gesture.pressed) press(gesture.pressed, false, gesture.startX, gesture.startY);
  }
  const [a, b] = [...pointers.values()] as [Point, Point];
  const c = centroid(a, b);
  gesture = { kind: "two", d0: Math.max(1, distance(a, b)), zoom0: view.zoom, lastC: c, lastD: Math.max(1, distance(a, b)), startC: c, decided: null, acc: 0, shift: false };
}

function moveTwo(g: Extract<Gesture, { kind: "two" }>) {
  const [a, b] = [...pointers.values()] as [Point, Point];
  const c = centroid(a, b);
  const d = Math.max(1, distance(a, b));
  if (!g.decided) {
    if (Math.abs(d / g.d0 - 1) > 0.12) g.decided = "pinch";
    else if (Math.hypot(c.x - g.startC.x, c.y - g.startC.y) > 14) g.decided = mode === "mouse" ? "scroll" : mode === "blender" ? "pan" : "pinch";
    if (!g.decided) return;
    if (g.decided === "pan") {
      if (!latched.has("shift")) {
        setModifier("shift", true);
        g.shift = true;
      }
      press("middle", true, g.startC.x, g.startC.y);
    }
  }
  if (g.decided === "pinch") {
    if (mode === "blender") {
      // Blender zooms with the wheel: spreading the fingers zooms in.
      g.acc += Math.log(d / g.lastD);
      while (g.acc > 0.12) {
        wheel(1, c.x, c.y);
        g.acc -= 0.12;
      }
      while (g.acc < -0.12) {
        wheel(-1, c.x, c.y);
        g.acc += 0.12;
      }
    } else {
      zoomAt(c.x, c.y, (g.zoom0 * d) / g.d0);
      view.x += c.x - g.lastC.x;
      view.y += c.y - g.lastC.y;
      clampView();
      draw();
    }
  } else if (g.decided === "scroll") {
    // Fingers down: the page goes up, like on the phone.
    g.acc += c.y - g.lastC.y;
    while (g.acc >= 40) {
      wheel(1, g.startC.x, g.startC.y);
      g.acc -= 40;
    }
    while (g.acc <= -40) {
      wheel(-1, g.startC.x, g.startC.y);
      g.acc += 40;
    }
  } else {
    pendingMove = c;
  }
  g.lastC = c;
  g.lastD = d;
}

function endTwo(g: Extract<Gesture, { kind: "two" }>) {
  if (g.decided === "pan") {
    press("middle", false, g.lastC.x, g.lastC.y);
    if (g.shift) setModifier("shift", false);
  }
  gesture = { kind: "idle" };
}

canvas.addEventListener("pointerdown", (event) => {
  canvas.setPointerCapture(event.pointerId);
  pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  if (pointers.size === 1) startOne(event.pointerId, event.clientX, event.clientY);
  else if (pointers.size === 2) startTwo();
});

canvas.addEventListener("pointermove", (event) => {
  if (!pointers.has(event.pointerId)) return;
  pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
  if (gesture.kind === "one" && gesture.id === event.pointerId) moveOne(gesture, event.clientX, event.clientY);
  else if (gesture.kind === "two" && pointers.size === 2) moveTwo(gesture);
});

function lift(event: PointerEvent) {
  if (!pointers.delete(event.pointerId)) return;
  if (gesture.kind === "one" && gesture.id === event.pointerId) {
    endOne(gesture, event.clientX, event.clientY);
    gesture = { kind: "idle" };
  } else if (gesture.kind === "two") {
    endTwo(gesture);
  }
}

canvas.addEventListener("pointerup", lift);
canvas.addEventListener("pointercancel", lift);
canvas.addEventListener("contextmenu", (event) => event.preventDefault());

// A mouse (or a phone in desktop mode) scrolls the PC.
canvas.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    if (mode === "view") zoomAt(event.clientX, event.clientY, view.zoom * (event.deltaY < 0 ? 1.15 : 1 / 1.15));
    else wheel(event.deltaY < 0 ? 1 : -1, event.clientX, event.clientY);
  },
  { passive: false },
);

// ---------------------------------------------------------------------------
// The bar and the keys

function renderDisplays() {
  const box = $("displays");
  box.replaceChildren();
  if (displayCount < 2) return;
  for (let i = 0; i < displayCount; i++) {
    const button = document.createElement("button");
    button.textContent = i === 0 ? "Haupt" : `Bildschirm ${i + 1}`;
    button.classList.toggle("on", i === prefs.display);
    button.onclick = () => {
      prefs.display = i;
      savePrefs();
      send({ t: "display", i });
      renderDisplays();
    };
    box.append(button);
  }
}

function setMode(next: Mode) {
  mode = next;
  prefs.mode = next;
  savePrefs();
  document.body.classList.toggle("blender", next === "blender");
  for (const button of document.querySelectorAll<HTMLButtonElement>("#modes button")) button.classList.toggle("on", button.dataset.mode === next);
}

function setQuality(level: number) {
  prefs.quality = level;
  savePrefs();
  send({ t: "quality", q: level });
  for (const button of document.querySelectorAll<HTMLButtonElement>("#qualities button")) button.classList.toggle("on", Number(button.dataset.q) === level);
}

for (const button of document.querySelectorAll<HTMLButtonElement>("#modes button")) button.onclick = () => setMode(button.dataset.mode as Mode);
for (const button of document.querySelectorAll<HTMLButtonElement>("#qualities button")) button.onclick = () => setQuality(Number(button.dataset.q));
for (const button of document.querySelectorAll<HTMLButtonElement>("#latches button")) {
  button.onclick = () => {
    const key = button.dataset.mod!;
    const down = !latched.has(key);
    if (down) latched.add(key);
    else latched.delete(key);
    button.classList.toggle("on", down);
    setModifier(key, down);
  };
}
for (const button of document.querySelectorAll<HTMLButtonElement>("[data-key]")) button.onclick = () => send({ t: "key", k: button.dataset.key });

const text = $<HTMLInputElement>("text");
function sendText(enter: boolean) {
  if (text.value) send({ t: "text", s: text.value });
  if (enter) send({ t: "key", k: "enter" });
  text.value = "";
}
$("sendText").onclick = () => sendText(false);
text.addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    sendText(true);
  }
});

$("keyboard").onclick = () => {
  const open = $("keys").classList.toggle("open");
  $("keyboard").classList.toggle("on", open);
  if (open) text.focus();
};

$("full").onclick = () => {
  if (document.fullscreenElement) {
    void document.exitFullscreen();
    return;
  }
  void document.documentElement
    .requestFullscreen?.()
    .then(() => (screen.orientation as ScreenOrientation & { lock?: (o: string) => Promise<void> }).lock?.("landscape"))
    .catch(() => {});
};

$("hide").onclick = () => {
  $("bar").classList.add("hidden");
  $("show").style.display = "block";
};
$("show").onclick = () => {
  $("bar").classList.remove("hidden");
  $("show").style.display = "none";
};

$("stop").onclick = () => {
  ended = true;
  releaseLatches(true);
  send({ t: "bye" });
  ws?.close();
  showPanel("Stream beendet", "Du kannst jederzeit wieder verbinden, solange NOVA am PC läuft.", { label: "Neu verbinden", run: reconnect });
};

$("tipClose").onclick = () => {
  $("tip").classList.remove("open");
  prefs.tipShown = true;
  savePrefs();
};

// ---------------------------------------------------------------------------
// Start

document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    // Nothing stays held down while nobody looks.
    releaseLatches(true);
  } else if (!ws && !ended) {
    connect();
  }
});

addEventListener("resize", resize);
setInterval(flushMove, 33);
setInterval(() => send({ t: "ping" }), 5000);
setInterval(() => {
  // Without changes on the screen NOVA sends no new picture: then it just says "live".
  if (ready && ws) setStatus(shown ? `${pcName} · ${shown} Bilder/s` : `${pcName} · live`, "ok");
  shown = 0;
}, 1000);

setMode(mode);
setQuality(prefs.quality);
resize();
connect();
