import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import { notifyError } from "@/features/notifications/store";
import { decimalDe } from "@/lib/format";
import { callNative, isDesktop } from "@/lib/native";

/** Mirrors `Device` in src-tauri/src/speech/runtime.rs. */
export type Device = { kind: "cpu"; threads: number } | { kind: "directMl"; adapter: number; name: string };

export type SpeechMode = "auto" | "max" | "low";
export type BackendPref = "auto" | "cpu" | "directMl";
export type SttPref = "windows" | "local" | "auto";

export interface SpeechPrefs {
  mode: SpeechMode;
  backend: BackendPref;
  adapter: number | null;
  stt: SttPref;
}

export interface Adapter {
  index: number;
  name: string;
  vendor: string;
  vendorId: number;
  deviceId: number;
  dedicatedMemory: number;
  sharedMemory: number;
  driver: string | null;
}

export interface Hardware {
  cpu: string;
  physicalCores: number;
  logicalCores: number;
  avx2: boolean;
  avx512: boolean;
  memoryTotal: number;
  memoryAvailable: number;
  adapters: Adapter[];
  cuda: boolean;
  rocm: boolean;
  vulkan: boolean;
}

export type Install = { state: "missing" } | { state: "downloading"; percent: number } | { state: "ready" } | { state: "failed"; message: string };

export interface SpeechItem {
  id: string;
  label: string;
  kind: "runtime" | "voice" | "recognizer";
  engine: "piper" | "kokoro" | "parakeet" | "onnx";
  size: number;
  license: string;
  gender: string;
  quality: string;
  experimental: boolean;
  install: Install;
}

export interface BenchRun {
  item: string;
  device: Device;
  ok: boolean;
  error: string | null;
  loadMs: number;
  firstMs: number;
  rtf: number;
  peakMb: number;
}

export interface SpeechStatus {
  prefs: SpeechPrefs;
  hardware: Hardware;
  runtime: { label: string; loaded: boolean; error: string | null; directml: string | null; phonemizer: boolean };
  items: SpeechItem[];
  bench: { key: string; at: number; runs: BenchRun[] } | null;
  benchStale: boolean;
  benchmarking: boolean;
  directmlBlocked: string | null;
  placements: { item: string; device: Device; reason: string }[];
  lastVoice: string | null;
  recognizer: string | null;
}

export interface BenchProgress {
  item?: string;
  device?: string;
  done: number;
  total: number;
}

/** Mirrors `Setup` in src-tauri/src/speech/setup.rs: what this PC should speak and listen with, and how far along it is. */
export interface SpeechSetup {
  /** NOVA can listen right now, one way or the other. */
  hears: boolean;
  /** The recognizer this PC should use. */
  hearing: "offline" | "windows";
  /** What is left to download for offline hearing; 0 once it is there. */
  hearingBytes: number;
  voice: string;
  voiceReady: boolean;
  voiceBytes: number;
  work: { state: "idle" } | { state: "loading"; percent: number } | { state: "done" } | { state: "failed"; message: string };
  /** A game or a video fills the screen: not the moment to open the microphone unasked. */
  covered: boolean;
}

export const SPEECH_EVENTS = { status: "speech://status", bench: "speech://bench", setup: "speech://setup" } as const;

/** What voice and recognition this PC should use. */
export const speechSetup = () => callNative<SpeechSetup>("speech_setup");
/** Gets it ready in the background: only the offline hearing, or "all" that is recommended here. */
export const prepareSpeech = (what: "hearing" | "all") => callNative<SpeechSetup>("speech_prepare", { what });
export const cancelSpeechPreparation = () => callNative<SpeechSetup>("speech_prepare_cancel");

export const speechStatus = () => callNative<SpeechStatus>("speech_status");
export const configureSpeech = (prefs: SpeechPrefs) => callNative<SpeechStatus>("speech_configure", { prefs });
export const installSpeech = (id: string) => callNative<SpeechStatus>("speech_install", { id });
export const removeSpeech = (id: string) => callNative<SpeechStatus>("speech_remove", { id });
export const benchmarkSpeech = () => callNative<void>("speech_benchmark");

export function deviceLabel(device: Device): string {
  if (device.kind === "directMl") return `Grafikkarte · ${device.name}`;
  return `Prozessor · ${device.threads} ${device.threads === 1 ? "Thread" : "Threads"}`;
}

export function formatBytes(bytes: number): string {
  if (bytes >= 1 << 30) return `${decimalDe(bytes / (1 << 30))} GB`;
  if (bytes >= 1 << 20) return `${Math.round(bytes / (1 << 20))} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

const SPEECH_KEY = ["speech", "status"] as const;

/** NOVA's speech engines: status (kept current by events) and actions. */
export function useSpeech() {
  const client = useQueryClient();
  const query = useQuery({ queryKey: SPEECH_KEY, queryFn: speechStatus, enabled: isDesktop() });
  const [progress, setProgress] = useState<BenchProgress | null>(null);
  useEffect(() => {
    if (!isDesktop()) return;
    const stops = [
      listen<SpeechStatus>(SPEECH_EVENTS.status, (event) => {
        client.setQueryData(SPEECH_KEY, event.payload);
        if (!event.payload.benchmarking) setProgress(null);
      }),
      listen<BenchProgress>(SPEECH_EVENTS.bench, (event) => setProgress(event.payload)),
    ];
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()));
  }, [client]);
  const apply = (next: SpeechStatus) => client.setQueryData(SPEECH_KEY, next);
  const configure = useMutation({ mutationFn: configureSpeech, onSuccess: apply, onError: (error) => notifyError("Die Sprach-Einstellungen ließen sich nicht speichern", error) });
  const install = useMutation({ mutationFn: installSpeech, onSuccess: apply, onError: (error) => notifyError("Der Download ließ sich nicht starten", error) });
  const remove = useMutation({ mutationFn: removeSpeech, onSuccess: apply, onError: (error) => notifyError("Das ließ sich nicht entfernen", error) });
  const benchmark = useMutation({ mutationFn: benchmarkSpeech, onError: (error) => notifyError("Die Messung ließ sich nicht starten", error) });
  const update = (patch: Partial<SpeechPrefs>) => {
    const current = query.data?.prefs;
    if (current) configure.mutate({ ...current, ...patch });
  };
  return { status: query.data, update, install: install.mutate, remove: remove.mutate, benchmark: () => benchmark.mutate(), progress };
}
