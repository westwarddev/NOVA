import { useQuery } from "@tanstack/react-query";
import { Flame, Power, Utensils } from "lucide-react";
import { type CSSProperties, useEffect, useState } from "react";
import type { ProcessList } from "@/features/system/api";
import { formatBytesDe } from "@/lib/format";
import { callNative, isDesktop } from "@/lib/native";
import { useDockApps } from "../../context";
import { CardHead, loadColor, Ring, TileBox } from "../../kit";
import { defineWidget, type DockWidgetProps } from "../../types";
import { canEnd, type EndReport, endText, groupPrograms, type ProgramLoad, topPrograms } from "../system";
import "./procs-ramhogs.css";

type By = "cpu" | "memory";

interface SeenProcesses extends ProcessList {
  /** When the list was read: Rust ends only what started before. */
  seenAt: number;
}

const SAMPLE: SeenProcesses = {
  measuring: false,
  seenAt: 0,
  processes: [
    { pid: 101, name: "chrome.exe", cpu: 7.4, memory: 1_420_000_000 },
    { pid: 102, name: "chrome.exe", cpu: 3.1, memory: 810_000_000 },
    { pid: 201, name: "Code.exe", cpu: 4.6, memory: 940_000_000 },
    { pid: 301, name: "Spotify.exe", cpu: 1.2, memory: 380_000_000 },
    { pid: 401, name: "Discord.exe", cpu: 0.8, memory: 520_000_000 },
    { pid: 501, name: "Steam.exe", cpu: 0.4, memory: 260_000_000 },
    { pid: 601, name: "Photoshop.exe", cpu: 2.2, memory: 2_100_000_000 },
  ],
};

/** The same list the system widgets read (one shared answer), here every 5 s in the bar, faster in the card. */
function useProcesses(preview: boolean, every: number) {
  const query = useQuery({
    queryKey: ["dock", "processes"],
    queryFn: async (): Promise<SeenProcesses> => ({ ...(await callNative<ProcessList>("system_processes")), seenAt: Date.now() }),
    enabled: !preview && isDesktop(),
    // The first answer has no CPU shares yet (they need two readings): the second comes soon.
    refetchInterval: (q) => (q.state.data?.measuring ? 900 : every),
    retry: false,
  });
  return { data: preview ? SAMPLE : query.data, error: !preview && query.isError, refetch: query.refetch };
}

const cpuText = (cpu: number) => `${cpu < 10 ? cpu.toFixed(1).replace(".", ",") : Math.round(cpu)} %`;
const valueText = (program: ProgramLoad, by: By) => (by === "cpu" ? cpuText(program.cpu) : formatBytesDe(program.memory));
const valueOf = (program: ProgramLoad, by: By) => (by === "cpu" ? program.cpu : program.memory);
const barColor = (program: ProgramLoad, by: By) => (by === "cpu" ? loadColor(program.cpu * 2) : "#a78bfa");

function Mark({ program }: { program: ProgramLoad }) {
  const apps = useDockApps();
  const label = program.label.toLowerCase();
  const app = apps.find((a) => typeof a.icon === "string" && (a.name.toLowerCase().includes(label) || label.includes(a.name.toLowerCase())));
  return <span className="pk-procs-ramhogs-mark">{app && typeof app.icon === "string" ? <img src={app.icon} alt="" draggable={false} /> : program.label.charAt(0)}</span>;
}

/** The programs behind the tile and the card. */
function useRanking(by: By, take: number, preview: boolean, every: number) {
  const list = useProcesses(preview, every);
  const data = list.data;
  const ready = data !== undefined && !(data.measuring && by === "cpu");
  const all = data ? groupPrograms(data.processes) : [];
  return { ...list, ready, programs: ready ? topPrograms(all, by, take) : [], total: all.reduce((sum, p) => sum + valueOf(p, by), 0) };
}

// ---------------------------------------------------------------------------
// Tile
// ---------------------------------------------------------------------------

function HogTile({ by, size, preview }: { by: By; size: DockWidgetProps["size"]; preview: boolean }) {
  const { programs, ready } = useRanking(by, 3, preview, 5000);
  const first = programs[0];
  const color = first ? barColor(first, by) : "var(--dock-accent)";
  // CPU: the ring is full at half the processor; memory: the first one's share of what all programs hold.
  const share = first ? (by === "cpu" ? first.cpu / 50 : first.memory / Math.max(1, programs.reduce((s, p) => s + p.memory, 0) * 1.6)) : 0;
  const short = first ? (by === "cpu" ? `${Math.round(first.cpu)}` : formatBytesDe(first.memory, 1).replace(" GB", "G").replace(" MB", "M")) : "–";
  return (
    <TileBox className="pk-procs-ramhogs-tile">
      <Ring value={ready ? share : 0} color={color} size={size === "s" ? 3 : 2.9}>
        {size === "s" ? <b className="nova-w-num nova-w-num-small">{ready ? short : "–"}</b> : by === "cpu" ? <Flame size="1.1em" /> : <Utensils size="1.1em" />}
      </Ring>
      {size !== "s" && (
        <span className="nova-w-stack">
          <b className="nova-w-big">{first && ready ? valueText(first, by) : "–"}</b>
          <span className="nova-w-small">{first && ready ? first.label : by === "cpu" ? "Top-Prozess" : "Speicherfresser"}</span>
        </span>
      )}
      {size === "l" && (
        <ul className="pk-procs-ramhogs-mini" aria-label={by === "cpu" ? "Prozesse mit der meisten CPU" : "Prozesse mit dem meisten Arbeitsspeicher"}>
          {programs.map((program) => (
            <li key={program.name}>
              <span>{program.label}</span>
              <b>{valueText(program, by)}</b>
            </li>
          ))}
        </ul>
      )}
    </TileBox>
  );
}

// ---------------------------------------------------------------------------
// Card: the list, and "Beenden" with a second click
// ---------------------------------------------------------------------------

function HogCard({ by, take, preview }: { by: By; take: number; preview: boolean }) {
  const { programs, ready, total, data, error, refetch } = useRanking(by, take, preview, 2500);
  const [sure, setSure] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [said, setSaid] = useState<{ text: string; ok: boolean } | null>(null);
  useEffect(() => {
    if (!sure) return;
    const timer = setTimeout(() => setSure(null), 4000);
    return () => clearTimeout(timer);
  }, [sure]);
  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => setSaid(null), 6000);
    return () => clearTimeout(timer);
  }, [said]);
  const top = Math.max(...programs.map((p) => valueOf(p, by)), by === "cpu" ? 5 : 200_000_000);
  const end = async (program: ProgramLoad) => {
    if (preview || !data) return;
    if (sure !== program.name) {
      setSure(program.name);
      return;
    }
    setBusy(program.name);
    try {
      const report = await callNative<EndReport>("dock_process_end", { pids: program.pids.slice(0, 128), name: program.name, seenAtMs: data.seenAt });
      setSaid(endText(program.label, report));
    } catch {
      setSaid({ text: `${program.label} ließ sich gerade nicht beenden.`, ok: false });
    }
    setBusy(null);
    setSure(null);
    void refetch();
  };
  return (
    <div className="nova-w-card pk-procs-ramhogs-card">
      <CardHead icon={by === "cpu" ? Flame : Utensils} title={by === "cpu" ? "Top-Prozesse" : "Speicherfresser"}>
        {ready && <span>{by === "cpu" ? `${cpuText(total)} gesamt` : `${formatBytesDe(total)} gesamt`}</span>}
      </CardHead>
      {!ready ? (
        <p className="pk-procs-ramhogs-note">{error ? "Die Programme lassen sich gerade nicht lesen." : by === "cpu" && data ? "NOVA misst kurz …" : "Einen Moment …"}</p>
      ) : (
        <ul className="pk-procs-ramhogs-list">
          {programs.map((program) => {
            const asking = sure === program.name;
            return (
              <li key={program.name} data-asking={asking || undefined}>
                <Mark program={program} />
                <span className="pk-procs-ramhogs-name">
                  <span>
                    {program.label}
                    {program.pids.length > 1 && <em>×{program.pids.length}</em>}
                  </span>
                  <i style={{ "--w": `${Math.max(3, (valueOf(program, by) / top) * 100).toFixed(1)}%`, "--c": barColor(program, by) } as CSSProperties} aria-hidden />
                </span>
                <b>{valueText(program, by)}</b>
                {canEnd(program.name) ? (
                  <button type="button" className="pk-procs-ramhogs-end" data-asking={asking || undefined} disabled={busy !== null} aria-label={asking ? `${program.label} jetzt beenden` : `${program.label} beenden`} title={asking ? "Nochmal klicken zum Beenden" : "Beenden"} onClick={() => void end(program)}>
                    {busy === program.name ? "…" : asking ? "Sicher?" : <Power size={13} />}
                  </button>
                ) : (
                  <span className="pk-procs-ramhogs-end" aria-hidden />
                )}
              </li>
            );
          })}
        </ul>
      )}
      {said && (
        <p className="pk-procs-ramhogs-said" data-ok={said.ok || undefined} role="status">
          {said.text}
        </p>
      )}
      <p className="nova-w-foot">Beenden: zweimal klicken. Ungespeichertes geht verloren.</p>
    </div>
  );
}

export const procsWidget = defineWidget<Record<string, unknown>>({
  kind: "procs",
  name: "Top-Prozesse",
  description: "Die drei Programme mit der meisten CPU – mit Beenden-Knopf, der erst beim zweiten Klick zuschlägt.",
  category: "system",
  icon: Flame,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "prozesse programme cpu prozessor auslastung task manager taskmanager beenden schließen killen hängt ruckelt",
  cardWidth: 320,
  Tile: ({ size, preview }) => <HogTile by="cpu" size={size} preview={preview} />,
  Card: ({ preview }) => <HogCard by="cpu" take={6} preview={preview} />,
});

export const ramhogsWidget = defineWidget<Record<string, unknown>>({
  kind: "ramhogs",
  name: "Speicherfresser",
  description: "Welche Programme gerade am meisten Arbeitsspeicher brauchen – und weg damit, wenn sie nerven.",
  category: "system",
  icon: Utensils,
  sizes: ["s", "m", "l"],
  defaultSize: "m",
  defaults: {},
  keywords: "ram arbeitsspeicher speicher memory fresser programme prozesse beenden schließen voll task manager taskmanager",
  cardWidth: 320,
  Tile: ({ size, preview }) => <HogTile by="memory" size={size} preview={preview} />,
  Card: ({ preview }) => <HogCard by="memory" take={6} preview={preview} />,
});
