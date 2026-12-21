// The page "Handy" (NOVA Companion). Everything goes through plugin_call with the "companion"
// permission; Rust checks that this plugin is signed by NOVA. Pairing itself is
// confirmed in NOVA's own window, never here. Text from phones (device names, tasks)
// only ever goes into textContent.

const root = document.documentElement;

// ---------------------------------------------------------------------------
// NOVA: calls, answers and the user's design
// ---------------------------------------------------------------------------

const pending = new Map();
let nextId = 1;

/** What NOVA's design sends, and the CSS variable each value fills. An older NOVA sends
 * only the accent; the rest keeps the values in companion.css. */
const VALUES = {
  accent: "--accent",
  accentText: "--accent-text",
  accentStrong: "--accent-strong",
  onAccent: "--on-accent",
  glow: "--glow",
  surface: "--surface",
  surfaceStrong: "--surface-strong",
  font: "--font",
};
const RADII = { radiusWidget: "--radius-widget", radiusControl: "--radius-control", radiusChip: "--radius-chip" };

function wear(theme) {
  for (const [key, name] of Object.entries(VALUES)) if (typeof theme[key] === "string") root.style.setProperty(name, theme[key]);
  for (const [key, name] of Object.entries(RADII)) if (Number.isFinite(theme[key])) root.style.setProperty(name, `${theme[key]}px`);
  root.dataset.motion = theme.reducedMotion ? "reduced" : "";
  root.dataset.dressed = "";
}

addEventListener("message", (event) => {
  if (event.source !== parent || event.data?.nova !== 1) return;
  const { id, result, error, event: name, data } = event.data;
  if (name === "ping") parent.postMessage({ nova: 1, pong: 1 }, "*");
  if (name === "theme") wear(data ?? {});
  if (pending.has(id)) {
    const { resolve, reject } = pending.get(id);
    pending.delete(id);
    error ? reject(new Error(error)) : resolve(result);
  }
});

function call(method, params = {}) {
  return new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    parent.postMessage({ nova: 1, id, method, params }, "*");
  });
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

const $ = (id) => document.getElementById(id);
const svgUrl = (svg) => `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
const reason = (error) => (error instanceof Error ? error.message : String(error));
const PAIRING_SECONDS = 120;

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** Writes a text only when it is a new one, so a screen reader doesn't read it every two seconds. */
function write(node, text) {
  if (node.textContent !== text) node.textContent = text;
}

function icon(name) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("class", "icon");
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `#i-${name}`);
  svg.append(use);
  return svg;
}

function button(text, className, key, onclick) {
  const node = el("button", className, text);
  node.type = "button";
  node.dataset.key = key;
  node.onclick = onclick;
  return node;
}

/**
 * Fills a list again only when what it shows has changed. The page asks for the status every
 * two seconds: rebuilt each time, a button would lose the keyboard's focus under the user.
 */
function paint(container, signature, build, fallback) {
  const state = JSON.stringify(signature);
  if (container.shown === state) return;
  container.shown = state;
  const key = container.contains(document.activeElement) ? document.activeElement.dataset.key : undefined;
  container.replaceChildren(...build());
  if (key) (container.querySelector(`[data-key="${CSS.escape(key)}"]`) ?? container.querySelector("button") ?? fallback)?.focus();
}

const count = (n, one, many) => `${n} ${n === 1 ? one : many}`;
const phones = (n) => count(n, "Handy", "Handys");

/** Calendar days between a date and today: 0 today, 1 yesterday, -1 tomorrow. */
function daysAgo(date) {
  const day = (d) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()) / 86_400_000;
  return day(new Date()) - day(date);
}

function ago(time) {
  const minutes = Math.round((Date.now() - time) / 60_000);
  if (minutes < 1) return "gerade eben";
  if (minutes < 60) return `vor ${count(minutes, "Minute", "Minuten")}`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `vor ${count(hours, "Stunde", "Stunden")}`;
  const days = daysAgo(new Date(time));
  return days <= 1 ? "gestern" : `vor ${days} Tagen`;
}

function moment(date) {
  const day = { 0: "heute", 1: "gestern", "-1": "morgen" }[daysAgo(date)] ?? date.toLocaleDateString("de-DE", { day: "numeric", month: "short" });
  return `${day}, ${date.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })}`;
}

// ---------------------------------------------------------------------------
// What the page knows
// ---------------------------------------------------------------------------

let status = null;
let candidates = null;
/** The code on the screen: until when it works, and how many phones there were. */
let pairing = null;
/** The phone that scanned the code and waits for the answer in NOVA's window. */
let waitingFor = null;
/** Polls in a row without that phone: one may fall between NOVA's yes and the new phone. */
let askGone = 0;
/** The user opened "Noch ein Handy koppeln". Without a phone the card is there anyway. */
let pairOpen = false;
let removing = null;
let network = null;
let checkingNetwork = false;
/** What went wrong with the user's last click. It stays a while: the next status would wipe it. */
let mishap = null;
let unreachable = null;

function showError(error) {
  mishap = { text: reason(error), until: Date.now() + 12_000 };
  renderNotice();
}

/** A click that worked takes the old complaint away. */
function settle(answer) {
  mishap = null;
  status = answer;
  render();
}

function renderNotice() {
  if (mishap && Date.now() > mishap.until) mishap = null;
  const text = mishap?.text ?? status?.error ?? unreachable;
  $("error").hidden = !text;
  write($("error"), text ?? "");
}

// ---------------------------------------------------------------------------
// The first look: is it on, is a phone there
// ---------------------------------------------------------------------------

/** A tone, one word and one sentence for how things stand. */
function standing() {
  const connected = status.devices.filter((d) => d.connected);
  if (!status.enabled) return ["off", "Aus", "Dein Handy erreicht diesen PC gerade nicht. Eingeschaltet hört NOVA nur in deinem Heimnetz zu. Windows fragt vielleicht einmal, ob NOVA ins Netzwerk darf."];
  if (!status.listening) return ["warn", "Gestört", "NOVA konnte die Verbindung nicht öffnen. Schalte sie oben einmal aus und wieder ein."];
  if (connected.length === 1) return ["ok", "Verbunden", `„${connected[0].name}“ ist gerade da.`];
  if (connected.length) return ["ok", "Verbunden", `${phones(connected.length)} sind gerade da.`];
  if (network?.verdict === "blocked") return ["warn", "Blockiert", "Windows lässt Handys gerade nicht durch. Das lässt sich gleich hier drunter beheben."];
  if (!status.devices.length) return ["ready", "Bereit", "Jetzt fehlt nur noch dein Handy. In drei Schritten ist es gekoppelt."];
  return ["ready", "Bereit", "Dein Handy verbindet sich von selbst, sobald du dort die App öffnest."];
}

function networkWord() {
  if (!network) return ["", checkingNetwork ? "Prüfe …" : "Noch nicht geprüft"];
  const words = { ready: ["ok", "Frei"], blocked: ["warn", "Blockiert"], unsure: ["ok", "Privat"], otherFirewall: ["warn", `${network.otherFirewall} entscheidet`] };
  return words[network.verdict] ?? ["", "Unbekannt"];
}

function fact(id, text, tone = "") {
  paint($(id), [text, tone], () => (tone ? [el("i", tone), text] : [text]));
}

function renderHero() {
  const [state, word, text] = standing();
  $("page").dataset.state = state;
  write($("hero-word"), word);
  write($("hero-text"), text);
  $("hero-action").hidden = status.enabled;

  const seen = status.devices.map((d) => d.lastSeen).filter((at) => at !== null);
  fact("fact-phones", status.devices.length ? phones(status.devices.length) : "Noch keins");
  if (status.devices.some((d) => d.connected)) fact("fact-seen", "Jetzt", "ok");
  else fact("fact-seen", seen.length ? ago(Math.max(...seen)) : "Noch nie");
  const [tone, said] = networkWord();
  fact("fact-network", said, tone);
  const games = status.allowlist.filter((a) => a.kind === "game").length;
  const apps = status.allowlist.length - games;
  fact("fact-allowed", [apps && count(apps, "App", "Apps"), games && count(games, "Spiel", "Spiele")].filter(Boolean).join(", ") || "Nichts");
}

// ---------------------------------------------------------------------------
// Network
// ---------------------------------------------------------------------------

function networkText() {
  if (!network) return [checkingNetwork ? "Prüfe …" : status.enabled ? "Noch nicht geprüft." : "Schalte die Verbindung ein, dann prüft NOVA dein Netzwerk.", ""];
  const texts = {
    ready: ["Handys kommen durch: NOVA ist in der Windows-Firewall erlaubt.", "ok"],
    blocked: [
      network.blocksEverything
        ? "Windows lässt in öffentlichen Netzen gar nichts herein. Schalte das in der Windows-Sicherheit ab, oder stell dein Netz auf „Privat“."
        : "Windows hält dieses Netz für „Öffentlich“, und seine Firewall sperrt Handys aus. Am LAN-Kabel ist das oft so. Erlaube NOVA, dann klappt es über Kabel, WLAN und USB.",
      "warn",
    ],
    unsure: ["Dein Netz ist privat, das passt meistens. Kommt dein Handy trotzdem nicht durch, erlaube NOVA einmal in der Firewall.", ""],
    otherFirewall: [
      `${network.otherFirewall} hat eine eigene Firewall und entscheidet, ob Handys durchkommen. Ihre Regeln kann NOVA nicht sehen. Stell dort dein Heimnetz auf „Privat“ (vertrauenswürdig), oder erlaube eingehende Verbindungen für NOVA (nova.exe). ${network.rulePresent ? "Windows selbst lässt NOVA schon durch." : "Erlaube NOVA hier auch in der Windows-Firewall."}`,
      "warn",
    ],
    unknown: ["Die Windows-Firewall hat nicht geantwortet.", ""],
  };
  return texts[network.verdict] ?? texts.unknown;
}

function renderNetwork() {
  if (!status) return;
  const [text, tone] = networkText();
  write($("net-verdict"), text);
  $("net-tile").className = tone ? `tile tile--${tone}` : "tile";
  $("net-actions").hidden = !network || network.verdict === "ready" || (network.verdict === "otherFirewall" && network.rulePresent) || !status.enabled;
  $("net-check").disabled = checkingNetwork || !status.enabled;
  write($("net-check"), checkingNetwork ? "Prüfe …" : "Netzwerk prüfen");
  // Phones that can't get in come first on the page. Once there the card stays: the answer
  // to a click on it must not jump away.
  if (network?.verdict === "blocked" && $("hero").nextElementSibling !== $("network")) $("hero").after($("network"));

  const addresses = status.listening ? status.addresses : [];
  paint($("address-list"), [addresses, status.port], () => addresses.map((address) => el("li", "chip chip--mono", `${address}:${status.port}`)));
  $("addresses").hidden = addresses.length === 0;
}

async function checkNetwork() {
  if (!status?.enabled || checkingNetwork) return;
  checkingNetwork = true;
  renderNetwork();
  try {
    network = await call("companion.network");
  } catch {
    network = { verdict: "unknown" };
  }
  checkingNetwork = false;
  renderHero();
  renderNetwork();
}

/** Says what the click did; the verdict above it alone may not change (e.g. Avast still decides). */
function showResult(text, ok = true) {
  const result = $("net-result");
  result.textContent = text;
  result.className = `small net-result net-result--${ok ? "ok" : "warn"}`;
  result.hidden = !text;
}

$("net-check").onclick = () => void checkNetwork();

$("net-allow").onclick = async () => {
  const allow = $("net-allow");
  try {
    allow.disabled = true;
    allow.textContent = "Warte auf Windows …";
    showResult("Windows fragt jetzt nach Administratorrechten. Siehst du kein Fenster, schau in der Taskleiste nach.", true);
    // NOVA waits for netsh and checks again, so this is the real state afterwards.
    network = await call("companion.allowFirewall");
    renderHero();
    renderNetwork();
    showResult(
      network.verdict === "otherFirewall"
        ? `Die Windows-Firewall lässt NOVA jetzt durch. ${network.otherFirewall} entscheidet trotzdem selbst: Kommt dein Handy nicht durch, erlaube NOVA auch dort.`
        : network.verdict === "ready"
          ? "Geschafft: Handys in deinem Heimnetz können sich verbinden."
          : network.blocksEverything
            ? "Die Regel steht, aber Windows lässt in öffentlichen Netzen gar nichts herein. Schalte das in der Windows-Sicherheit ab, oder stell dein Netz auf „Privat“."
            : "Die Regel steht.",
      network.verdict === "ready" || network.verdict === "otherFirewall" || !network.blocksEverything,
    );
  } catch (error) {
    showResult(reason(error), false);
  } finally {
    allow.disabled = false;
    allow.textContent = "NOVA in der Firewall erlauben";
  }
};

$("net-settings").onclick = () => void call("companion.networkSettings").catch(showError);

// ---------------------------------------------------------------------------
// The paired phones
// ---------------------------------------------------------------------------

function renderDevices() {
  $("phones").hidden = status.devices.length === 0;
  if (removing && !status.devices.some((d) => d.id === removing)) removing = null;
  // Words, not times: "vor 5 Minuten" changes once a minute, and so does the list.
  const shown = status.devices.map((d) => ({ ...d, lastSeen: undefined, seen: d.connected ? "Gerade verbunden" : d.lastSeen === null ? "Noch nie verbunden" : `Zuletzt da: ${ago(d.lastSeen)}` }));
  paint($("devices"), [shown, removing], () => shown.map(deviceCard), $("pair-open"));
}

function deviceCard({ id, name, platform, connected, seen, pairedAt }) {
  const asked = removing === id;
  const item = el("li", "card device");
  const tile = el("span", connected ? "tile tile--ok" : "tile");
  tile.append(icon("phone"));
  const text = el("div", "grow");
  text.append(el("h3", "", name));
  if (asked) {
    text.append(el("p", "warn small", "Danach musst du es neu koppeln. Wartende Aufträge fallen weg."));
  } else {
    text.append(el("p", connected ? "ok small" : "muted small", seen));
    text.append(el("p", "subtle small", `${platform === "ios" ? "iPhone" : "Android"} · gekoppelt am ${new Date(pairedAt).toLocaleDateString("de-DE", { day: "numeric", month: "long", year: "numeric" })}`));
  }
  const ask = (next) => {
    removing = next;
    renderDevices();
  };
  const actions = el("div", "device-actions");
  if (asked) {
    // "Abbrechen" takes the place and the focus of "Entfernen": a double click or a second Enter removes nothing.
    actions.append(button("Wirklich entfernen?", "danger", `really-${id}`, () => void revoke(id)), button("Abbrechen", "quiet", `remove-${id}`, () => ask(null)));
  } else {
    const remove = button("Entfernen", "quiet", `remove-${id}`, () => ask(id));
    remove.setAttribute("aria-label", `${name} entfernen`);
    actions.append(remove);
  }
  item.append(tile, text, actions);
  return item;
}

async function revoke(deviceId) {
  removing = null;
  try {
    settle(await call("companion.revoke", { deviceId }));
  } catch (error) {
    render();
    showError(error);
  }
}

// ---------------------------------------------------------------------------
// Pairing
// ---------------------------------------------------------------------------

const CODE_HINT = "Der Code gilt zwei Minuten und nur einmal.";
let pairedTimer = 0;

function renderPairing() {
  const first = status.devices.length === 0;
  const waiting = waitingFor !== null;
  $("pair-card").hidden = !(first || pairOpen || pairing || waiting);
  $("pair-close").hidden = first;
  $("pair-open").setAttribute("aria-expanded", String(!$("pair-card").hidden));
  write(
    $("link-text"),
    !status.enabled
      ? "Schalte zuerst oben die Verbindung ein."
      : status.listening
        ? "Das dauert eine Minute. Dein Handy muss im selben Heimnetz sein."
        : "Gerade nicht möglich: Die Verbindung ist gestört.",
  );
  $("pair").disabled = !(status.enabled && status.listening);
  $("pair-wait").hidden = !waiting;
  $("pairing").hidden = waiting || !pairing;
  $("pair-idle").hidden = waiting || pairing !== null;
  $("pair-cancel").hidden = !pairing && !waiting;
  $("pair-card").dataset.step = waiting ? "3" : pairing ? "2" : "";
  if (waiting) {
    write($("pair-wait-text"), `„${waitingFor}“ wartet auf dein Ja im Fenster von NOVA.`);
    write($("countdown"), "Dein Code wurde gescannt.");
  }
}

function stopPairing(hint = CODE_HINT) {
  pairing = null;
  waitingFor = null;
  askGone = 0;
  write($("countdown"), hint);
  if (status) renderPairing();
}

function tick() {
  if (!pairing || waitingFor !== null) return;
  const left = Math.max(0, Math.round((pairing.expiresAt - Date.now()) / 1000));
  if (left === 0) return stopPairing("Der Code ist abgelaufen. Lass dir einfach einen neuen zeigen.");
  write($("countdown"), `Gilt noch ${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")} Minuten.`);
  $("ring").style.strokeDashoffset = String(100 - (left / PAIRING_SECONDS) * 100);
}

/** What a new status says about pairing: a phone asks, was refused, or is there now. */
function followPairing(before) {
  if (status.pairRequest) {
    waitingFor = status.pairRequest.deviceName;
    askGone = 0;
  } else if (waitingFor !== null && ++askGone > 1) {
    stopPairing("Nicht gekoppelt. Für einen neuen Versuch brauchst du einen neuen Code.");
  }
  const fresh = before && status.devices.find((d) => !before.devices.some((old) => old.id === d.id));
  if (!fresh) return;
  pairOpen = false;
  stopPairing();
  $("paired").textContent = `„${fresh.name}“ ist gekoppelt. Wie es weitergeht, zeigt dir die App.`;
  $("paired").hidden = false;
  clearTimeout(pairedTimer);
  pairedTimer = setTimeout(() => ($("paired").hidden = true), 12_000);
}

$("pair").onclick = async () => {
  try {
    const code = await call("companion.pairStart");
    mishap = null;
    pairing = { expiresAt: code.expiresAt, devices: status?.devices.length ?? 0 };
    $("pair-qr").src = svgUrl(code.svg);
    render();
    tick();
    $("pair-cancel").focus();
  } catch (error) {
    showError(error);
  }
};

function cancelPairing() {
  stopPairing();
  void call("companion.pairCancel").catch(() => {});
}

$("pair-cancel").onclick = () => {
  cancelPairing();
  $("pair").focus();
};

$("pair-open").onclick = () => {
  pairOpen = true;
  renderPairing();
  $("pair-card").scrollIntoView({ block: "nearest" });
  $("pair").focus({ preventScroll: true });
};

$("pair-close").onclick = () => {
  if (pairing || waitingFor !== null) cancelPairing();
  pairOpen = false;
  renderPairing();
  $("pair-open").focus();
};

// ---------------------------------------------------------------------------
// What a phone may start right away
// ---------------------------------------------------------------------------

const MOST_SHOWN = 8;
let matches = [];
let active = -1;

const listed = (found) => status.allowlist.some((a) => a.kind === found.kind && a.id === found.id);

function renderAllowlist() {
  paint(
    $("allowlist"),
    status.allowlist,
    () =>
      status.allowlist.map((entry) => {
        const item = el("li", "chip chip--removable", entry.name);
        const x = button("", "x", `allow-${entry.kind}-${entry.id}`, () => void saveAllowlist(status.allowlist.filter((a) => !(a.kind === entry.kind && a.id === entry.id))));
        x.setAttribute("aria-label", `${entry.name} von der Liste nehmen`);
        x.append(icon("x"));
        item.append(x);
        return item;
      }),
    $("allow-input"),
  );
  $("allowlist").hidden = status.allowlist.length === 0;
  $("allow-input").disabled = !status.enabled;
  $("allow-input").placeholder = status.enabled ? "App oder Spiel hinzufügen" : "Erst die Verbindung einschalten";
}

function closePicker() {
  matches = [];
  active = -1;
  $("allow-list").hidden = true;
  $("allow-input").setAttribute("aria-expanded", "false");
  $("allow-input").removeAttribute("aria-activedescendant");
}

function say(text) {
  write($("allow-hint"), text);
  $("allow-hint").hidden = !text;
}

/** The apps and games that fit what was typed; names that begin with it come first. */
function openPicker() {
  if (!status) return;
  if (!candidates) {
    closePicker();
    return say("NOVA sucht deine Apps und Spiele noch zusammen.");
  }
  const typed = $("allow-input").value.trim().toLowerCase();
  const begins = (found) => Number(found.name.toLowerCase().startsWith(typed));
  matches = candidates
    .filter((found) => !listed(found) && found.name.toLowerCase().includes(typed))
    .sort((a, b) => begins(b) - begins(a))
    .slice(0, MOST_SHOWN);
  active = typed && matches.length ? 0 : -1;
  say(typed && !matches.length ? "Dazu findet NOVA keine App und kein Spiel auf diesem PC." : "");
  $("allow-list").replaceChildren(
    ...matches.map((found, index) => {
      const item = el("li", "", found.name);
      item.id = `allow-option-${index}`;
      item.setAttribute("role", "option");
      if (found.kind === "game") {
        item.setAttribute("aria-label", `${found.name}, Spiel`);
        item.append(el("span", "subtle small", "Spiel"));
      }
      // A press would take the focus from the field and close the list before the click arrives.
      item.onpointerdown = (event) => event.preventDefault();
      item.onclick = () => choose(found);
      return item;
    }),
  );
  $("allow-list").hidden = matches.length === 0;
  $("allow-input").setAttribute("aria-expanded", String(matches.length > 0));
  mark();
}

function mark() {
  [...$("allow-list").children].forEach((item, index) => item.setAttribute("aria-selected", String(index === active)));
  if (active >= 0) $("allow-input").setAttribute("aria-activedescendant", `allow-option-${active}`);
  else $("allow-input").removeAttribute("aria-activedescendant");
}

function choose(found) {
  $("allow-input").value = "";
  closePicker();
  say("");
  if (!status || listed(found)) return;
  void saveAllowlist([...status.allowlist, found]);
}

$("allow-input").oninput = openPicker;
$("allow-input").onclick = openPicker;
$("allow-input").onblur = () => {
  closePicker();
  say("");
};
$("allow-input").onkeydown = (event) => {
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    if (!matches.length) return openPicker();
    const step = event.key === "ArrowDown" ? 1 : active < 0 ? 0 : -1;
    active = (active + step + matches.length) % matches.length;
    mark();
  } else if (event.key === "Enter" && active >= 0) {
    event.preventDefault();
    choose(matches[active]);
  } else if (event.key === "Escape") {
    closePicker();
  }
};

async function saveAllowlist(allowlist) {
  try {
    settle(await call("companion.setAllowlist", { allowlist }));
  } catch (error) {
    showError(error);
  }
}

async function loadCandidates() {
  try {
    candidates = await call("companion.candidates");
  } catch {
    // The list is only a convenience.
    candidates ??= [];
  }
  if (document.activeElement === $("allow-input") && !$("allow-hint").hidden) openPicker();
}

// ---------------------------------------------------------------------------
// The whole page
// ---------------------------------------------------------------------------

function render() {
  if (!status) return;
  $("dead").hidden = true;
  $("page").hidden = false;
  $("page").removeAttribute("aria-busy");
  $("enabled").disabled = enabling;
  $("enabled").checked = status.enabled;
  $("keep").disabled = false;
  $("keep").checked = status.keepScreenshots;
  // Paired or declined: the code was used.
  if (pairing && pairing.devices !== status.devices.length) stopPairing();
  renderNotice();
  renderHero();
  renderNetwork();
  renderDevices();
  renderPairing();
  renderAllowlist();
}

async function refresh() {
  const before = status;
  try {
    status = await call("companion.status");
  } catch (error) {
    unreachable = reason(error);
    // Before the first answer there is nothing true to show; later the last state stays.
    if (status) return renderNotice();
    $("page").hidden = true;
    $("dead").hidden = false;
    write($("dead-text"), unreachable);
    return;
  }
  unreachable = null;
  followPairing(before);
  render();
  if (!before && status.enabled) {
    void loadCandidates();
    void checkNetwork();
  }
}

let enabling = false;

async function enable(enabled) {
  enabling = true;
  $("enabled").disabled = true;
  $("hero-action").disabled = true;
  try {
    const answer = await call("companion.configure", { enabled });
    enabling = false;
    if (!answer.enabled) {
      network = null;
      showResult("");
      stopPairing();
    }
    settle(answer);
    if (status.enabled) {
      void loadCandidates();
      void checkNetwork();
    }
  } catch (error) {
    enabling = false;
    render();
    showError(error);
  }
  $("hero-action").disabled = false;
}

$("enabled").onchange = (event) => void enable(event.target.checked);
$("hero-action").onclick = async () => {
  await enable(true);
  // The button is gone now: the keyboard goes on at the switch that says the same.
  if ($("hero-action").hidden) $("enabled").focus();
};
$("dead-retry").onclick = () => void refresh();

$("keep").onchange = async (event) => {
  try {
    settle(await call("companion.configure", { keepScreenshots: event.target.checked }));
  } catch (error) {
    render();
    showError(error);
  }
};

// ---------------------------------------------------------------------------
// Tasks from phones
// ---------------------------------------------------------------------------

/** Word and tone for a task's state; one this page doesn't know shows as it is. */
const STATES = {
  queued: ["Wartet", ""],
  scheduled: ["Geplant", ""],
  running: ["Läuft", "accent"],
  done: ["Erledigt", "ok"],
  failed: ["Nicht geklappt", "warn"],
  cancelled: ["Abgebrochen", ""],
  missed: ["Verpasst", "warn"],
};
const UNFINISHED = ["queued", "scheduled", "running"];

$("log-toggle").onclick = async () => {
  const log = $("log");
  log.hidden = !log.hidden;
  $("log-toggle").textContent = log.hidden ? "Anzeigen" : "Ausblenden";
  $("log-toggle").setAttribute("aria-expanded", String(!log.hidden));
  if (!log.hidden) await loadLog();
};

async function loadLog() {
  try {
    const entries = await call("companion.log");
    $("log-list").replaceChildren(...entries.map(logEntry));
    if (!entries.length) $("log-list").append(el("li", "empty", "Noch kein Auftrag. Frag NOVA in der App zum Beispiel: „Wie lange geht der Steam-Download noch?“"));
    $("log-clear").hidden = entries.every((entry) => UNFINISHED.includes(entry.state));
  } catch (error) {
    $("log-list").replaceChildren(el("li", "empty", "Die Liste ließ sich nicht laden."));
    $("log-clear").hidden = true;
    showError(error);
  }
}

function logEntry(entry) {
  const item = el("li", "entry");
  const text = el("div", "grow");
  text.append(el("p", "entry-text", entry.text));
  // "2026-12-17 07:30", the PC's own time.
  const planned = entry.state === "scheduled" && entry.runAt ? new Date(entry.runAt.replace(" ", "T")) : null;
  const facts = [entry.device, moment(new Date(entry.createdAt))];
  if (planned && !Number.isNaN(planned.getTime())) facts.push(`geplant für ${moment(planned)}`);
  text.append(el("p", "subtle small", facts.join(" · ")));
  if (entry.result) text.append(el("p", "muted small clamp", entry.result));
  const [word, tone] = STATES[entry.state] ?? [entry.state, ""];
  item.append(text, el("span", tone ? `badge badge--${tone}` : "badge", word));
  return item;
}

$("log-clear").onclick = async () => {
  await call("companion.clearLog").catch(showError);
  await loadLog();
  if ($("log-clear").hidden) $("log-toggle").focus();
};

// ---------------------------------------------------------------------------
// The app's download
// ---------------------------------------------------------------------------

async function loadApp() {
  try {
    const app = await call("companion.app");
    $("app-qr").src = svgUrl(app.svg);
    $("app-qr").hidden = false;
    $("app-url").textContent = app.url;
  } catch (error) {
    $("app-missing").hidden = false;
    $("app-url").textContent = reason(error);
  }
  try {
    const release = await call("companion.appRelease");
    if (release?.version) $("app-version").textContent = `Für Android, Version ${release.version}. Danach hält sich die App selbst aktuell.`;
  } catch {
    // Older NOVA without the method, or no manifest yet: no version shown.
  }
}

parent.postMessage({ nova: 1, ready: true }, "*");
void refresh();
void loadApp();
setInterval(() => {
  if (document.visibilityState === "visible") void refresh();
}, 2000);
setInterval(tick, 1000);
// The firewall and the network kind change rarely: a calmer pace than the status.
setInterval(() => {
  if (document.visibilityState === "visible" && network?.verdict !== "ready") void checkNetwork();
}, 30_000);
// NOVA's design comes with the first answer. Should it not come, the page shows anyway.
setTimeout(() => (root.dataset.dressed = ""), 400);
