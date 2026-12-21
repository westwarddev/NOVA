// What NOVA saw is a whole screenshot, megabytes of it. It stays here in the engine; the
// island gets a small one to show, and the whole one only when the user wants to copy it.

/** The small one fits in this (px): sharp on a screen at 200 %. */
const WIDTH = 320;
const HEIGHT = 180;

let last: { whole: string; small: string | null } | null = null;
const listeners = new Set<() => void>();

async function shrink(whole: string): Promise<string> {
  const image = new Image();
  image.src = whole;
  await image.decode();
  const scale = Math.min(1, WIDTH / image.naturalWidth, HEIGHT / image.naturalHeight);
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
  canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
  const context = canvas.getContext("2d");
  if (!context) throw new Error("no canvas");
  context.imageSmoothingQuality = "high";
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/jpeg", 0.78);
}

/** The small version, or null while it is being made (then `subscribe` says when it is there). */
export function smallPicture(whole: string): string | null {
  if (last?.whole !== whole) {
    const mine = { whole, small: null as string | null };
    last = mine;
    void shrink(whole).then(
      (small) => {
        mine.small = small;
        if (last === mine) for (const listener of listeners) listener();
      },
      // No picture then; the island says what it was and can still copy it.
      () => {},
    );
  }
  return last!.small;
}

export function wholePicture(): string | null {
  return last?.whole ?? null;
}

export function onPicture(listener: () => void): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}
