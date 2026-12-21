import { listen as listenTo } from "@tauri-apps/api/event";
import { create } from "zustand";
import { cancelSpeechPreparation, prepareSpeech, SPEECH_EVENTS, type SpeechSetup } from "./speech/api";

/**
 * NOVA's offline hearing being downloaded because the user asked for it in the island. The
 * download itself runs in Rust (speech/setup.rs) and goes on whatever this page does; here
 * is only what the island shows of it, and that NOVA listens once it is there.
 */
interface HearingState {
  /** 0–99 while it loads; null: nothing is being loaded. */
  percent: number | null;
  /** The user is waiting for it: it stays on screen, and NOVA listens when it is done. */
  wanted: boolean;
  /** Why it didn't work out, for the user as it is. */
  failed: string | null;
  /** What is (still) to be downloaded, for the next try. */
  bytes: number;
}

export const useHearing = create<HearingState>()(() => ({ percent: null, wanted: false, failed: null, bytes: 0 }));

const DIDNT_START = "Der Download ließ sich nicht starten. Versuch es noch mal.";

/** What to do once it is there. */
let onReady: (setup: SpeechSetup) => void = () => {};

/** Takes over what Rust says about it. */
export function hearSetup(setup: SpeechSetup): void {
  const { wanted } = useHearing.getState();
  const bytes = setup.hearingBytes || useHearing.getState().bytes;
  switch (setup.work.state) {
    case "loading":
      useHearing.setState({ percent: setup.work.percent, failed: null, bytes });
      return;
    case "failed":
      // Nobody is waiting: the next try to speak offers it again.
      useHearing.setState({ percent: null, wanted: false, failed: wanted ? setup.work.message : null, bytes });
      return;
    case "done":
      useHearing.setState({ percent: null, wanted: false, failed: null, bytes });
      if (wanted && setup.hearingBytes === 0) onReady(setup);
      return;
    case "idle":
      useHearing.setState({ percent: null, wanted: false, bytes });
  }
}

/** Starts the download (or joins one already running) and keeps it on screen. */
export async function loadHearing(): Promise<void> {
  useHearing.setState((now) => ({ percent: now.percent ?? 0, wanted: true, failed: null }));
  try {
    hearSetup(await prepareSpeech("hearing"));
  } catch (error) {
    console.warn("NOVA speech_prepare:", error);
    useHearing.setState({ percent: null, wanted: false, failed: DIDNT_START });
  }
}

/** NOVA was asked to listen while it is still loading: back on screen instead of offering it again. */
export function awaitHearing(): boolean {
  if (useHearing.getState().percent === null) return false;
  useHearing.setState({ wanted: true });
  return true;
}

/** The user doesn't wait for it any more: it goes on in the background, and NOVA won't listen by itself. */
export function leaveHearing(): void {
  useHearing.setState({ wanted: false, failed: null });
}

export async function cancelHearing(): Promise<void> {
  useHearing.setState({ percent: null, wanted: false, failed: null });
  await cancelSpeechPreparation().catch((error: unknown) => console.warn("NOVA speech_prepare_cancel:", error));
}

/** Follows the download; `ready` runs when it is there and the user waited for it. Returns the unsubscribe function. */
export function watchHearing(ready: (setup: SpeechSetup) => void): () => void {
  onReady = ready;
  const stop = listenTo<SpeechSetup>(SPEECH_EVENTS.setup, ({ payload }) => hearSetup(payload));
  return () => {
    if (onReady === ready) onReady = () => {};
    void stop.then((unlisten) => unlisten()).catch(() => {});
  };
}
