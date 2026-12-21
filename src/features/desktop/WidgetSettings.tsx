import { Trash2 } from "lucide-react";
import type { ReactNode } from "react";
import { WIDGET_ACCENTS } from "@/features/dock/widgets/WidgetTune";
import { configOf, desktopKind, SIZE_NAMES, STYLE_NAMES } from "./catalog";
import type { DesktopSize, DesktopStyle, DesktopWidget } from "./types";
import { FaceGlyph } from "./FaceGlyph";
import "./gallery.css";

const STYLES: readonly DesktopStyle[] = ["glass", "bare", "kiln"];

interface WidgetSettingsProps {
  widget: DesktopWidget;
  onStyle: (style: DesktopStyle) => void;
  onSize: (size: DesktopSize) => void;
  onConfig: (patch: Record<string, unknown>) => void;
  onRemove: () => void;
}

/** A row of choices, one of them taken. */
function Choices<T extends string>({ label, value, options, onChoose, className }: { label: string; value: T; options: readonly { value: T; label: string; picture?: ReactNode }[]; onChoose: (value: T) => void; className?: string }) {
  return (
    <div role="radiogroup" aria-label={label} className={className ?? "nd-choices"}>
      {options.map((option) => (
        <button key={option.value} type="button" role="radio" aria-checked={option.value === value} tabIndex={option.value === value ? 0 : -1} onClick={() => onChoose(option.value)}>
          {option.picture}
          <span>{option.label}</span>
        </button>
      ))}
    </div>
  );
}

/** What can be set about one widget on the desktop: its face, how it looks, its size and what it shows. */
export function WidgetSettings({ widget, onStyle, onSize, onConfig, onRemove }: WidgetSettingsProps) {
  const known = desktopKind(widget.kind);
  if (!known) return null;
  const config = configOf(widget);
  const options = (known.wall?.options ?? []).filter((option) => option.when?.(config) ?? true);
  const faces = options.find((option) => option.kind === "choice" && option.key === "face");
  const accent = typeof widget.config._accent === "string" ? widget.config._accent : null;
  return (
    <div className="nd-set">
      {faces?.kind === "choice" && (
        <Choices
          label={faces.label}
          className="nd-faces"
          value={String(config.face)}
          options={faces.options.map((face) => ({ ...face, picture: <FaceGlyph face={face.value} /> }))}
          onChoose={(face) => onConfig({ face })}
        />
      )}
      <div className="nd-set-row">
        <span>Fläche</span>
        <Choices label="Fläche" value={widget.style} options={STYLES.map((value) => ({ value, label: STYLE_NAMES[value] }))} onChoose={onStyle} />
      </div>
      <div className="nd-set-row">
        <span>Größe</span>
        <Choices label="Größe" value={widget.size} options={known.sizes.map((value) => ({ value, label: SIZE_NAMES[value] }))} onChoose={onSize} />
      </div>
      {options
        .filter((option) => option !== faces)
        .map((option) =>
          option.kind === "switch" ? (
            <div className="nd-set-row" key={option.key}>
              <span id={`nd-${widget.id}-${option.key}`}>{option.label}</span>
              <button type="button" role="switch" className="nd-switch" aria-checked={Boolean(config[option.key])} aria-labelledby={`nd-${widget.id}-${option.key}`} title={option.hint} onClick={() => onConfig({ [option.key]: !config[option.key] })}>
                <i />
              </button>
            </div>
          ) : (
            <div className="nd-set-row" key={option.key}>
              <span>{option.label}</span>
              <Choices label={option.label} value={String(config[option.key])} options={option.options} onChoose={(value) => onConfig({ [option.key]: value })} />
            </div>
          ),
        )}
      <div className="nd-set-row">
        <span>Farbe</span>
        <div role="radiogroup" aria-label="Farbe" className="nd-colors">
          {WIDGET_ACCENTS.map((color) => (
            <button
              key={color ?? "nova"}
              type="button"
              role="radio"
              aria-checked={accent === color}
              aria-label={color ? `Farbe ${color}` : "Deine Akzentfarbe"}
              title={color ? undefined : "Deine Akzentfarbe"}
              tabIndex={accent === color ? 0 : -1}
              data-own={color ? undefined : ""}
              style={color ? { background: color } : undefined}
              onClick={() => onConfig({ _accent: color })}
            />
          ))}
        </div>
      </div>
      <button type="button" className="nd-remove" onClick={onRemove}>
        <Trash2 size={14} aria-hidden /> Vom Desktop nehmen
      </button>
    </div>
  );
}
