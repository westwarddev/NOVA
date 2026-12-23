import { getVersion } from "@tauri-apps/api/app";
import { RefreshCw, Rocket } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect } from "react";
import { IconTile, UpdateIcon } from "@/components/icons";
import { Button } from "@/components/ui/Button";
import { notify } from "@/features/notifications/store";
import { useLiveState } from "@/features/nova-live/live";
import { trackEvent, useConsentPrompt } from "@/features/telemetry/api";
import { useTourHoldsUpdate } from "@/features/tour/store";
import { formatBytes } from "@/lib/format";
import { isDesktop } from "@/lib/native";
import { useSettings } from "@/stores/settings";
import { effectiveUpdateSource, useUpdates } from "./store";
import { announceUpdate } from "./WhatsNew";

/** Delay after launch before the automatic check, so startup stays fast. */
const STARTUP_CHECK_DELAY_MS = 6000;

/**
 * Runs once per launch (including launches by "Start with Windows"): announces
 * a completed update, then checks for a new one if automatic updates are on.
 */
export function useStartupUpdates(): void {
  useEffect(() => {
    if (!isDesktop()) return;
    void getVersion().then((version) => {
      const settings = useSettings.getState();
      if (settings.lastSeenVersion && settings.lastSeenVersion !== version) {
        trackEvent("update", version, 1);
        // The setup's short variant says it itself.
        if (!announceUpdate(settings.lastSeenVersion, version) && !settings.updateTour) {
          notify(`NOVA ist jetzt auf Version ${version}`, { kind: "success", body: `Vorher war es ${settings.lastSeenVersion}. Viel Spaß mit der neuen Version!` });
        }
      }
      if (settings.lastSeenVersion !== version) settings.setLastSeenVersion(version);
    });
    const timer = window.setTimeout(() => {
      if (useSettings.getState().autoUpdate && effectiveUpdateSource()) void useUpdates.getState().check({ automatic: true });
    }, STARTUP_CHECK_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, []);
}

export function UpdateBanner() {
  const { status, info, countdown, postponed, downloaded, total, error, installFailed, install, postpone, tick } = useUpdates();
  // The consent popup and the tour come first: no restart while someone is still in them.
  const consentOpen = useConsentPrompt((s) => s.open);
  const tourPending = useTourHoldsUpdate();
  const waiting = consentOpen || tourPending;
  // Neither while NOVA Live listens: it would be gone in the middle of a drawing or a dictation, and
  // stay off afterwards.
  const live = useLiveState().on;
  const visible = !waiting && !postponed && info !== null && (status === "available" || status === "downloading" || status === "installing" || (status === "error" && installFailed));

  useEffect(() => {
    if (countdown === null || status !== "available" || waiting || live) return;
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [countdown === null, status, tick, waiting, live]);

  const percent = total ? Math.min(100, (downloaded / total) * 100) : null;

  return (
    <AnimatePresence>
      {visible && info && (
        <motion.section
          role="status"
          aria-live="polite"
          aria-label="Update für NOVA"
          initial={{ opacity: 0, y: 24, scale: 0.97 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 24, scale: 0.97 }}
          transition={{ type: "spring", stiffness: 380, damping: 32 }}
          className="glass-strong fixed bottom-6 left-1/2 z-[55] flex w-[min(560px,calc(100vw-48px))] -translate-x-1/2 items-center gap-4 rounded-[24px] p-4 pl-5"
        >
          <IconTile icon={status === "available" ? Rocket : UpdateIcon} size={42} />
          <div className="min-w-0 flex-1">
            {status === "available" && (
              <>
                <p className="text-[14px] font-semibold text-fg">NOVA {info.version} ist da</p>
                <p className="mt-0.5 text-[12.5px] text-fg-muted">
                  {countdown === null
                    ? `Du hast ${info.currentVersion}. Beim Installieren startet NOVA kurz neu.`
                    : live
                      ? "Wird installiert, sobald NOVA Live aus ist. NOVA startet dabei kurz neu."
                      : `Wird in ${countdown} s installiert. NOVA schließt sich und öffnet sich von selbst wieder.`}
                </p>
                {info.notes && <p className="mt-1 line-clamp-1 text-[12px] text-fg-subtle">{info.notes.split("\n")[0]}</p>}
              </>
            )}
            {status === "downloading" && (
              <>
                <p className="text-[14px] font-semibold text-fg">NOVA {info.version} wird geladen …</p>
                <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-white/[0.1]" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent ?? undefined}>
                  <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${percent ?? 15}%` }} />
                </div>
                <p className="mt-1 text-[11.5px] text-fg-subtle tabular-nums">
                  {formatBytes(downloaded)}
                  {total ? ` von ${formatBytes(total)}` : ""} · vor dem Installieren wird die Signatur geprüft
                </p>
              </>
            )}
            {status === "installing" && (
              <>
                <p className="text-[14px] font-semibold text-fg">NOVA {info.version} wird installiert</p>
                <p className="mt-0.5 text-[12.5px] text-fg-muted">NOVA schließt sich jetzt und öffnet sich gleich wieder.</p>
              </>
            )}
            {status === "error" && (
              <>
                <p className="text-[14px] font-semibold text-danger">Das Update ließ sich nicht installieren</p>
                <p className="mt-0.5 line-clamp-2 text-[12px] text-fg-muted">{error}</p>
              </>
            )}
          </div>
          {status === "available" && (
            <div className="flex shrink-0 gap-1.5">
              <Button size="sm" variant="ghost" onClick={postpone}>
                Später
              </Button>
              <Button size="sm" variant="primary" onClick={() => void install()}>
                Jetzt aktualisieren
              </Button>
            </div>
          )}
          {status === "error" && (
            <Button size="sm" variant="secondary" icon={<RefreshCw size={13} />} onClick={() => void useUpdates.getState().check({ automatic: false })}>
              Nochmal versuchen
            </Button>
          )}
        </motion.section>
      )}
    </AnimatePresence>
  );
}
