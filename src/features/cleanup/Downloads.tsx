import { FolderOpen } from "lucide-react";
import { Button } from "@/components/ui/Button";
import { useKnownFolders } from "@/features/files/api";
import { notifyError } from "@/features/notifications/store";
import { callNative } from "@/lib/native";
import { age, size, type TidyFile, type TidyScan } from "./api";
import { Detail } from "./parts";

/** Files in Downloads: shown for the user to decide, never deleted from here. */
export function Downloads({ scan, onBack }: { scan: TidyScan; onBack: () => void }) {
  const folder = useKnownFolders().data?.find((entry) => entry.id === "downloads");
  const open = async () => {
    if (!folder) return;
    try {
      await callNative("files_open", { path: folder.path });
    } catch (error) {
      notifyError("Downloads ließ sich nicht öffnen", error);
    }
  };

  return (
    <Detail
      title="Downloads"
      description="Was dort auffällt. Diese Dateien fasst NOVA nicht an: Schau selbst nach, was davon weg kann."
      onBack={onBack}
      actions={
        folder && (
          <Button size="sm" icon={<FolderOpen size={14} aria-hidden />} onClick={() => void open()}>
            Downloads öffnen
          </Button>
        )
      }
    >
      <div className="grid grid-cols-1 gap-3 min-[1200px]:grid-cols-2">
        <FileCard
          title="Installationsdateien"
          hint="Nach dem Installieren braucht man sie nicht mehr."
          total={scan.installerBytes > 0 ? size(scan.installerBytes) : null}
          files={scan.installers}
          empty="Keine Installationsdateien in Downloads."
        />
        <FileCard title="Groß und lange unberührt" hint="Über 200 MB und seit 90 Tagen nicht angefasst." total={null} files={scan.largeOld} empty="Nichts Großes, das schon lange liegt." />
      </div>
    </Detail>
  );
}

function FileCard({ title, hint, total, files, empty }: { title: string; hint: string; total: string | null; files: TidyFile[]; empty: string }) {
  return (
    <div className="glass rounded-widget p-5">
      <div className="flex items-baseline justify-between gap-4">
        <h2 className="text-[14px] font-semibold text-fg">{title}</h2>
        {total && <span className="shrink-0 text-[13px] font-medium text-fg tabular-nums">{total}</span>}
      </div>
      <p className="mt-0.5 text-[12.5px] text-fg-muted">{hint}</p>
      {files.length > 0 ? (
        <ul className="mt-3 divide-y divide-line">
          {files.map((file) => (
            <li key={file.name} className="flex items-baseline gap-4 py-2 text-[12.5px]">
              <span className="min-w-0 flex-1 truncate text-fg" title={file.name}>
                {file.name}
              </span>
              <span className="shrink-0 text-fg-subtle">{age(file.daysOld)}</span>
              <span className="w-[68px] shrink-0 text-right text-fg-muted tabular-nums">{size(file.bytes)}</span>
            </li>
          ))}
        </ul>
      ) : (
        <p className="mt-4 text-[12.5px] text-fg-subtle">{empty}</p>
      )}
    </div>
  );
}
