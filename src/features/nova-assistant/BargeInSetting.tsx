import { useQuery } from "@tanstack/react-query";
import { SegmentedControl, SettingLine } from "@/components/settings-kit";
import { Switch } from "@/components/ui/Switch";
import { isDesktop } from "@/lib/native";
import type { AgentPrefs, BargeIn } from "./types";
import { outputDevice } from "./wake";

const MODES = [
  { value: "headphones", label: "Mit Kopfhörern" },
  { value: "always", label: "Immer" },
  { value: "off", label: "Aus" },
] as const satisfies readonly { value: BargeIn; label: string }[];

/** Whether NOVA hears the user over its own voice on this output, and why. */
export function bargeHint(mode: BargeIn, device: { name: string; headphones: boolean } | null, worn: readonly string[]): string {
  if (mode === "off") return "NOVA redet aus. Mit „Stopp“ in der Island unterbrichst du es trotzdem.";
  if (!device) return "Welches Gerät gerade spielt, sieht NOVA erst in der App.";
  const wornHere = device.headphones || worn.includes(device.name);
  if (wornHere) return `Ton geht an ${device.name}: Kopfhörer. Du kannst NOVA einfach ins Wort fallen.`;
  return mode === "always"
    ? `Ton geht an ${device.name}: Lautsprecher. NOVA hört nur auf eine Stimme, die deutlich lauter ist als seine eigene.`
    : `Ton geht an ${device.name}: Lautsprecher. Hier würde NOVA sich selbst hören, deshalb hört es beim Sprechen nicht zu.`;
}

/** Settings → NOVA → Stimme: talking over NOVA. */
export function BargeInSetting({ prefs, update }: { prefs: AgentPrefs | undefined; update: (patch: Partial<AgentPrefs>) => void }) {
  const device = useQuery({ queryKey: ["wake", "output-device"], queryFn: outputDevice, enabled: isDesktop(), refetchInterval: 4_000 });
  const mode: BargeIn = prefs?.bargeIn ?? "headphones";
  const worn = prefs?.wornOutputs ?? [];
  const now = device.data ?? null;
  const markedWorn = now !== null && worn.includes(now.name);
  const setWorn = (on: boolean) => {
    if (!now) return;
    update({ wornOutputs: on ? [...worn.filter((name) => name !== now.name), now.name] : worn.filter((name) => name !== now.name) });
  };
  return (
    <>
      <SettingLine label="Ins Wort fallen" description={`Redest du, während NOVA spricht, verstummt es sofort und hört zu. ${bargeHint(mode, now, worn)}`} stacked>
        <SegmentedControl label="Ins Wort fallen" value={mode} options={MODES} onChange={(bargeIn) => update({ bargeIn })} />
      </SettingLine>
      {mode !== "off" && now && !now.headphones && (
        <SettingLine
          label="Daran hängen Kopfhörer"
          description={`Windows meldet „${now.name}“ als Lautsprecher. Steckt dort ein Kopfhörer, etwa am Mikrofon, sag es NOVA: Es merkt sich das für dieses Gerät.`}
        >
          <Switch label="Daran hängen Kopfhörer" checked={markedWorn} disabled={!prefs} onChange={setWorn} />
        </SettingLine>
      )}
    </>
  );
}
