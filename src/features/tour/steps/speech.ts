import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { cancelSpeechPreparation, prepareSpeech, SPEECH_EVENTS, type SpeechSetup, speechSetup } from "@/features/nova-assistant/speech/api";
import { ASSISTANT_EVENTS } from "@/features/nova-assistant/types";
import { WAKE_STATUS_KEY } from "@/features/nova-assistant/WakeSettings";
import { configureWake, type Heard, testWake, type WakePrefs, type WakeStatus, wakeStatus } from "@/features/nova-assistant/wake";
import { isDesktop } from "@/lib/native";

const SETUP_KEY = ["speech", "setup"] as const;

/** NOVA's own voice and hearing: what is missing, and getting it in the background. */
export function useSpeechSetup() {
  const desktop = isDesktop();
  const client = useQueryClient();
  const { data, isError, refetch } = useQuery({ queryKey: SETUP_KEY, queryFn: speechSetup, enabled: desktop });
  useEffect(() => {
    if (!desktop) return;
    const stop = listen<SpeechSetup>(SPEECH_EVENTS.setup, ({ payload }) => client.setQueryData(SETUP_KEY, payload));
    return () => void stop.then((unlisten) => unlisten()).catch(() => {});
  }, [client, desktop]);
  const change = useMutation({
    mutationFn: (load: boolean) => (load ? prepareSpeech("all") : cancelSpeechPreparation()),
    onSuccess: (setup) => client.setQueryData(SETUP_KEY, setup),
  });
  /** What "all" would load here: the big recognizer only where this PC should use it. */
  const bytes = data ? (data.hearing === "offline" ? data.hearingBytes : 0) + data.voiceBytes : 0;
  return { setup: data, unknown: isError, bytes, failed: change.isError, asking: change.isPending, load: () => change.mutate(true), cancel: () => change.mutate(false), retry: () => void refetch() };
}

/** "Hey NOVA", on or off. */
export function useHeyNova() {
  const desktop = isDesktop();
  const client = useQueryClient();
  const { data: status, isError } = useQuery({ queryKey: WAKE_STATUS_KEY, queryFn: wakeStatus, enabled: desktop });
  useEffect(() => {
    if (!desktop) return;
    const stop = listen<WakeStatus>(ASSISTANT_EVENTS.wakeStatus, ({ payload }) => client.setQueryData(WAKE_STATUS_KEY, payload));
    return () => void stop.then((unlisten) => unlisten()).catch(() => {});
  }, [client, desktop]);
  const change = useMutation({
    mutationFn: async (patch: Partial<WakePrefs>) => configureWake({ ...(await wakeStatus()).prefs, ...patch }),
    onSuccess: (next) => client.setQueryData(WAKE_STATUS_KEY, next),
  });
  return {
    status,
    on: change.isPending ? (change.variables.phrase ?? false) : (status?.prefs.phrase ?? false),
    ready: status !== undefined && !change.isPending,
    failed: change.isError || isError,
    set: (phrase: boolean) => change.mutate({ phrase }),
  };
}

/** How many moments of the microphone's level are on screen. */
export const MOMENTS = 48;
const SILENCE: readonly number[] = Array.from({ length: MOMENTS }, () => 0);
/** Above this it is a voice or a noise, not a quiet room. */
const AUDIBLE = 0.1;
/** Nothing heard for this long: probably the wrong microphone (ms). */
const TOO_QUIET_MS = 6000;
/** The rest of "…, wie spät ist es?" is still being said when the name is recognized (ms). */
const LET_FINISH_MS = 1300;

/**
 * Trying the microphone: it opens on a click and closes by itself, nothing is kept. `called`
 * runs a moment after "Hey NOVA" was heard.
 */
export function useMicrophone(called: () => void) {
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const [levels, setLevels] = useState(SILENCE);
  /** It moved: the microphone works. */
  const [audible, setAudible] = useState(false);
  const [quiet, setQuiet] = useState(false);
  const [understood, setUnderstood] = useState<string | null>(null);
  const [greeted, setGreeted] = useState(false);
  const [failed, setFailed] = useState(false);
  const status = client.getQueryData<WakeStatus>(WAKE_STATUS_KEY);
  const latest = useRef(called);
  useEffect(() => {
    latest.current = called;
  });

  const stop = () => {
    setOpen(false);
    setLevels(SILENCE);
    void testWake(false).catch(() => {});
  };
  const start = () => {
    setAudible(false);
    setQuiet(false);
    setUnderstood(null);
    setGreeted(false);
    setFailed(false);
    setOpen(true);
    testWake(true).then(
      (next) => client.setQueryData(WAKE_STATUS_KEY, next),
      () => {
        setOpen(false);
        setFailed(true);
      },
    );
  };

  useEffect(() => {
    if (!open) return;
    let answer: ReturnType<typeof setTimeout> | undefined;
    const heard = listen<Heard>(ASSISTANT_EVENTS.wakeHeard, ({ payload }) => {
      if (payload.kind === "level") {
        const level = Math.min(1, Math.sqrt(Math.max(0, payload.value)));
        setLevels((now) => [...now.slice(1), level]);
        if (level > AUDIBLE) {
          setAudible(true);
          setQuiet(false);
        }
      } else if (payload.kind === "phrase" && !answer) {
        if (!payload.accepted) return setUnderstood(payload.text.trim() || null);
        setGreeted(true);
        answer = setTimeout(() => {
          stop();
          latest.current();
        }, LET_FINISH_MS);
      }
    });
    return () => {
      clearTimeout(answer);
      void heard.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [open]);

  useEffect(() => {
    if (!open || audible) return;
    const timer = setTimeout(() => setQuiet(true), TOO_QUIET_MS);
    return () => clearTimeout(timer);
  }, [open, audible]);

  // NOVA ends a try by itself after two minutes.
  const running = status?.testing ?? false;
  const ran = useRef(false);
  useEffect(() => {
    if (open && ran.current && !running) setOpen(false);
    ran.current = open && running;
  }, [open, running]);

  // Leaving the step closes the microphone.
  const opened = useRef(false);
  useEffect(() => {
    opened.current = open;
  }, [open]);
  useEffect(
    () => () => {
      if (opened.current) void testWake(false).catch(() => {});
    },
    [],
  );

  return { open, levels, audible, quiet, understood, greeted, failed, start, stop };
}
