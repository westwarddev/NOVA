import { useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { ArrowRight, Mail as MailGlyph } from "lucide-react";
import { useEffect } from "react";
import type { Row, Trouble } from "@/features/mail/api";
import { called, shortDate } from "@/features/mail/words";
import { callNative, isDesktop } from "@/lib/native";
import { Btn, CardHead, TileBox } from "../kit";
import { useNow } from "../runtime";
import { defineWidget, type DockWidgetProps } from "../types";
import "./mail.css";

/** Mirrors `Widget` in src-tauri/src/mail/commands.rs. */
interface MailGlance {
  ready: boolean;
  unread: number;
  rows: Row[];
  troubles: Trouble[];
}

const KEY = ["dock", "mail"] as const;

const sample = (id: string, name: string, subject: string, ago: number, unread: boolean): Row => ({ id, account: "", from: { name, address: "" }, to: [], subject, snippet: "", date: Date.now() - ago * 60_000, unread, starred: false, answered: false, attachments: false, bulk: false });
const sampleGlance = (): MailGlance => ({ ready: true, unread: 2, rows: [sample("1", "Jana Hoffmann", "Termin am Freitag?", 12, true), sample("2", "Deutsche Bahn", "Deine Fahrkarte nach Hamburg", 95, true), sample("3", "Max Brandt", "Re: Render für das LEGO-Set", 1500, false)], troubles: [] });

/** The inboxes at a glance. NOVA asks the provider at most once a minute and not during a game. */
function useGlance(preview: boolean) {
  const client = useQueryClient();
  const live = !preview && isDesktop();
  useEffect(() => {
    if (!live) return;
    const stop = listen("mail://changed", () => void client.invalidateQueries({ queryKey: KEY }));
    return () => void stop.then((unlisten) => unlisten()).catch(() => {});
  }, [client, live]);
  const asked = useQuery({ queryKey: KEY, queryFn: () => callNative<MailGlance>("mail_widget"), enabled: live, refetchInterval: 180_000, staleTime: 30_000, retry: false });
  const glance = preview ? sampleGlance() : (asked.data ?? null);
  // With every mailbox silent the number would be a guess.
  const known = glance !== null && glance.ready && (glance.rows.length > 0 || glance.troubles.length === 0);
  return { glance, known, failed: asked.isError };
}

const inWords = (unread: number) => (unread === 0 ? "Alles gelesen" : unread === 1 ? "Eine neue Mail" : `${unread} neue Mails`);

function MailTile({ preview, size }: DockWidgetProps) {
  const { glance, known } = useGlance(preview);
  const unread = known && glance ? glance.unread : 0;
  const newest = known ? glance?.rows.find((row) => row.unread) : undefined;
  return (
    <TileBox className="nova-w-mail">
      <span className="nova-w-mail-glyph" data-new={unread > 0 || undefined}>
        <MailGlyph size="1.9em" strokeWidth={1.9} aria-hidden />
        {size === "s" && unread > 0 && <b>{unread > 99 ? "99+" : unread}</b>}
      </span>
      {size !== "s" && (
        <span className="nova-w-mail-words">
          <b>{!glance ? "Mail" : !glance.ready ? "Mail einrichten" : known ? inWords(unread) : "Nicht erreichbar"}</b>
          {newest && <span>{size === "l" ? `${called(newest.from)}: ${newest.subject || "(kein Betreff)"}` : called(newest.from)}</span>}
        </span>
      )}
    </TileBox>
  );
}

function MailCard({ preview, closeCard }: DockWidgetProps) {
  const { glance, known, failed } = useGlance(preview);
  const now = useNow(60_000, !preview);
  const open = (id: string | null) => {
    if (preview) return;
    void callNative("mail_show", { id }).catch(() => {});
    closeCard();
  };
  const trouble = glance?.troubles[0];
  return (
    <div className="nova-w-card">
      <CardHead icon={MailGlyph} title="Mail">
        {known && glance && glance.unread > 0 && <span>{glance.unread} ungelesen</span>}
      </CardHead>
      {!glance ? (
        <p className="nova-w-empty">{failed ? "Deine Mails sind gerade nicht zu erreichen." : "Einen Moment …"}</p>
      ) : !glance.ready ? (
        <p className="nova-w-empty">Verbinde dein Postfach einmal in NOVA, dann siehst du hier, was neu ist.</p>
      ) : (
        <>
          {glance.rows.length > 0 ? (
            <ul className="nova-w-mail-list">
              {glance.rows.map((row) => (
                <li key={row.id}>
                  <button type="button" data-unread={row.unread || undefined} onClick={() => open(row.id)}>
                    <span className="nova-w-mail-from">
                      <b>{called(row.from)}</b>
                      <time>{shortDate(row.date, new Date(now))}</time>
                    </span>
                    <span className="nova-w-mail-subject">{row.subject || "(kein Betreff)"}</span>
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            known && <p className="nova-w-empty">Dein Posteingang ist leer.</p>
          )}
          {trouble && (
            <p className="nova-w-empty">
              {trouble.address}: {trouble.text}
            </p>
          )}
        </>
      )}
      <Btn wide onClick={() => open(null)}>
        {glance && !glance.ready ? "Postfach verbinden" : "Alle Mails"}
        <ArrowRight size={14} aria-hidden />
      </Btn>
    </div>
  );
}

export const mailWidget = defineWidget({
  kind: "mail",
  name: "Mail",
  description: "Wie viele Mails ungelesen sind, und die neuesten drei",
  category: "work",
  icon: MailGlyph,
  sizes: ["s", "m", "l"],
  defaultSize: "s",
  defaults: {},
  keywords: "mail email e-mail post postfach posteingang gmail proton ungelesen nachrichten",
  cardWidth: 310,
  network: true,
  Tile: MailTile,
  Card: MailCard,
});
