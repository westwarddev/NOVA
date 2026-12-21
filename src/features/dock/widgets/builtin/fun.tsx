import { useQuery } from "@tanstack/react-query";
import { Check, Cherry, Coffee, Cookie, Flame, Gamepad2, Heart, Lock, type LucideIcon, Moon, Palette, Sun, X, Zap } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, type Ref, useEffect, useId, useRef, useState } from "react";
import { create } from "zustand";
import type { MediaState } from "@/features/media/api";
import type { SystemSnapshot } from "@/features/system/api";
import { callNative } from "@/lib/native";
import { useDockApps } from "../context";
import { CardHead, TileBox } from "../kit";
import { alertWidget, todayKey, useNow, useWidgetData, useWidgetDataRead } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import { categoryOf } from "./daily";
import "./fun.css";

// ===========================================================================
// Funke: a little glowing companion that lives in the dock. It notices what the PC does (music,
// a busy CPU, a game, a new app), needs a bit of care (snacks, play, sleep), grows with it
// (levels, looks to unlock) and never dies: gently sad at worst. Its needs are worked out from
// timestamps, nothing ticks for them; everything it does on screen is CSS (fun.css).
// ===========================================================================

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** What it keeps: its needs as they were at `at` (from there they change by themselves). */
export interface SparkData {
  /** Freude, 0–100. */
  joy: number;
  /** When its needs were last set (0: not cared for yet – they wait until then). */
  at: number;
  pets: number;
  /** Its last snack. */
  fed: number;
  /** Satt, 0–100. */
  food?: number;
  /** Energie, 0–100. */
  energy?: number;
  xp?: number;
  /** Its first day with you. */
  born?: number;
  /** Napping until then. */
  nap?: number;
  /** When its last nap began (a nap counts for its level only once in a while). */
  napAt?: number;
  /** The last pet that counted fully (they are sweetest with a little time between). */
  petAt?: number;
  snacks?: number;
  games?: number;
  /** Most sparks caught in one game. */
  best?: number;
  /** The day it last greeted you. */
  greeted?: string;
  /** When it last suggested a break. */
  breakAt?: number;
  /** Songs it danced to today (each cheers it up, a few a day). */
  songs?: { day: string; count: number };
}

export interface SparkConfig {
  name: string;
  /** A colour of SPARK_COLORS, an accessory of SPARK_WEAR (by id). */
  color: string;
  wear: string;
  /** It may send a notification (a break after long hours at the PC). */
  notify: boolean;
  /** Soft little sounds when petted, fed or a spark is caught (off until switched on). */
  sound: boolean;
  /** In its season it wears something festive by itself – when it wears nothing else. */
  seasonal: boolean;
}

const SPARK_DEFAULTS: SparkConfig = { name: "Funke", color: "glut", wear: "none", notify: false, sound: false, seasonal: true };
const SPARK_START: SparkData = { joy: 75, at: 0, pets: 0, fed: 0, food: 80, energy: 90, xp: 0 };
const NAME_MAX = 16;

/** A busy CPU makes it sweat from this load (%), and it cools down again below the second. */
export const HOT_FROM = 85;
const HOT_UNTIL = 75;
/** How often it looks at the CPU and at what plays; how long a new app keeps it curious, a pet
 * makes it cheer, a snack keeps it munching, a greeting or a stretch lasts. */
const CPU_EVERY = 10_000;
const MEDIA_EVERY = 4_000;
const CURIOUS_MS = 6_000;
const CHEER_MS = 2_200;
const MUNCH_MS = 2_400;
const MOMENT_MS = 8_000;
/** A line on the tile stays this long; now and then (every so many minutes) it says one by itself. */
const SAY_MS = 9_000;
const CHATTER_EVERY = 23;
/** Petted at night (or in a nap) it stays awake a little while. */
const AWAKE_MS = 20_000;
/** The mini-game. */
const GAME_MS = 15_000;

// ---------------------------------------------------------------------------
// Its needs: worked out from when they were last set, hour by hour (day, night, a nap)
// ---------------------------------------------------------------------------

/** Joy fades one point every six minutes awake; asleep it keeps it. */
const JOY_FADE = 6 * MINUTE;
/** Per hour: hunger awake and asleep; energy spent awake, won back at night and (faster) in a nap. */
const FOOD_AWAKE = 4;
const FOOD_ASLEEP = 1.5;
const ENERGY_AWAKE = 5;
const ENERGY_NIGHT = 14;
const ENERGY_NAP = 40;
/** From here it is full (no snack fits) and wide awake (no nap needed). */
export const FULL_AT = 92;
const AWAKE_AT = 95;

export interface SparkNeeds {
  food: number;
  energy: number;
  joy: number;
  napping: boolean;
}

const clamp100 = (value: number) => Math.max(0, Math.min(100, Number.isFinite(value) ? value : 0));
const numberOr = (value: unknown, fallback: number) => (typeof value === "number" && Number.isFinite(value) ? value : fallback);
const tenth = (value: number) => Math.round(clamp100(value) * 10) / 10;

/** Night: it sleeps by itself from 23 to 7 o'clock. */
export const isNight = (hour: number) => hour >= 23 || hour < 7;

/** How long it was awake, asleep at night and napping between `from` and `to` (ms each). */
function spentBetween(from: number, to: number, napUntil: number) {
  const spent = { awake: 0, night: 0, nap: 0 };
  // Two weeks are plenty: by then everything has long reached its end.
  let t = Math.max(from, to - 14 * DAY);
  while (t < to) {
    const at = new Date(t);
    let end = new Date(at.getFullYear(), at.getMonth(), at.getDate(), at.getHours() + 1).getTime();
    if (!(end > t)) end = t + HOUR;
    end = Math.min(end, to);
    if (t < napUntil && napUntil < end) end = napUntil;
    const span = end - t;
    if (t < napUntil) spent.nap += span;
    else if (isNight(at.getHours())) spent.night += span;
    else spent.awake += span;
    t = end;
  }
  return spent;
}

/** Its needs now: Satt, Energie and Freude (0–100) and whether it naps. */
export function needsNow(data: SparkData, now: number): SparkNeeds {
  const nap = numberOr(data.nap, 0);
  const food = numberOr(data.food, 80);
  const energy = numberOr(data.energy, 80);
  const joy = numberOr(data.joy, 70);
  const napping = nap > now;
  if (!data.at || now <= data.at) return { food: clamp100(food), energy: clamp100(energy), joy: clamp100(joy), napping };
  const spent = spentBetween(data.at, now, nap);
  const hours = (ms: number) => ms / HOUR;
  return {
    food: clamp100(food - hours(spent.awake) * FOOD_AWAKE - hours(spent.night + spent.nap) * FOOD_ASLEEP),
    energy: clamp100(energy - hours(spent.awake) * ENERGY_AWAKE + hours(spent.night) * ENERGY_NIGHT + hours(spent.nap) * ENERGY_NAP),
    joy: clamp100(joy - Math.floor(spent.awake / JOY_FADE)),
    napping,
  };
}

/** Its joy now (one point less every six minutes awake since it was last cared for). */
export function joyNow(data: SparkData, now: number): number {
  return needsNow(data, now).joy;
}

// ---------------------------------------------------------------------------
// Growing up: levels from care, looks that open with them
// ---------------------------------------------------------------------------

/** Its level from what it experienced: 20 XP to level 2, then 15 more for each next one. */
export function sparkLevel(xp: number): { level: number; into: number; need: number } {
  let rest = Math.max(0, Math.floor(numberOr(xp, 0)));
  let level = 1;
  let need = 20;
  while (rest >= need && level < 99) {
    rest -= need;
    level++;
    need = 20 + 15 * (level - 1);
  }
  return { level, into: rest, need };
}

interface Unlockable {
  id: string;
  name: string;
  level: number;
}
export const SPARK_COLORS: readonly (Unlockable & { color: string })[] = [
  { id: "glut", name: "Glut", color: "#ff9a3d", level: 1 },
  { id: "nova", name: "NOVA-Farbe", color: "var(--dock-accent)", level: 1 },
  { id: "minze", name: "Minze", color: "#3fe0b5", level: 3 },
  { id: "flieder", name: "Flieder", color: "#b69cff", level: 5 },
  { id: "rose", name: "Rose", color: "#ff7aa8", level: 7 },
  { id: "gold", name: "Gold", color: "#ffcf4d", level: 9 },
];
export const SPARK_WEAR: readonly Unlockable[] = [
  { id: "none", name: "Ohne", level: 1 },
  { id: "scarf", name: "Schal", level: 2 },
  { id: "beanie", name: "Mütze", level: 4 },
  { id: "phones", name: "Kopfhörer", level: 6 },
  { id: "bow", name: "Schleife", level: 8 },
  { id: "crown", name: "Krönchen", level: 10 },
];
const UNLOCKABLES: readonly Unlockable[] = [...SPARK_COLORS, ...SPARK_WEAR];

/** What opens at exactly this level (its names). */
export function unlocksAt(level: number): string[] {
  return UNLOCKABLES.filter((item) => item.level === level).map((item) => item.name);
}

/** The next thing that opens after this level, if there is one. */
export function nextUnlock(level: number): Unlockable | null {
  return UNLOCKABLES.filter((item) => item.level > level).sort((a, b) => a.level - b.level)[0] ?? null;
}

/** Its settings, cleaned: a name of at most 16 letters, a colour and an accessory it knows. */
export function sparkConfig(raw: Partial<SparkConfig> | Record<string, unknown>): SparkConfig {
  const value = raw as Partial<Record<keyof SparkConfig, unknown>>;
  const name = typeof value.name === "string" ? value.name.trim().slice(0, NAME_MAX) : "";
  return {
    name: name || SPARK_DEFAULTS.name,
    color: typeof value.color === "string" && SPARK_COLORS.some((c) => c.id === value.color) ? value.color : SPARK_DEFAULTS.color,
    wear: typeof value.wear === "string" && SPARK_WEAR.some((w) => w.id === value.wear) ? value.wear : SPARK_DEFAULTS.wear,
    notify: value.notify === true,
    sound: value.sound === true,
    seasonal: value.seasonal !== false,
  };
}

// ---------------------------------------------------------------------------
// Its seasons: something festive it wears by itself (when it wears nothing else)
// ---------------------------------------------------------------------------

export type SparkSeason = "santa" | "party" | "flower" | "pumpkin" | "shades";

/** What it wears in each season, by name. */
export const SPARK_SEASON_WEAR: Record<SparkSeason, string> = {
  santa: "Nikolausmütze",
  party: "Partyhütchen",
  flower: "Frühlingsblume",
  pumpkin: "Kürbishut",
  shades: "Sonnenbrille",
};

/** Easter Sunday of a year (the Gregorian computus, after Meeus). */
export function easterSunday(year: number): Date {
  const a = year % 19;
  const b = Math.floor(year / 100);
  const c = year % 100;
  const d = Math.floor(b / 4);
  const e = b % 4;
  const f = Math.floor((b + 8) / 25);
  const g = Math.floor((b - f + 1) / 3);
  const h = (19 * a + b - d - g + 15) % 30;
  const i = Math.floor(c / 4);
  const k = c % 4;
  const l = (32 + 2 * e + 2 * i - h - k) % 7;
  const m = Math.floor((a + 11 * h + 22 * l) / 451);
  const n = h + l - 7 * m + 114;
  return new Date(year, Math.floor(n / 31) - 1, (n % 31) + 1);
}

/**
 * Its season on a day: a red cap in December, a party hat around New Year (28 December to
 * 2 January), a flower in the Easter weeks (Palm Sunday to the Sunday after Easter), a pumpkin in
 * Halloween's week (25 to 31 October) and sunglasses in summer (June to August); else nothing.
 */
export function sparkSeason(at: Date): SparkSeason | null {
  const year = at.getFullYear();
  const month = at.getMonth();
  const date = at.getDate();
  if ((month === 11 && date >= 28) || (month === 0 && date <= 2)) return "party";
  if (month === 11) return "santa";
  if (month === 9 && date >= 25) return "pumpkin";
  if (month >= 5 && month <= 7) return "shades";
  const easter = easterSunday(year);
  const day = new Date(year, month, date).getTime();
  const from = new Date(year, easter.getMonth(), easter.getDate() - 7).getTime();
  const to = new Date(year, easter.getMonth(), easter.getDate() + 7).getTime();
  return day >= from && day <= to ? "flower" : null;
}

/** How it looks at its level: what was chosen, as far as it is open already – and, with a day
 * (`at`), wearing nothing, its season's accessory (unless that is switched off). */
export function sparkLook(config: SparkConfig, level: number, at?: Date): { color: string; wear: string } {
  const color = SPARK_COLORS.find((c) => c.id === config.color && c.level <= level) ?? SPARK_COLORS[0]!;
  const wear = SPARK_WEAR.find((w) => w.id === config.wear && w.level <= level) ?? SPARK_WEAR[0]!;
  const season = at && config.seasonal && wear.id === "none" ? sparkSeason(at) : null;
  return { color: color.color, wear: season ?? wear.id };
}

// ---------------------------------------------------------------------------
// Its little sounds: a few soft notes made right here (no files), only when switched on and never
// in a picture
// ---------------------------------------------------------------------------

export type SparkSound = "pet" | "feed" | "catch";

export interface SparkTone {
  /** Hz, gliding to `to`; starts `at` ms in, lasts `ms`, as loud as `gain` at most. */
  f: number;
  to?: number;
  at?: number;
  ms: number;
  gain: number;
  type?: OscillatorType;
}

/** Catches climb a little scale (semitones over C6), one note further with each spark of a round. */
const CATCH_STEPS = [0, 2, 4, 7, 9, 12, 14, 16];

/** Its notes: a warm purr rising into a chirp (a pet), two soft nibbles (a snack), a tiny glassy
 * "tink" (a spark caught; `step`: how many it caught before in this round). */
export function sparkTones(kind: SparkSound, step = 0): SparkTone[] {
  switch (kind) {
    case "pet":
      return [
        { f: 523.25, to: 659.25, ms: 170, gain: 0.05, type: "triangle" },
        { f: 783.99, to: 880, at: 110, ms: 240, gain: 0.03 },
      ];
    case "feed":
      return [
        { f: 392, to: 330, ms: 85, gain: 0.04, type: "triangle" },
        { f: 440, to: 370, at: 120, ms: 95, gain: 0.035, type: "triangle" },
      ];
    case "catch": {
      const index = Math.max(0, Math.floor(numberOr(step, 0))) % CATCH_STEPS.length;
      return [{ f: Math.round(1046.5 * 2 ** (CATCH_STEPS[index]! / 12) * 100) / 100, ms: 150, gain: 0.022 }];
    }
  }
}

let sparkAudio: AudioContext | null = null;
let sparkHush: ReturnType<typeof setTimeout> | undefined;

/** Plays one of its sounds – only when `on` (switched on, and not a picture). A moment later its
 * audio rests again (suspended), so the dock keeps no sound device busy all day. */
export function sparkSound(kind: SparkSound, on: boolean, step = 0): void {
  if (!on || typeof window === "undefined") return;
  try {
    const Context = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Context) return;
    sparkAudio ??= new Context();
    const audio = sparkAudio;
    // A page that wasn't clicked yet (or rested) starts its sound suspended.
    void audio.resume?.().catch(() => {});
    const start = audio.currentTime + 0.01;
    for (const note of sparkTones(kind, step)) {
      const at = start + (note.at ?? 0) / 1000;
      const length = note.ms / 1000;
      const tone = audio.createOscillator();
      const gain = audio.createGain();
      tone.type = note.type ?? "sine";
      tone.frequency.setValueAtTime(note.f, at);
      if (note.to) tone.frequency.exponentialRampToValueAtTime(note.to, at + length);
      gain.gain.setValueAtTime(0.0001, at);
      gain.gain.exponentialRampToValueAtTime(note.gain, at + Math.min(0.015, length / 3));
      gain.gain.exponentialRampToValueAtTime(0.0001, at + length);
      tone.connect(gain).connect(audio.destination);
      tone.start(at);
      tone.stop(at + length + 0.03);
    }
    clearTimeout(sparkHush);
    sparkHush = setTimeout(() => void audio.suspend?.().catch(() => {}), 3_000);
  } catch {
    // No sound where there is none: it cheers all the same.
  }
}

// ---------------------------------------------------------------------------
// Caring for it (each returns what it keeps afterwards; the needs from now on)
// ---------------------------------------------------------------------------

interface NeedsChange {
  food?: number;
  energy?: number;
  joy?: number;
  xp?: number;
}

/** Its needs now, changed, and set from now on. */
export function caredFor(data: SparkData, now: number, change: NeedsChange, patch: Partial<SparkData> = {}): SparkData {
  const needs = needsNow(data, now);
  return {
    ...data,
    ...patch,
    food: tenth(needs.food + (change.food ?? 0)),
    energy: tenth(needs.energy + (change.energy ?? 0)),
    joy: tenth(needs.joy + (change.joy ?? 0)),
    xp: Math.max(0, numberOr(data.xp, 0) + (change.xp ?? 0)),
    at: now,
    born: data.born || now,
  };
}

/** A pet: a lot of joy after a little while, a bit while petted on and on. */
export const PET_AGAIN = 90_000;
export function petSpark(data: SparkData, now: number): SparkData {
  const fresh = now - numberOr(data.petAt, 0) >= PET_AGAIN;
  return caredFor(data, now, { joy: fresh ? 8 : 3, xp: fresh ? 1 : 0 }, { pets: numberOr(data.pets, 0) + 1, ...(fresh ? { petAt: now } : {}) });
}

export interface Snack {
  id: string;
  name: string;
  icon: LucideIcon;
  food: number;
  joy: number;
  energy: number;
  /** What the button says it does. */
  hint: string;
}
export const SPARK_SNACKS: readonly Snack[] = [
  { id: "keks", name: "Sternkeks", icon: Cookie, food: 30, joy: 3, energy: 0, hint: "macht satt" },
  { id: "beere", name: "Glühbeere", icon: Cherry, food: 16, joy: 9, energy: 0, hint: "macht froh" },
  { id: "kakao", name: "Kakao", icon: Coffee, food: 10, joy: 4, energy: 14, hint: "gibt Energie" },
];

export function feedSpark(data: SparkData, now: number, snack: Snack): SparkData {
  const hungry = needsNow(data, now).food < 80;
  return caredFor(data, now, { food: snack.food, joy: snack.joy, energy: snack.energy, xp: hungry ? 3 : 1 }, { fed: now, snacks: numberOr(data.snacks, 0) + 1 });
}

/** After a round of the mini-game: joy by how many sparks it caught, a little tired and hungry. */
export function playedSpark(data: SparkData, now: number, score: number): SparkData {
  const caught = Math.max(0, Math.floor(score));
  return caredFor(data, now, { joy: Math.min(30, 8 + caught * 2), energy: -6, food: -3, xp: Math.min(10, 2 + Math.ceil(caught / 2)) }, { best: Math.max(numberOr(data.best, 0), caught), games: numberOr(data.games, 0) + 1 });
}

/** A nap: as long as it takes to be fresh again (20–90 minutes). Tired, it counts for its level –
 * once in a while, so that sleeping and waking it again and again earns nothing. */
export const NAP_AGAIN = 2 * HOUR;
export function napSpark(data: SparkData, now: number): SparkData {
  const energy = needsNow(data, now).energy;
  const minutes = Math.round(Math.min(90, Math.max(20, ((100 - energy) / ENERGY_NAP) * 60)));
  const counts = energy < 60 && now - numberOr(data.napAt, 0) >= NAP_AGAIN;
  return caredFor(data, now, { xp: counts ? 2 : 0 }, { nap: now + minutes * MINUTE, napAt: now });
}

export function wakeSpark(data: SparkData, now: number): SparkData {
  return caredFor(data, now, {}, { nap: 0 });
}

/** The first time it sees you on a day. */
export function greetSpark(data: SparkData, now: number, day: string): SparkData {
  return caredFor(data, now, { joy: 10, xp: 3 }, { greeted: day });
}

/** A song it danced to: a bit happier – a few songs a day (null: enough for today). */
export const SONGS_A_DAY = 8;
export function songSpark(data: SparkData, now: number, day: string): SparkData | null {
  const count = data.songs?.day === day ? numberOr(data.songs.count, 0) : 0;
  if (count >= SONGS_A_DAY) return null;
  return caredFor(data, now, { joy: 4, xp: 1 }, { songs: { day, count: count + 1 } });
}

/** Without a pause this long at the PC it suggests one – once each time. */
export const BREAK_AFTER = 2 * HOUR;
export function breakDue(since: number | null | undefined, breakAt: number | undefined, now: number): boolean {
  return typeof since === "number" && now - since >= BREAK_AFTER && numberOr(breakAt, 0) < since;
}

/** Someone at the PC (the dock asks once a minute): since when without a pause. */
export interface Stretch {
  present: boolean | null;
  since: number | null;
}
export function nextStretch(was: Stretch, present: boolean, now: number): Stretch {
  if (!present) return was.present === false ? was : { present: false, since: null };
  return was.present && was.since !== null ? was : { present: true, since: was.since ?? now };
}

// ---------------------------------------------------------------------------
// Moods
// ---------------------------------------------------------------------------

export type SparkMood = "sleeping" | "sleepy" | "tired" | "hungry" | "happy" | "content" | "bored" | "dancing" | "hot" | "gaming" | "curious" | "cheer" | "munch" | "greet" | "break";

/** How it feels by itself: asleep at night (23–7 o'clock), else after its joy. */
export function moodOf(joy: number, hour: number): "sleeping" | "happy" | "content" | "bored" {
  if (isNight(hour)) return "sleeping";
  if (joy >= 70) return "happy";
  if (joy >= 35) return "content";
  return "bored";
}

/** What it notices: music playing, a hot CPU, a newly opened app (its name), a game in front, a
 * pet or a snack just now, a greeting or a stretch it is doing. */
export interface SparkSenses {
  music: boolean;
  hot: boolean;
  curious: string | null;
  cheer: boolean;
  /** Petted awake at night (or in a nap). */
  awake?: boolean;
  munch?: boolean;
  game?: string | null;
  greet?: boolean;
  rest?: boolean;
  /** The song playing (each one gets its own dance). */
  song?: string | null;
  /** Someone at the PC (null: not asked yet), since when without a pause. */
  present?: boolean | null;
  since?: number | null;
}

const QUIET: SparkSenses = { music: false, hot: false, curious: null, cheer: false };

/**
 * How it feels now. A pet makes it cheer and a snack munch (even at night); asleep (at night or in
 * a nap) it notices nothing else. Awake, a greeting or a stretch come first, then the PC: curious
 * about a new app, sweating with a busy CPU, cheering at a game, dancing to music. Then its needs
 * (hungry, tired), sleepy from half past ten, and otherwise it feels after its joy.
 */
export function sparkMood(joy: number, at: Date, senses: SparkSenses = QUIET, needs?: Pick<SparkNeeds, "food" | "energy" | "napping">): SparkMood {
  if (senses.cheer) return "cheer";
  if (senses.munch) return "munch";
  const night = isNight(at.getHours());
  if ((night || needs?.napping) && !senses.awake) return "sleeping";
  if (senses.greet) return "greet";
  if (senses.rest) return "break";
  if (senses.curious) return "curious";
  if (senses.hot) return "hot";
  if (senses.game) return "gaming";
  if (senses.music) return "dancing";
  if (needs && needs.food < 20) return "hungry";
  if (needs && needs.energy < 15) return "tired";
  if (night) return joy >= 70 ? "happy" : "content";
  if (at.getHours() * 60 + at.getMinutes() >= 22 * 60 + 30) return "sleepy";
  return moodOf(joy, at.getHours());
}

/** The busy CPU with a little slack: hot from 85 %, cool again under 75 %. */
export function nextHot(was: boolean, cpu: number | null): boolean {
  if (cpu === null || !Number.isFinite(cpu)) return false;
  return was ? cpu >= HOT_UNTIL : cpu > HOT_FROM;
}

const MOOD_TEXT: Record<SparkMood, string> = {
  sleeping: "Schläft tief und fest",
  sleepy: "Gähnt – bald ist Schlafenszeit",
  tired: "Ist müde – ein Nickerchen täte gut",
  hungry: "Hat ein bisschen Hunger",
  happy: "Strahlt vor Freude",
  content: "Ist zufrieden",
  bored: "Langweilt sich ein bisschen",
  dancing: "Tanzt zu deiner Musik",
  hot: "Schwitzt mit deinem PC um die Wette",
  gaming: "Fiebert bei deinem Spiel mit",
  curious: "Schaut neugierig, was du da öffnest",
  cheer: "Jubelt – das tat gut!",
  munch: "Mampft genüsslich",
  greet: "Freut sich, dich zu sehen",
  break: "Findet, du hast eine Pause verdient",
};
/** The tile's short word. */
const MOOD_SHORT: Record<SparkMood, string> = {
  sleeping: "schläft",
  sleepy: "gähnt",
  tired: "ist müde",
  hungry: "hat Hunger",
  happy: "strahlt",
  content: "ist zufrieden",
  bored: "langweilt sich",
  dancing: "tanzt",
  hot: "schwitzt",
  gaming: "fiebert mit",
  curious: "staunt",
  cheer: "jubelt",
  munch: "mampft",
  greet: "winkt",
  break: "streckt sich",
};

function moodText(mood: SparkMood, senses: SparkSenses, napping: boolean, game: boolean): string {
  if (mood === "curious" && senses.curious) return `Schaut neugierig zu ${senses.curious}`;
  if (mood === "sleeping" && napping) return "Macht ein Nickerchen";
  if (mood === "gaming" && game) return "Fängt mit dir Funken";
  return MOOD_TEXT[mood];
}

// ---------------------------------------------------------------------------
// What it says: many short lines, never the same twice in a row
// ---------------------------------------------------------------------------

const LINES: Record<string, readonly string[]> = {
  hello: ["Hi!", "Huhu!", "Na, du?", "Hallo, {user}!", "Schön, dass du da bist!", "Psst … klick mich!", "Ich hab dich gesehen!", "Da bist du ja!"],
  "greet-morning": ["Guten Morgen, {user}!", "Guten Morgen!", "Morgen! Gut geschlafen?", "Da bist du ja! ☀️", "Ein neuer Tag – los geht's!"],
  "greet-day": ["Hallo, {user}!", "Da bist du ja!", "Schön, dich zu sehen!", "Hey! Ich hab auf dich gewartet."],
  "greet-evening": ["Guten Abend, {user}!", "N'Abend! Wie war dein Tag?", "Schön, dass du noch vorbeischaust!"],
  happy: ["Heute ist ein guter Tag!", "Ich leuchte extra hell.", "Hab dich gern!", "Alles funkelt heute.", "Wir sind ein gutes Team.", "Du machst das super!", "Mir geht's prima!"],
  content: ["Ich bin da, falls was ist.", "Schön ruhig hier.", "Ich zähl deine Icons.", "Hmm, hmm, hmm …", "Was machst du gerade?", "Ich wohn gern hier.", "Ich pass auf dein Dock auf."],
  bored: ["Spielst du mit mir?", "Mir ist ein bisschen langweilig.", "Streichelst du mich mal?", "Ich vermiss dich ein bisschen.", "Hast du kurz Zeit für mich?"],
  hungry: ["Hab ein bisschen Hunger …", "Ist noch ein Keks da?", "Mein Bauch grummelt.", "Ein Snack wär schön.", "Riecht's hier nach Kakao?"],
  tired: ["Bin ganz schön müde …", "Ein Nickerchen wär toll.", "Meine Funken sind ganz matt.", "*gähn*"],
  sleepy: ["*gähn* Schon spät …", "Bald ist Schlafenszeit.", "Gehst du auch bald ins Bett?", "Mir fallen die Augen zu …"],
  sleeping: ["Zzz …", "*schnarch*", "Zzz … Kekse … zzz", "Mmh … fünf Minuten noch …"],
  dancing: ["Oh, Musik! 🎶", "Das ist mein Lied!", "Ich kann nicht stillsitzen!", "Mach lauter! 🎵", "Guter Beat!", "Tanz mit!"],
  hot: ["Puh, ganz schön heiß hier!", "Dein PC schwitzt. Ich auch.", "Fächer an!", "Der Prozessor glüht!", "Ich bräuchte ein Eis."],
  gaming: ["Zocken! Ich feuer dich an!", "Du schaffst das!", "Los, los, los!", "Ich drück dir die Daumen!", "Gleich hast du's!", "{app}? Viel Glück!"],
  curious: ["Oh, {app}!", "Was machst du mit {app}?", "{app}? Spannend!", "Ui, was ist das?"],
  cheer: ["Hihi, das kitzelt!", "Noch mal!", "Das tat gut!", "Du bist lieb!"],
  munch: ["Mmh, lecker!", "Mampf, mampf …", "Danke! Das war gut.", "Lecker! Mehr davon!"],
  break: ["Zeit für eine Pause? ☕", "Kurz strecken? Ich pass auf.", "Trink mal einen Schluck! 💧", "Deine Augen brauchen Pause.", "Komm, kurz ans Fenster!"],
  feierabend: ["Feierabend? Hast du dir verdient!", "Genug geschafft für heute!", "Ab in den Feierabend!"],
  weekend: ["Wochenende! 🎉", "Heute machen wir's gemütlich.", "Kein Stress heute."],
  morning: ["Kaffee schon gehabt?", "Der Morgen funkelt!"],
  evening: ["Gemütlicher Abend heute?", "Der Tag war lang, oder?"],
  advent: ["Bald ist Weihnachten! 🎄", "Riecht's hier nach Plätzchen?", "Ich hab schon ein Geschenk für dich.", "Schnee wär schön, oder?"],
  xmas: ["Frohe Weihnachten! 🎄", "Ich hab dir einen Funken eingepackt."],
  newyear: ["Frohes neues Jahr! 🎆", "Auf ein funkelndes Jahr!"],
  nap: ["Gute Nacht … zzz", "Nur ein kurzes Nickerchen.", "Weck mich, wenn was ist."],
  wake: ["Ah, gut geschlafen!", "Bin wieder fit!", "Hab ich was verpasst?"],
  game: ["Fang die Funken!", "Schnell, da fliegen sie!", "Fang so viele du kannst!"],
};

export interface SparkWords {
  /** Your name (NOVA's display name), an app's. */
  user?: string | null;
  app?: string | null;
}

/** A line for a topic: never the one said last; {user} and {app} filled in (lines needing a name
 * it doesn't know are left out). With `max`, short lines first (a small tile has little room). */
export function sparkLine(topic: string, words: SparkWords = {}, last: string | null = null, random = Math.random(), max?: number): string {
  const pool = (LINES[topic] ?? LINES.content!)
    .filter((line) => (!line.includes("{user}") || words.user) && (!line.includes("{app}") || words.app))
    .map((line) => line.replaceAll("{user}", words.user ?? "").replaceAll("{app}", words.app ?? ""));
  const fresh = pool.filter((line) => line !== last);
  const from = fresh.length ? fresh : pool;
  const short = max ? from.filter((line) => line.length <= max) : from;
  const pick = short.length ? short : from;
  return pick[Math.min(pick.length - 1, Math.max(0, Math.floor(random * pick.length)))] ?? "…";
}

/** Something about the day (Advent, the holidays, the weekend, the end of work), if anything. */
export function sparkMoment(at: Date): string | null {
  const month = at.getMonth();
  const date = at.getDate();
  const hour = at.getHours();
  const weekday = at.getDay();
  if ((month === 11 && date === 31) || (month === 0 && date === 1)) return "newyear";
  if (month === 11 && date >= 24 && date <= 26) return "xmas";
  if (month === 11 && date < 24) return "advent";
  if (weekday >= 1 && weekday <= 5 && hour >= 17 && hour < 19) return "feierabend";
  if ((weekday === 0 || weekday === 6) && hour >= 9 && hour < 19) return "weekend";
  if (hour >= 7 && hour < 10) return "morning";
  if (hour >= 19) return "evening";
  return null;
}

/** What it talks about: what it feels – or, when it simply feels fine, now and then the day. */
export function sparkTopic(mood: SparkMood, at: Date, random = Math.random()): string {
  if (mood === "greet") return at.getHours() < 11 ? "greet-morning" : at.getHours() < 17 ? "greet-day" : "greet-evening";
  if (mood !== "happy" && mood !== "content" && mood !== "bored") return mood;
  const moment = sparkMoment(at);
  return moment && random < 0.45 ? moment : mood;
}

/** Moods it says something about as they come (on the tile too). */
const TALKY: ReadonlySet<SparkMood> = new Set<SparkMood>(["dancing", "hot", "gaming", "curious", "hungry", "tired", "sleepy", "greet", "break"]);

/** How long a line on the tile may be, best (the medium tile has room for about three short rows). */
const TILE_LINE_M = 26;
const TILE_LINE_L = 40;

/** What each Funke said last (by widget id): never the same twice in a row, on its tile or card. */
const lastSaid = new Map<string, string>();
function speak(id: string, topic: string, words: SparkWords, max?: number): string {
  const text = sparkLine(topic, words, lastSaid.get(id) ?? null, Math.random(), max);
  lastSaid.set(id, text);
  return text;
}

/** An app's name short enough for a bubble. */
const shortName = (name: string | null | undefined) => (name && name.length > 14 ? `${name.slice(0, 13).trimEnd()}…` : (name ?? null));

/** A small number for a text (FNV-1a): the same text, the same number. */
export function hashOf(text: string): number {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 16777619);
  return hash >>> 0;
}

/** Each song its own dance: a beat (seconds) of 96–142 bpm, and one of three moves. */
export function danceOf(song: string | null | undefined): { beat: number; style: number } {
  if (!song) return { beat: 0.5, style: 0 };
  const hash = hashOf(song);
  return { beat: Math.round((60 / (96 + (hash % 47))) * 1000) / 1000, style: (hash >>> 8) % 3 };
}

// ---------------------------------------------------------------------------
// Its senses (in the dock only): music, the CPU, apps, a game in front, you at the PC
// ---------------------------------------------------------------------------

/** What each Funke notices (by widget id): its tile senses, its card reads. */
const useSenses = create<Record<string, Partial<SparkSenses>>>(() => ({}));
const sense = (id: string, patch: Partial<SparkSenses>) => useSenses.setState((s) => ({ ...s, [id]: { ...s[id], ...patch } }));

/**
 * Funke's senses, drawn as nothing: whether music plays (every few seconds), how busy the CPU is
 * (every ten seconds), which app just opened, whether a game is in front, and whether you are at
 * the PC (once a minute). Only a change reaches Funke, so it isn't drawn again for every poll.
 */
function SparkSense({ id }: { id: string }) {
  const media = useQuery({ queryKey: ["dock", "spark", "media"], queryFn: () => callNative<MediaState | null>("media_state"), refetchInterval: MEDIA_EVERY, retry: false });
  const song = media.data?.status === "playing" && media.data.title ? `${media.data.title} – ${media.data.artist}` : null;
  // The CPU every ten seconds, asked by itself: the system's shared snapshot polls every two (with
  // the graphics card and the network), and Funke would keep that running all day.
  const load = useQuery({
    queryKey: ["dock", "spark", "cpu"],
    queryFn: async () => (await callNative<SystemSnapshot | null>("system_snapshot"))?.cpuUsage ?? null,
    refetchInterval: CPU_EVERY,
    retry: false,
  });
  const cpu = typeof load.data === "number" ? load.data : null;
  const [hot, setHot] = useState(false);
  useEffect(() => setHot((was) => nextHot(was, cpu)), [cpu]);
  // A newly opened app (not those open when the dock started).
  const apps = useDockApps();
  const latest = useRef(apps);
  latest.current = apps;
  const seen = useRef<Set<string> | null>(null);
  const [curious, setCurious] = useState<{ name: string; key: number } | null>(null);
  // Only which apps are open matters, not each new list the dock sends.
  const running = apps
    .filter((a) => a.running)
    .map((a) => a.id)
    .join("|");
  useEffect(() => {
    const open = latest.current.filter((a) => a.running);
    const before = seen.current;
    seen.current = new Set(open.map((a) => a.id));
    const fresh = before ? open.find((a) => !before.has(a.id)) : undefined;
    if (fresh) setCurious((was) => ({ name: fresh.name, key: (was?.key ?? 0) + 1 }));
  }, [running]);
  useEffect(() => {
    if (!curious) return;
    const timer = setTimeout(() => setCurious(null), CURIOUS_MS);
    return () => clearTimeout(timer);
  }, [curious]);
  // A game in front (by its name, as the screen time sorts apps).
  const front = apps.find((a) => a.active);
  const game = front && categoryOf(front) === "games" ? front.name : null;
  // You at the PC: since when without a pause (away five minutes or locked ends it).
  const [stretch, setStretch] = useState<Stretch>({ present: null, since: null });
  useEffect(() => {
    let alive = true;
    const check = () =>
      callNative<boolean>("dock_present").then(
        (present) => alive && setStretch((was) => nextStretch(was, present === true, Date.now())),
        () => {},
      );
    const first = setTimeout(check, 1500);
    const timer = setInterval(check, MINUTE);
    return () => {
      alive = false;
      clearTimeout(first);
      clearInterval(timer);
    };
  }, []);
  useEffect(
    () => sense(id, { music: song !== null, song, hot, curious: curious?.name ?? null, game, present: stretch.present, since: stretch.since }),
    [id, song, hot, curious, game, stretch],
  );
  useEffect(
    () => () =>
      useSenses.setState((s) => {
        const rest = { ...s };
        delete rest[id];
        return rest;
      }),
    [id],
  );
  return null;
}

function useSensesOf(id: string, preview: boolean): SparkSenses {
  const own = useSenses((s) => s[id]);
  return preview || !own ? QUIET : { ...QUIET, ...own };
}

/** Your first name from NOVA's settings (for a greeting); null in a picture or without one. */
function useUserName(enabled: boolean): string | null {
  const query = useQuery({
    queryKey: ["dock", "spark", "user"],
    queryFn: async () => {
      const raw = await callNative<string | null>("settings_get", { key: "nova.settings" });
      const name = raw ? (JSON.parse(raw) as { state?: { displayName?: unknown } }).state?.displayName : null;
      const first = typeof name === "string" ? (name.trim().split(/\s+/)[0] ?? "") : "";
      return first ? first.slice(0, 20) : null;
    },
    enabled,
    staleTime: 30 * MINUTE,
    refetchInterval: 30 * MINUTE,
    retry: false,
  });
  return enabled ? (query.data ?? null) : null;
}

/** Its eyes follow the pointer over its tile or stage (set straight on the figure: nothing redraws). */
function useGaze() {
  const figure = useRef<HTMLSpanElement>(null);
  const move = (event: PointerEvent<HTMLElement>) => {
    const element = figure.current;
    if (!element) return;
    const box = element.getBoundingClientRect();
    if (!box.width) return;
    const x = Math.max(-1, Math.min(1, (event.clientX - (box.left + box.width / 2)) / (box.width * 1.1)));
    const y = Math.max(-1, Math.min(1, (event.clientY - (box.top + box.height * 0.56)) / (box.height * 0.9)));
    element.style.setProperty("--look-x", x.toFixed(2));
    element.style.setProperty("--look-y", y.toFixed(2));
    element.dataset.near = "";
  };
  const leave = () => {
    const element = figure.current;
    if (!element) return;
    element.style.removeProperty("--look-x");
    element.style.removeProperty("--look-y");
    delete element.dataset.near;
  };
  return { figure, move, leave };
}

// ---------------------------------------------------------------------------
// Funke itself
// ---------------------------------------------------------------------------

/** What it wears, drawn on its head (or round its middle). */
function Wear({ wear }: { wear: string }) {
  switch (wear) {
    case "scarf":
      return (
        <g className="nova-w-spark-wear nova-w-spark-scarf">
          <path d="M9.2 34.4Q24 42.4 38.8 34.4L39.2 37.6Q24 46 8.8 37.6Z" />
          <path className="nova-w-spark-scarf-end" d="M30.4 39.6l1.8 6.4l3.4-1l-1.6-6.2Z" />
          <path className="nova-w-spark-scarf-stripe" d="M13.4 37.6Q24 43.2 34.6 37.6M31.6 43.8l3-.8" />
        </g>
      );
    case "beanie":
      return (
        <g className="nova-w-spark-wear nova-w-spark-beanie">
          <path d="M12.6 21.6Q13.2 12.6 24 12.2Q34.8 12.6 35.4 21.6Z" />
          <path className="nova-w-spark-beanie-rib" d="M18 20.8Q18.2 15.2 20.8 12.8M24 20.8V12.4M30 20.8Q29.8 15.2 27.2 12.8" />
          <rect className="nova-w-spark-beanie-rim" x="11.2" y="19.6" width="25.6" height="4" rx="2" />
        </g>
      );
    case "phones":
      return (
        <g className="nova-w-spark-wear nova-w-spark-phones">
          <path className="nova-w-spark-phones-band" d="M10.2 27.4C10 13 38 13 37.8 27.4" />
          <rect x="7" y="23.2" width="4.8" height="7.8" rx="2.2" />
          <rect x="36.2" y="23.2" width="4.8" height="7.8" rx="2.2" />
          <rect className="nova-w-spark-phones-pad" x="8.2" y="24.6" width="2.4" height="5" rx="1.2" />
          <rect className="nova-w-spark-phones-pad" x="37.4" y="24.6" width="2.4" height="5" rx="1.2" />
        </g>
      );
    case "bow":
      return (
        <g className="nova-w-spark-wear nova-w-spark-bow" transform="rotate(18 32.4 18.4)">
          <path d="M32.4 18.4L27.6 15.2Q26.4 18.4 27.6 21.6Z" />
          <path d="M32.4 18.4L37.2 15.2Q38.4 18.4 37.2 21.6Z" />
          <circle cx="32.4" cy="18.4" r="1.6" />
        </g>
      );
    case "crown":
      return (
        <g className="nova-w-spark-wear nova-w-spark-crown" transform="rotate(-8 24 14.6)">
          <path d="M18.6 17.8L17.8 11.6L21.2 14.2L24 9.6L26.8 14.2L30.2 11.6L29.4 17.8Z" />
          <circle className="nova-w-spark-gem" cx="24" cy="15.6" r="1" />
          <circle className="nova-w-spark-gem nova-w-spark-gem-b" cx="20.8" cy="16" r=".7" />
          <circle className="nova-w-spark-gem nova-w-spark-gem-b" cx="27.2" cy="16" r=".7" />
        </g>
      );
    // Its seasons: a red cap with a fluffy brim whose tip flops over to one side …
    case "santa":
      return (
        <g className="nova-w-spark-wear nova-w-spark-santa" transform="rotate(-7 24 20)">
          <path className="nova-w-spark-santa-cap" d="M12.8 20.6C12.6 14.6 17.4 10.6 23.6 10.4C29.4 10.2 34.6 12.2 38.2 15.6C38.8 16.2 38.4 17.2 37.6 17.2C36.2 17 34.8 17 33.8 17.4C34.8 18.4 35.2 19.4 35.2 20.6Z" />
          <path className="nova-w-spark-santa-fold" d="M33.8 17.4C34.8 18.4 35.2 19.4 35.2 20.6H31.4C31.6 19.2 32.4 18 33.8 17.4Z" />
          <path className="nova-w-spark-santa-crease" d="M24.6 12.6C28.8 12.6 32.6 13.8 35.6 15.8" />
          <rect className="nova-w-spark-santa-fur" x="10.8" y="19.2" width="26.4" height="4.6" rx="2.3" />
          <path className="nova-w-spark-santa-fluff" d="M13.6 21.6h.01M17.4 22.2h.01M21.2 21.4h.01M25 22.2h.01M28.8 21.4h.01M32.6 22.2h.01" />
          <g className="nova-w-spark-santa-tip">
            <circle className="nova-w-spark-santa-pom" cx="38.4" cy="17.6" r="2.5" />
          </g>
        </g>
      );
    // … a party hat around New Year, with confetti twinkling around it …
    case "party":
      return (
        <g className="nova-w-spark-wear nova-w-spark-party">
          <g transform="rotate(-16 20.8 16.6)">
            <path className="nova-w-spark-party-cone" d="M15.8 16.6L20.8 4.2L25.8 16.6Q20.8 18.4 15.8 16.6Z" />
            <path className="nova-w-spark-party-stripe" d="M17.4 12.6L19 8.6M19.6 15.8L22.4 8.8M23 16.6L24.6 12.6" />
            <path className="nova-w-spark-party-rim" d="M15.6 16.4Q20.8 18.4 26 16.4" />
            <g className="nova-w-spark-party-top">
              <circle cx="20.8" cy="3.6" r="1.7" />
              <path d="M20.8 1.9L20 .6M20.8 1.9L21.8 .8M19.2 3.2L18 2.6" />
            </g>
          </g>
          <g className="nova-w-spark-confetti">
            <rect x="8.4" y="8" width="1.8" height="1" rx=".3" transform="rotate(-30 9.3 8.5)" />
            <rect x="33.4" y="4.4" width="1.8" height="1" rx=".3" transform="rotate(35 34.3 4.9)" />
            <rect x="39.6" y="11" width="1.8" height="1" rx=".3" transform="rotate(-20 40.5 11.5)" />
            <circle cx="12.6" cy="3.6" r=".75" />
            <circle cx="29.4" cy="8.4" r=".7" />
            <circle cx="6.2" cy="15.4" r=".7" />
            <path d="M36.4 1.6l.5 1.1 1.2.2-.9.8.2 1.2-1-.6-1 .6.2-1.2-.9-.8 1.2-.2Z" />
          </g>
        </g>
      );
    // … a little flower in the Easter weeks …
    case "flower":
      return (
        <g className="nova-w-spark-wear nova-w-spark-flower">
          <path className="nova-w-spark-flower-leaf" d="M31.4 19.6Q27.8 19.2 26.6 21.8Q30.2 22.6 31.4 19.6Z" />
          <g className="nova-w-spark-flower-head">
            {[0, 72, 144, 216, 288].map((turn) => (
              <ellipse key={turn} className="nova-w-spark-flower-petal" cx="33" cy="15.2" rx="1.8" ry="2.4" transform={`rotate(${turn} 33 17.6)`} />
            ))}
            <circle className="nova-w-spark-flower-heart" cx="33" cy="17.6" r="1.6" />
          </g>
        </g>
      );
    // … a tiny pumpkin in Halloween's week …
    case "pumpkin":
      return (
        <g className="nova-w-spark-wear nova-w-spark-pumpkin" transform="rotate(6 24 15)">
          <path className="nova-w-spark-pumpkin-stem" d="M24.2 10.6Q23.8 8.6 25.2 7.4" />
          <path className="nova-w-spark-pumpkin-vine" d="M24.8 8.6Q27 6.6 28.4 8.2Q29 9.2 28 9.6" />
          <ellipse className="nova-w-spark-pumpkin-side" cx="20" cy="14.8" rx="3.8" ry="4.2" />
          <ellipse className="nova-w-spark-pumpkin-side" cx="28" cy="14.8" rx="3.8" ry="4.2" />
          <ellipse className="nova-w-spark-pumpkin-mid" cx="24" cy="14.6" rx="3.6" ry="4.6" />
          <path className="nova-w-spark-pumpkin-shine" d="M22.6 12.2Q23 11 24 10.6" />
        </g>
      );
    // … and sunglasses in summer (pushed up onto its head while it sleeps).
    case "shades":
      return (
        <g className="nova-w-spark-wear nova-w-spark-shades">
          <path className="nova-w-spark-shades-frame" d="M14.4 26.2L10.4 25.2M33.6 26.2L37.6 25.2M22.6 26.4Q24 25.4 25.4 26.4" />
          <path className="nova-w-spark-shades-lens" d="M14.2 25.4H22.8Q23.6 25.4 23.4 26.2L22.9 28.4Q22.2 31 19.6 31H17.6Q14.8 31 14.1 28.4L13.6 26.2Q13.4 25.4 14.2 25.4Z" />
          <path className="nova-w-spark-shades-lens" d="M25.2 25.4H33.8Q34.6 25.4 34.4 26.2L33.9 28.4Q33.2 31 30.4 31H28.4Q25.8 31 25.1 28.4L24.6 26.2Q24.4 25.4 25.2 25.4Z" />
          <path className="nova-w-spark-shades-glint" d="M15.6 26.4H17.4L15.8 29H15.2ZM26.6 26.4H28.4L26.8 29H26.2Z" />
        </g>
      );
    default:
      return null;
  }
}

interface FigureProps {
  mood: SparkMood;
  color: string;
  wear: string;
  dance?: { beat: number; style: number };
  /** A pet just now (hearts), a level gained (a burst of sparks), a spark caught (a hop). */
  love?: number;
  burst?: number;
  bump?: number;
  ref?: Ref<HTMLSpanElement>;
}

/** Funke: a little mochi of light, lit from within, with three sparkler rays on its head, little
 * arms and feet, and a tiny star that circles it. Each mood switches its parts on in CSS (fun.css); its eyes follow --look-x/-y. */
function SparkFigure({ mood, color, wear, dance, love = 0, burst = 0, bump = 0, ref }: FigureProps) {
  const id = `nova-w-spark-g${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const fill = `url(#${id})`;
  const style = { "--spark-c": color, "--beat": `${dance?.beat ?? 0.5}s` } as CSSProperties;
  return (
    <span ref={ref} className="nova-w-spark-figure" data-mood={mood} data-dance={dance?.style ?? 0} data-wear={wear} data-bump={bump ? bump % 2 : undefined} style={style}>
      <span className="nova-w-spark-halo" aria-hidden />
      <span className="nova-w-spark-ground" aria-hidden />
      <span className="nova-w-spark-hop" aria-hidden>
        <span className="nova-w-spark-squash">
          <svg viewBox="0 0 48 48">
            <defs>
              {/* Lit from within: brightest in its middle, deeper at its rim. */}
              <radialGradient id={id} cx="50%" cy="58%" r="62%">
                <stop offset="0" style={{ stopColor: "color-mix(in srgb, var(--spark-c) 30%, #fffbe6)" }} />
                <stop offset="0.5" style={{ stopColor: "var(--spark-c)" }} />
                <stop offset="1" style={{ stopColor: "color-mix(in srgb, var(--spark-c) 66%, #000)" }} />
              </radialGradient>
            </defs>
            <g className="nova-w-spark-feet" fill={fill}>
              <ellipse cx="18.2" cy="41.4" rx="3.6" ry="2" />
              <ellipse cx="29.8" cy="41.4" rx="3.6" ry="2" />
            </g>
            {/* Its sparkler: three little rays of light on its head. */}
            <g className="nova-w-spark-rays">
              <path className="nova-w-spark-ray" d="M24 14.2V8.4" />
              <path className="nova-w-spark-ray nova-w-spark-ray-l" d="M19.4 15.6L16.8 11.4" />
              <path className="nova-w-spark-ray nova-w-spark-ray-r" d="M28.6 15.6L31.2 11.4" />
            </g>
            <ellipse className="nova-w-spark-arm nova-w-spark-arm-l" cx="8.9" cy="32.8" rx="2.3" ry="3.4" fill={fill} />
            <g className="nova-w-spark-arm nova-w-spark-arm-r">
              <ellipse cx="39.1" cy="32.8" rx="2.3" ry="3.4" fill={fill} />
              <g className="nova-w-spark-fan">
                <path d="M39.8 37l-4.6-6.4a8 8 0 0 1 8.6-1.6Z" />
                <path className="nova-w-spark-fan-ribs" d="M39.8 37l-3.4-5.8M39.8 37l-1.4-6.6M39.8 37l1.2-6.8" />
              </g>
            </g>
            <path className="nova-w-spark-body" d="M24 15.6C32.6 15.6 39.2 21.4 39.2 29.2C39.2 36.4 32.8 41.4 24 41.4C15.2 41.4 8.8 36.4 8.8 29.2C8.8 21.4 15.4 15.6 24 15.6Z" fill={fill} />
            <ellipse className="nova-w-spark-gloss" cx="16.6" cy="21.4" rx="4" ry="2" transform="rotate(-24 16.6 21.4)" />
            <circle className="nova-w-spark-gloss nova-w-spark-gloss-dot" cx="21.6" cy="18.6" r=".9" />
            {wear === "scarf" && <Wear wear={wear} />}
            <g className="nova-w-spark-face">
              <ellipse className="nova-w-spark-blush" cx="13.8" cy="32.4" rx="2.6" ry="1.4" />
              <ellipse className="nova-w-spark-blush" cx="34.2" cy="32.4" rx="2.6" ry="1.4" />
              <g className="nova-w-spark-look">
                <g className="nova-w-spark-eyes">
                  <ellipse cx="18.8" cy="27.6" rx="2.6" ry="3.3" />
                  <ellipse cx="29.2" cy="27.6" rx="2.6" ry="3.3" />
                  <circle className="nova-w-spark-glint" cx="19.8" cy="26.2" r="1.1" />
                  <circle className="nova-w-spark-glint" cx="30.2" cy="26.2" r="1.1" />
                  <circle className="nova-w-spark-glint nova-w-spark-glint-s" cx="18" cy="29.3" r=".5" />
                  <circle className="nova-w-spark-glint nova-w-spark-glint-s" cx="28.4" cy="29.3" r=".5" />
                </g>
                <path className="nova-w-spark-lids" d="M15.8 26.6h6M26.2 26.6h6" />
                <path className="nova-w-spark-smiles" d="M16.2 28.6q2.6-3.4 5.2 0M26.6 28.6q2.6-3.4 5.2 0" />
                <path className="nova-w-spark-shut" d="M16.2 27.6q2.6 2.6 5.2 0M26.6 27.6q2.6 2.6 5.2 0" />
              </g>
              <g className="nova-w-spark-mouth">
                <path className="nova-w-spark-m-smile" d="M21.9 33q1.05 1.2 2.1 0q1.05 1.2 2.1 0" />
                <g className="nova-w-spark-m-grin">
                  <path d="M20.8 32.4h6.4q-.4 3.8-3.2 3.8t-3.2-3.8Z" />
                  <ellipse className="nova-w-spark-tongue" cx="24" cy="35.1" rx="1.5" ry=".85" />
                </g>
                <ellipse className="nova-w-spark-m-o" cx="24" cy="33.8" rx="1.4" ry="1.8" />
                <path className="nova-w-spark-m-wavy" d="M20.8 33.8q.8-1 1.6 0t1.6 0t1.6 0t1.6 0" />
                <path className="nova-w-spark-m-flat" d="M22 34.2q2-1 4 0" />
                <ellipse className="nova-w-spark-m-chew" cx="24" cy="33.8" rx="2" ry="1.3" />
              </g>
            </g>
            <path className="nova-w-spark-sweat" d="M36.4 16c1.6 2.2 2.4 3.6 2.4 4.6a2.4 2.4 0 0 1-4.8 0c0-1 .8-2.4 2.4-4.6Z" />
            {wear !== "scarf" && <Wear wear={wear} />}
          </svg>
        </span>
      </span>
      <span className="nova-w-spark-buddy" aria-hidden>
        <i />
      </span>
      <span className="nova-w-spark-fx" aria-hidden>
        <i className="nova-w-spark-note">♪</i>
        <i className="nova-w-spark-note">♫</i>
        <i className="nova-w-spark-zz">z</i>
        <i className="nova-w-spark-zz">z</i>
        <i className="nova-w-spark-ask">?</i>
        <i className="nova-w-spark-bang">!</i>
        <i className="nova-w-spark-crumb" />
        <i className="nova-w-spark-crumb" />
        <i className="nova-w-spark-crumb" />
        <i className="nova-w-spark-twinkle" />
        <i className="nova-w-spark-twinkle" />
      </span>
      {love > 0 && (
        <span key={`love-${love}`} className="nova-w-spark-love" aria-hidden>
          <Heart fill="currentColor" />
          <Heart fill="currentColor" />
          <Heart fill="currentColor" />
        </span>
      )}
      {burst > 0 && (
        <span key={`burst-${burst}`} className="nova-w-spark-burst" aria-hidden>
          {Array.from({ length: 8 }, (_, i) => (
            <i key={i} style={{ "--i": i } as CSSProperties} />
          ))}
        </span>
      )}
    </span>
  );
}

/** A small bar for one need (the tile's large size). */
function MiniMeter({ need, value }: { need: "food" | "energy" | "joy"; value: number }) {
  return (
    <span className="nova-w-spark-mini" data-need={need}>
      <i style={{ width: `${Math.round(value)}%` }} />
    </span>
  );
}

interface Said {
  text: string;
  key: number;
}

// ---------------------------------------------------------------------------
// The tile: Funke (s), with what it says or feels (m), and its needs (l)
// ---------------------------------------------------------------------------

function SparkTile(props: DockWidgetProps<SparkConfig>) {
  const { widget, preview, size } = props;
  const config = sparkConfig(props.config);
  const [data, setData] = useWidgetData<SparkData>(widget.id, SPARK_START, !preview);
  const now = useNow(MINUTE);
  const at = new Date(now);
  const today = todayKey(at);
  const senses = useSensesOf(widget.id, preview);
  const user = useUserName(!preview);
  // What it kept must be there first: a greeting written before would replace the real Funke.
  const read = useWidgetDataRead(widget.id);
  const ready = !preview && read;
  const needs = needsNow(data, now);
  const level = sparkLevel(numberOr(data.xp, 0)).level;
  const look = sparkLook(config, level, at);
  const [moment, setMoment] = useState<{ kind: "greet" | "rest"; key: number } | null>(null);
  const mood = sparkMood(needs.joy, at, { ...senses, greet: moment?.kind === "greet", rest: moment?.kind === "rest" }, needs);
  const awake = mood !== "sleeping";
  // Up by itself (not just a pet's moment at night or in a nap): only then it greets or stretches.
  const up = !isNight(at.getHours()) && !needs.napping;
  const talks = size !== "s" && !preview;
  const [said, setSaid] = useState<Said | null>(null);
  const words: SparkWords = { user, app: shortName(senses.curious ?? senses.game) };
  const say = (topic: string) => {
    if (talks) setSaid({ text: speak(widget.id, topic, words, size === "m" ? TILE_LINE_M : TILE_LINE_L), key: Date.now() });
  };
  const gaze = useGaze();

  // A line stays a while, then the tile shows its name again.
  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => setSaid(null), SAY_MS);
    return () => clearTimeout(timer);
  }, [said]);
  useEffect(() => {
    if (!moment) return;
    const timer = setTimeout(() => setMoment(null), MOMENT_MS);
    return () => clearTimeout(timer);
  }, [moment]);
  // A mood worth a word says one as it comes; content, it chats now and then by itself.
  useEffect(() => {
    if (TALKY.has(mood)) say(sparkTopic(mood, new Date()));
  }, [mood, senses.curious]);
  const minute = Math.floor(now / MINUTE);
  const chatter = awake && !TALKY.has(mood) && (minute + hashOf(widget.id)) % CHATTER_EVERY === 0 ? minute : null;
  useEffect(() => {
    if (chatter !== null) say(sparkTopic(mood, new Date()));
  }, [chatter]);
  // A new day: it greets you once, as soon as you are there.
  useEffect(() => {
    if (preview || !ready || senses.present !== true || !up || data.greeted === today) return;
    setData((was) => greetSpark(was, Date.now(), today));
    setMoment({ kind: "greet", key: Date.now() });
  }, [preview, ready, senses.present, up, data.greeted, today, setData]);
  // Each song it dances to cheers it up a little (a few a day).
  const song = mood === "dancing" ? (senses.song ?? null) : null;
  const counted = useRef<string | null>(null);
  useEffect(() => {
    if (preview || !ready || !song || counted.current === song) return;
    counted.current = song;
    if (data.songs?.day === today && data.songs.count >= SONGS_A_DAY) return;
    setData((was) => songSpark(was, Date.now(), todayKey()) ?? was);
  }, [preview, ready, song]);
  // Hours at the PC without a pause: it stretches and suggests one (once), and – if it may – says so.
  const due = !preview && ready && up && breakDue(senses.since, data.breakAt, now);
  useEffect(() => {
    if (!due) return;
    setData((was) => ({ ...was, breakAt: Date.now() }));
    setMoment({ kind: "rest", key: Date.now() });
    if (config.notify) alertWidget(widget.id, { badge: "☕", title: config.name, message: `Du bist seit über ${Math.round(BREAK_AFTER / HOUR)} Stunden am PC. Wie wär's mit einer kleinen Pause? ${config.name} passt solange aufs Dock auf.` });
  }, [due]);
  // Hovered with nothing to say for a while: a little hello.
  const hello = useRef(0);
  const enter = () => {
    if (!talks || said || !awake || Date.now() - hello.current < 4 * MINUTE) return;
    hello.current = Date.now();
    say("hello");
  };

  const shown = preview && size !== "s" ? { text: `Hallo! Ich bin ${config.name}.`, key: 0 } : said;
  return (
    <TileBox className="nova-w-spark" tone={mood} style={{ "--spark-c": look.color } as CSSProperties}>
      {!preview && <SparkSense id={widget.id} />}
      <span className="nova-w-fill nova-w-spark-tile" data-size={size} onPointerMove={gaze.move} onPointerEnter={enter} onPointerLeave={gaze.leave}>
        <SparkFigure ref={gaze.figure} mood={mood} color={look.color} wear={look.wear} dance={danceOf(senses.song)} />
        {size !== "s" && (
          <span className="nova-w-spark-side">
            {shown ? (
              <span key={shown.key} className="nova-w-spark-say" data-still={preview || undefined}>
                {shown.text}
              </span>
            ) : (
              <span className="nova-w-stack">
                <b className="nova-w-mid">{config.name}</b>
                <span className="nova-w-small">{MOOD_SHORT[mood]}</span>
              </span>
            )}
            {size === "l" && (
              <span className="nova-w-spark-minis" aria-hidden>
                <MiniMeter need="food" value={needs.food} />
                <MiniMeter need="energy" value={needs.energy} />
                <MiniMeter need="joy" value={needs.joy} />
              </span>
            )}
          </span>
        )}
      </span>
    </TileBox>
  );
}

// ---------------------------------------------------------------------------
// The card: Funke big and alive, its needs, care, a mini-game, its looks and name
// ---------------------------------------------------------------------------

interface Ember {
  id: number;
  x: number;
  y: number;
  time: number;
  drift: number;
  size: number;
}
const newEmber = (id: number): Ember => ({ id, x: 8 + Math.random() * 84, y: 18 + Math.random() * 56, time: 1.7 + Math.random() * 0.9, drift: (Math.random() - 0.5) * 2.4, size: 0.8 + Math.random() * 0.45 });

/** "Funken fangen": sparks rise through the stage for 15 seconds; each one caught counts. */
/** `onCatch` gets how many it caught in this round so far. */
function SparkGame({ onCatch, onEnd }: { onCatch: (score: number) => void; onEnd: (score: number) => void }) {
  const [embers, setEmbers] = useState<Ember[]>([]);
  const [pops, setPops] = useState<{ id: number; x: number; y: number }[]>([]);
  const [score, setScore] = useState(0);
  const scoreRef = useRef(0);
  const end = useRef(onEnd);
  end.current = onEnd;
  useEffect(() => {
    let next = 0;
    const spawn = () => setEmbers((now) => [...now.slice(-6), newEmber(++next)]);
    spawn();
    const timer = setInterval(spawn, 480);
    const stop = setTimeout(() => end.current(scoreRef.current), GAME_MS);
    return () => {
      clearInterval(timer);
      clearTimeout(stop);
    };
  }, []);
  const gone = (id: number) => setEmbers((now) => now.filter((e) => e.id !== id));
  const caught = (ember: Ember, element: HTMLElement) => {
    // Where it was caught (it was moving), within the field.
    const field = element.parentElement?.getBoundingClientRect();
    const box = element.getBoundingClientRect();
    const x = field && field.width ? ((box.left + box.width / 2 - field.left) / field.width) * 100 : ember.x;
    const y = field && field.height ? ((box.top + box.height / 2 - field.top) / field.height) * 100 : ember.y;
    setPops((now) => [...now.slice(-5), { id: ember.id, x, y }]);
    gone(ember.id);
    scoreRef.current += 1;
    setScore(scoreRef.current);
    onCatch(scoreRef.current);
  };
  return (
    <div className="nova-w-spark-game" onClick={(event) => event.stopPropagation()}>
      <span className="nova-w-spark-game-time" style={{ animationDuration: `${GAME_MS}ms` }} aria-hidden />
      <b className="nova-w-spark-game-score" aria-live="polite">
        <Flame size={12} aria-hidden /> {score}
      </b>
      {embers.map((ember) => (
        <button
          key={ember.id}
          type="button"
          className="nova-w-spark-ember"
          aria-label="Funken fangen"
          style={{ left: `${ember.x}%`, "--y": `${ember.y}%`, "--t": `${ember.time}s`, "--drift": `${ember.drift}em`, "--s": ember.size } as CSSProperties}
          onPointerDown={(event) => {
            event.stopPropagation();
            caught(ember, event.currentTarget);
          }}
          onKeyDown={(event: KeyboardEvent<HTMLButtonElement>) => {
            if (event.key !== "Enter" && event.key !== " ") return;
            event.preventDefault();
            caught(ember, event.currentTarget);
          }}
          onAnimationEnd={(event) => event.target === event.currentTarget && gone(ember.id)}
        />
      ))}
      {pops.map((pop) => (
        <i key={pop.id} className="nova-w-spark-pop" style={{ left: `${pop.x}%`, top: `${pop.y}%` }} onAnimationEnd={() => setPops((now) => now.filter((p) => p.id !== pop.id))}>
          +1
        </i>
      ))}
    </div>
  );
}

function Meter({ need, label, icon: Icon, value }: { need: "food" | "energy" | "joy"; label: string; icon: LucideIcon; value: number }) {
  const shown = Math.round(value);
  return (
    <div className="nova-w-spark-meter" data-need={need} data-low={shown < 25 || undefined}>
      <span className="nova-w-spark-meter-head">
        <Icon size={12} strokeWidth={2.4} aria-hidden />
        <span>{label}</span>
        <b>{shown}</b>
      </span>
      <span className="nova-w-spark-meter-bar" role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={shown}>
        <i style={{ width: `${shown}%` }} />
      </span>
    </div>
  );
}

function SparkCard(props: DockWidgetProps<SparkConfig>) {
  const { widget, preview, keyboard } = props;
  const [stored, setStored] = useWidgetData<SparkData>(widget.id, SPARK_START, !preview);
  // A picture plays along, but keeps nothing: its care and its looks stay here.
  const [local, setLocal] = useState<SparkData | null>(null);
  const data = preview ? (local ?? stored) : stored;
  const write = (change: (was: SparkData) => SparkData) => (preview ? setLocal((was) => change(was ?? stored)) : setStored(change));
  const [tried, setTried] = useState<Partial<SparkConfig>>({});
  const config = sparkConfig(preview ? { ...props.config, ...tried } : props.config);
  const setConfig = (patch: Partial<SparkConfig>) => (preview ? setTried((was) => ({ ...was, ...patch })) : props.setConfig(patch));
  const now = useNow(MINUTE);
  const at = new Date(now);
  const senses = useSensesOf(widget.id, preview);
  const user = useUserName(!preview);
  const needs = needsNow(data, now);
  const progress = sparkLevel(numberOr(data.xp, 0));
  const look = sparkLook(config, progress.level, at);
  const coming = nextUnlock(progress.level);
  // Its little sounds: only if switched on, never in a picture.
  const loud = config.sound && !preview;

  const [react, setReact] = useState<{ kind: "cheer" | "munch"; key: number } | null>(null);
  const [awake, setAwake] = useState(0);
  const [game, setGame] = useState<number | null>(null);
  const [bump, setBump] = useState(0);
  const [burst, setBurst] = useState(0);
  const [love, setLove] = useState(0);
  const [feeding, setFeeding] = useState(false);
  const [view, setView] = useState<"main" | "look">("main");
  const night = isNight(at.getHours());
  const mood: SparkMood = game !== null ? "gaming" : sparkMood(needs.joy, at, { ...senses, cheer: react?.kind === "cheer", munch: react?.kind === "munch", awake: awake > 0 }, needs);
  const asleep = mood === "sleeping";
  const words: SparkWords = { user, app: shortName(senses.curious ?? senses.game) };
  const [said, setSaid] = useState<Said>(() => ({ text: speak(widget.id, asleep ? "sleeping" : sparkTopic(mood, at), words), key: 0 }));
  const sayText = (text: string) => setSaid({ text, key: Date.now() });
  const say = (topic: string) => sayText(speak(widget.id, topic, words));
  // What it answers (a new level, a round's result, good night) stays a while: the mood that
  // comes with it must not talk over it.
  const answered = useRef(0);
  const reply = (text: string) => {
    answered.current = Date.now();
    sayText(text);
  };
  const gaze = useGaze();

  // A pet or a snack shows a moment (on its tile, too).
  useEffect(() => {
    if (!react) return;
    if (!preview) sense(widget.id, { [react.kind]: true });
    const timer = setTimeout(() => setReact(null), react.kind === "cheer" ? CHEER_MS : MUNCH_MS);
    return () => {
      clearTimeout(timer);
      if (!preview) sense(widget.id, { cheer: false, munch: false });
    };
  }, [react, preview, widget.id]);
  // Petted awake at night, it dozes off again after a while.
  useEffect(() => {
    if (!awake) return;
    const timer = setTimeout(() => setAwake(0), AWAKE_MS);
    return () => clearTimeout(timer);
  }, [awake]);
  // A new mood worth a word: it says one.
  const before = useRef(mood);
  useEffect(() => {
    if (before.current === mood) return;
    before.current = mood;
    if (Date.now() - answered.current < SAY_MS) return;
    if (TALKY.has(mood) || mood === "sleeping") say(sparkTopic(mood, new Date()));
  }, [mood]);
  useEffect(() => () => void (!preview && keyboard(false)), [keyboard, preview]);

  /** Cares for it; a new level shows (and says what opened). */
  const act = (change: (was: SparkData) => SparkData): boolean => {
    const from = sparkLevel(numberOr(data.xp, 0)).level;
    const to = sparkLevel(numberOr(change(data).xp, 0)).level;
    write(change);
    if (to <= from) return false;
    const opened = unlocksAt(to);
    setBurst((n) => n + 1);
    reply(opened.length ? `Level ${to}! Neu für mich: ${opened.join(" & ")} ✨` : `Level ${to}! Ich wachse! ✨`);
    return true;
  };
  const pet = () => {
    if (game !== null) return;
    const grew = act((was) => petSpark(was, Date.now()));
    sparkSound("pet", loud);
    setReact({ kind: "cheer", key: Date.now() });
    setLove((n) => n + 1);
    if (asleep || night || needs.napping) setAwake(Date.now());
    if (!grew) say("cheer");
  };
  const feed = (snack: Snack) => {
    setFeeding(false);
    const grew = act((was) => feedSpark(was, Date.now(), snack));
    sparkSound("feed", loud);
    setReact({ kind: "munch", key: Date.now() });
    if (!grew) say("munch");
  };
  const play = () => {
    setFeeding(false);
    setReact(null);
    setBump(0);
    setGame(Date.now());
    say("game");
  };
  const ended = (score: number) => {
    setGame(null);
    const record = score > numberOr(data.best, 0) && score > 0;
    const grew = act((was) => playedSpark(was, Date.now(), score));
    if (score > 0) setReact({ kind: "cheer", key: Date.now() });
    if (!grew) reply(score === 0 ? "Macht nichts – noch mal?" : record ? `Neuer Rekord: ${score} Funken! ✨` : `${score} Funken! Super gemacht!`);
  };
  const sleep = () => {
    setFeeding(false);
    setAwake(0);
    const grew = act((was) => napSpark(was, Date.now()));
    if (!grew) reply(speak(widget.id, "nap", words));
  };
  const wake = () => {
    act((was) => wakeSpark(was, Date.now()));
    setAwake(0);
    say("wake");
  };

  const full = needs.food >= FULL_AT;
  const busy = game !== null;
  const canPlay = !asleep && needs.energy >= 10;
  // What it would like most right now (that button glows a little).
  const wish = asleep ? null : needs.food < 30 ? "feed" : needs.energy < 25 ? "sleep" : needs.joy < 40 ? "play" : null;
  const sleepButton = needs.napping
    ? { label: "Wecken", icon: Sun, run: wake, off: false }
    : night && !awake
      ? { label: "Schläft", icon: Moon, run: sleep, off: true }
      : { label: needs.energy >= AWAKE_AT ? "Hellwach" : "Schlafen", icon: Moon, run: sleep, off: needs.energy >= AWAKE_AT };
  const days = data.born ? Math.max(1, Math.floor((now - data.born) / DAY) + 1) : 0;
  const SleepIcon = sleepButton.icon;

  return (
    <div className="nova-w-card nova-w-spark-card" data-view={view} style={{ "--spark-c": look.color } as CSSProperties}>
      <CardHead icon={Flame} title={config.name}>
        <span className="nova-w-spark-lv" title={`${numberOr(data.xp, 0)} XP`}>
          Level {progress.level}
        </span>
        <button type="button" className="nova-w-link" aria-pressed={view === "look"} title="Aussehen, Name und Meldungen" onClick={() => setView((v) => (v === "look" ? "main" : "look"))}>
          {view === "look" ? (
            "Fertig"
          ) : (
            <>
              <Palette size={12} aria-hidden /> Aussehen
            </>
          )}
        </button>
      </CardHead>
      <div className="nova-w-spark-scene" data-mood={mood} onPointerMove={gaze.move} onPointerLeave={gaze.leave} onClick={pet}>
        <span className="nova-w-spark-floor" aria-hidden />
        {/* The hop of a catch only while the game runs: after it, its moods move it again. */}
        <SparkFigure ref={gaze.figure} mood={mood} color={look.color} wear={look.wear} dance={danceOf(senses.song)} love={love} burst={burst} bump={busy ? bump : 0} />
        {!busy && (
          <button
            type="button"
            key={said.key}
            className="nova-w-spark-bubble"
            title="Noch was sagen"
            onClick={(event) => {
              event.stopPropagation();
              say(asleep ? "sleeping" : sparkTopic(mood, new Date()));
            }}
          >
            {said.text}
          </button>
        )}
        {busy && (
          <SparkGame
            key={game}
            onCatch={(caught) => {
              setBump((n) => n + 1);
              sparkSound("catch", loud, caught - 1);
            }}
            onEnd={ended}
          />
        )}
      </div>
      <p className="nova-w-spark-feel" key={mood}>
        {moodText(mood, senses, needs.napping, busy)}
      </p>
      {view === "main" ? (
        <>
          <div className="nova-w-spark-needs">
            <Meter need="food" label="Satt" icon={Cookie} value={needs.food} />
            <Meter need="energy" label="Energie" icon={Zap} value={needs.energy} />
            <Meter need="joy" label="Freude" icon={Heart} value={needs.joy} />
          </div>
          <div className="nova-w-spark-level">
            <span className="nova-w-spark-level-bar" role="meter" aria-label={`Level ${progress.level}`} aria-valuemin={0} aria-valuemax={progress.need} aria-valuenow={progress.into}>
              <i style={{ width: `${(progress.into / progress.need) * 100}%` }} />
            </span>
            <span className="nova-w-spark-level-text">{coming ? `Noch ${progress.need - progress.into} XP bis Level ${progress.level + 1}${coming.level === progress.level + 1 ? ` · ${coming.name}` : ""}` : `${progress.into}/${progress.need} XP · alles freigeschaltet`}</span>
          </div>
          {feeding ? (
            <div className="nova-w-spark-snacks" role="group" aria-label="Snack wählen">
              {SPARK_SNACKS.map((snack) => {
                const Icon = snack.icon;
                return (
                  <button key={snack.id} type="button" className="nova-w-spark-snack" data-snack={snack.id} onClick={() => feed(snack)}>
                    <Icon size={16} aria-hidden />
                    <b>{snack.name}</b>
                    <small>{snack.hint}</small>
                  </button>
                );
              })}
              <button type="button" className="nova-w-spark-snack nova-w-spark-snack-x" aria-label="Doch nicht" onClick={() => setFeeding(false)}>
                <X size={15} aria-hidden />
              </button>
            </div>
          ) : (
            <div className="nova-w-spark-acts">
              <button type="button" className="nova-w-spark-act" data-wish={wish === "feed" || undefined} disabled={busy || asleep || full} title={full ? `${config.name} ist satt` : undefined} onClick={() => setFeeding(true)}>
                <Cookie size={17} aria-hidden />
                <span>{full ? "Satt" : "Füttern"}</span>
              </button>
              <button type="button" className="nova-w-spark-act" data-wish={wish === "play" || undefined} disabled={busy || !canPlay} title={!asleep && !canPlay ? `${config.name} ist zu müde` : undefined} onClick={play}>
                <Gamepad2 size={17} aria-hidden />
                <span>{busy ? "Läuft …" : !asleep && !canPlay ? "Zu müde" : "Spielen"}</span>
              </button>
              <button type="button" className="nova-w-spark-act" disabled={busy} onClick={pet}>
                <Heart size={17} aria-hidden />
                <span>Streicheln</span>
              </button>
              <button type="button" className="nova-w-spark-act" data-wish={wish === "sleep" || undefined} disabled={busy || sleepButton.off} onClick={sleepButton.run}>
                <SleepIcon size={17} aria-hidden />
                <span>{sleepButton.label}</span>
              </button>
            </div>
          )}
        </>
      ) : (
        <SparkLooks config={config} setConfig={setConfig} level={progress.level} season={sparkSeason(at)} wearing={look.wear} keyboard={keyboard} preview={preview} />
      )}
      {view === "main" && (
        <p className="nova-w-foot nova-w-spark-foot">
          {busy
            ? "Klick die Funken, bevor sie verglühen!"
            : days && numberOr(data.pets, 0) >= 3
              ? `Seit ${days === 1 ? "heute" : `${days} Tagen`} bei dir · ${numberOr(data.pets, 0)}× gestreichelt${data.best ? ` · Rekord ${data.best} Funken` : ""}`
              : "Klick auf ihn zum Streicheln. Er merkt, was dein PC macht."}
        </p>
      )}
    </div>
  );
}

/** One switch of its look view: a tick, a name and a short line about it (`about`: more on hover). */
function SparkOption({ on, label, name, hint, about, wide, onToggle }: { on: boolean; label: string; name: string; hint: string; about?: string; wide?: boolean; onToggle: () => void }) {
  return (
    <div className="nova-w-spark-option" data-wide={wide || undefined} title={about}>
      <button type="button" className="nova-w-check" aria-pressed={on} aria-label={label} onClick={onToggle}>
        <Check size={13} strokeWidth={3.2} />
      </button>
      <span className="nova-w-stack">
        <b>{name}</b>
        <small>{hint}</small>
      </span>
    </div>
  );
}

/** Its looks, its name, its sounds, its seasons and whether it may send a notification. */
function SparkLooks(props: { config: SparkConfig; setConfig: (patch: Partial<SparkConfig>) => void; level: number; season: SparkSeason | null; wearing: string; keyboard: (on: boolean) => void; preview: boolean }) {
  const { config, setConfig, level, season, wearing, keyboard, preview } = props;
  const [draft, setDraft] = useState(config.name);
  // What was typed is kept even when the card closes while typing (and the keyboard goes back).
  const latest = useRef({ draft, name: config.name, setConfig, keyboard, preview });
  latest.current = { draft, name: config.name, setConfig, keyboard, preview };
  useEffect(
    () => () => {
      const { draft: typed, name: was, setConfig: keep, keyboard: keys, preview: picture } = latest.current;
      const name = typed.trim().slice(0, NAME_MAX) || SPARK_DEFAULTS.name;
      if (name !== was) keep({ name });
      if (!picture) keys(false);
    },
    [],
  );
  const takeKeys = () => {
    if (!preview) keyboard(true);
  };
  const commit = () => {
    const name = draft.trim().slice(0, NAME_MAX) || SPARK_DEFAULTS.name;
    setDraft(name);
    if (name !== config.name) setConfig({ name });
    if (!preview) keyboard(false);
  };
  return (
    <div className="nova-w-spark-looks">
      <label className="nova-w-spark-name">
        <span>Name</span>
        <input
          value={draft}
          maxLength={NAME_MAX}
          spellCheck={false}
          onPointerDown={takeKeys}
          onFocus={takeKeys}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === "Escape") event.currentTarget.blur();
          }}
        />
      </label>
      <div className="nova-w-spark-pick">
        <span>Farbe</span>
        <div className="nova-w-spark-colors" role="radiogroup" aria-label="Farbe">
          {SPARK_COLORS.map((color) => {
            const open = color.level <= level;
            return (
              <button
                key={color.id}
                type="button"
                role="radio"
                aria-checked={config.color === color.id && open}
                aria-label={open ? color.name : `${color.name} (ab Level ${color.level})`}
                title={open ? color.name : `${color.name} – ab Level ${color.level}`}
                disabled={!open}
                style={{ "--swatch": color.color } as CSSProperties}
                onClick={() => setConfig({ color: color.id })}
              >
                {!open && <Lock size={10} strokeWidth={2.6} aria-hidden />}
              </button>
            );
          })}
        </div>
      </div>
      <div className="nova-w-spark-pick">
        <span>Trägt</span>
        <div className="nova-w-chips nova-w-spark-wears" role="radiogroup" aria-label="Accessoire">
          {SPARK_WEAR.map((item) => {
            const open = item.level <= level;
            return (
              <button key={item.id} type="button" role="radio" aria-checked={config.wear === item.id && open} disabled={!open} title={open ? item.name : `Ab Level ${item.level}`} onClick={() => setConfig({ wear: item.id })}>
                {!open && <Lock size={10} strokeWidth={2.6} aria-hidden />}
                {open ? item.name : `Lv ${item.level}`}
              </button>
            );
          })}
        </div>
      </div>
      <div className="nova-w-spark-options">
        <SparkOption on={config.sound} label="Töne" name="Töne" hint="leise Klänge" about="Leise Klänge beim Streicheln, Füttern und Funkenfangen" onToggle={() => setConfig({ sound: !config.sound })} />
        <SparkOption
          on={config.seasonal}
          label="Saisonal"
          name="Saisonal"
          hint={season ? SPARK_SEASON_WEAR[season] : "zur Jahreszeit"}
          about={`Zu Weihnachten, Silvester, Ostern, Halloween und im Sommer trägt ${config.name} etwas Passendes – wenn er sonst nichts trägt.${season ? (wearing === season ? ` Gerade: ${SPARK_SEASON_WEAR[season]}.` : ` Jetzt wäre es: ${SPARK_SEASON_WEAR[season]}.`) : ""}`}
          onToggle={() => setConfig({ seasonal: !config.seasonal })}
        />
        <SparkOption wide on={config.notify} label={`${config.name} darf sich melden`} name="Darf sich melden" hint="Nach über zwei Stunden ohne Pause am PC" onToggle={() => setConfig({ notify: !config.notify })} />
      </div>
    </div>
  );
}

export const sparkWidget = defineWidget<SparkConfig>({
  kind: "spark",
  name: "Funke",
  description: "Dein kleiner Lichtfunke im Dock: will gefüttert, gestreichelt und bespielt werden, tanzt zu deiner Musik, wächst mit dir und schaltet neue Looks frei.",
  category: "fun",
  icon: Flame,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: SPARK_DEFAULTS,
  keywords: "haustier begleiter pet tamagotchi süß musik tanzen füttern spielen level maskottchen töne saisonal weihnachten ostern halloween",
  cardWidth: 300,
  Tile: SparkTile,
  Card: SparkCard,
});
