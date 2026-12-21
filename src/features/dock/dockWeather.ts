import { Cloud, CloudDrizzle, CloudFog, CloudLightning, CloudMoon, CloudRain, CloudSnow, CloudSun, type LucideIcon, Moon, Sun } from "lucide-react";

/** A WMO weather code (Open-Meteo) as the dock says it, in German, with its symbol. */
export function describeDockWeather(code: number, isDay = true): { label: string; icon: LucideIcon } {
  if (code === 0) return { label: "Klar", icon: isDay ? Sun : Moon };
  if (code === 1) return { label: "Überwiegend klar", icon: isDay ? Sun : Moon };
  if (code === 2) return { label: "Teils bewölkt", icon: isDay ? CloudSun : CloudMoon };
  if (code === 3) return { label: "Bedeckt", icon: Cloud };
  if (code === 45 || code === 48) return { label: "Nebel", icon: CloudFog };
  if (code >= 51 && code <= 57) return { label: "Nieselregen", icon: CloudDrizzle };
  if ((code >= 61 && code <= 67) || (code >= 80 && code <= 82)) return { label: code >= 80 ? "Regenschauer" : "Regen", icon: CloudRain };
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return { label: "Schnee", icon: CloudSnow };
  if (code >= 95) return { label: "Gewitter", icon: CloudLightning };
  return { label: "Wetter", icon: Cloud };
}
