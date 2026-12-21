const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB", "PB"] as const;

/** A number the German way, always with the same count of decimals: "4,20". */
export function decimalDe(value: number, fractionDigits = 1): string {
  return value.toFixed(fractionDigits).replace(".", ",");
}

/** Binary (1024-based) sizes, labelled the way Windows Explorer labels them: "1,5 KB", "8,0 GB". */
export function formatBytes(bytes: number, fractionDigits = 1): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "—";
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < BYTE_UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  const digits = unit === 0 ? 0 : fractionDigits;
  return `${decimalDe(value, digits)} ${BYTE_UNITS[unit]}`;
}

export function formatPercent(value: number, fractionDigits = 0): string {
  if (!Number.isFinite(value)) return "—";
  return `${decimalDe(value, fractionDigits)} %`;
}

export function ratioPercent(part: number, total: number): number {
  if (!Number.isFinite(part) || !Number.isFinite(total) || total <= 0) return 0;
  return Math.min(100, Math.max(0, (part / total) * 100));
}

/** "3 T 4 h", "5 h 12 min", "8 min". */
export function formatUptime(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds < 0) return "—";
  const days = Math.floor(totalSeconds / 86_400);
  const hours = Math.floor((totalSeconds % 86_400) / 3_600);
  const minutes = Math.floor((totalSeconds % 3_600) / 60);
  if (days > 0) return `${days} T ${hours} h`;
  if (hours > 0) return `${hours} h ${minutes} min`;
  return `${minutes} min`;
}

/** Network throughput in bits per second, as Windows Task Manager shows it. */
export function formatBitRate(bytesPerSecond: number): string {
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond < 0) return "—";
  const bits = bytesPerSecond * 8;
  if (bits >= 1e9) return `${decimalDe(bits / 1e9)} Gbit/s`;
  if (bits >= 1e6) return `${decimalDe(bits / 1e6)} Mbit/s`;
  if (bits >= 1e3) return `${(bits / 1e3).toFixed(0)} kbit/s`;
  return `${Math.round(bits)} bit/s`;
}

export function formatFrequency(mhz: number): string {
  if (!Number.isFinite(mhz) || mhz <= 0) return "—";
  return mhz >= 1000 ? `${decimalDe(mhz / 1000, 2)} GHz` : `${mhz} MHz`;
}

/** Strips trademark noise from CPU brand strings: "Intel(R) Core(TM) i3-6006U CPU @ 2.00GHz" → "Intel Core i3-6006U". */
export function prettifyCpuBrand(brand: string): string {
  return brand
    .replace(/\((R|TM|C)\)/gi, "")
    .replace(/\s+CPU\b/i, "")
    .replace(/\s*@.*$/, "")
    .replace(/\s+/g, " ")
    .trim();
}

/** Sizes without an empty decimal: "17,2 GB", "32 GB". */
export function formatBytesDe(bytes: number, fractionDigits = 1): string {
  return formatBytes(bytes, fractionDigits).replace(/,0+ /, " ");
}

/** A clock speed without an empty decimal: "3,6 GHz", "800 MHz". */
export function formatFrequencyDe(mhz: number): string {
  if (!Number.isFinite(mhz) || mhz <= 0) return "—";
  return mhz >= 1000 ? `${decimalDe(mhz / 1000).replace(",0", "")} GHz` : `${Math.round(mhz)} MHz`;
}
