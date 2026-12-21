// Makes NOVA Companion's icons in assets/ from the artwork of NOVA on the PC
// (src-tauri/icons/app-icon-source.png), so both carry the same N. Plain Node, no image library.
//   node scripts/make-icon.mjs
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { deflateSync, inflateSync } from "node:zlib";

const SOURCE = new URL("../../src-tauri/icons/app-icon-source.png", import.meta.url);
const OUT = new URL("../assets/", import.meta.url);

/** The dark tile the N stands on. app.json names the same colour for the adaptive icon. */
const GROUND = [0, 1, 26];

// ---------------------------------------------------------------------------
// PNG in and out (8 bit RGBA, the only kind used here)
// ---------------------------------------------------------------------------

function decode(file) {
  const parts = [];
  let width = 0;
  let height = 0;
  for (let at = 8; at < file.length; ) {
    const length = file.readUInt32BE(at);
    const type = file.toString("ascii", at + 4, at + 8);
    const data = file.subarray(at + 8, at + 8 + length);
    if (type === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      if (data[8] !== 8 || data[9] !== 6 || data[12] !== 0) throw new Error("The artwork must be an 8 bit RGBA PNG without interlacing");
    }
    if (type === "IDAT") parts.push(data);
    at += length + 12;
  }
  const raw = inflateSync(Buffer.concat(parts));
  const row = width * 4;
  const pixels = Buffer.alloc(row * height);
  const paeth = (a, b, c) => {
    const p = a + b - c;
    const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
    return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
  };
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (row + 1)];
    for (let x = 0; x < row; x++) {
      const o = y * row + x;
      const left = x >= 4 ? pixels[o - 4] : 0;
      const up = y > 0 ? pixels[o - row] : 0;
      const corner = x >= 4 && y > 0 ? pixels[o - row - 4] : 0;
      const guess = [0, left, up, (left + up) >> 1, paeth(left, up, corner)][filter];
      pixels[o] = raw[y * (row + 1) + 1 + x] + guess;
    }
  }
  return { width, height, pixels };
}

const CRC = new Int32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c;
});
const crc32 = (buf) => {
  let c = -1;
  for (const b of buf) c = CRC[(c ^ b) & 255] ^ (c >>> 8);
  return (c ^ -1) >>> 0;
};
function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])));
  return Buffer.concat([head, data, crc]);
}
function encode(size, pixels) {
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) pixels.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header[8] = 8; // bit depth
  header[9] = 6; // RGBA
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", header), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}

// ---------------------------------------------------------------------------
// The N without its tile
// ---------------------------------------------------------------------------

/**
 * Lifts the N and its small star off the dark ground. Every edge pixel of the artwork is a
 * blend of both: its own colour comes from the nearest pixel well inside the shape, and how
 * far it lies between that and the ground is its opacity. No dark fringe stays on it.
 * Returns RGB and opacity (0 to 1) per pixel.
 */
function cutOut({ width, height, pixels }) {
  const count = width * height;
  const away = new Float32Array(count); // how far a pixel is from the ground's colour
  for (let i = 0; i < count; i++) away[i] = Math.max(...GROUND.map((g, c) => Math.abs(pixels[i * 4 + c] - g)));

  // Inside: clearly coloured, and so is everything up to 4 pixels away.
  const EDGE = 4;
  const REACH = 9;
  const solid = (x, y) => x >= 0 && y >= 0 && x < width && y < height && away[y * width + x] > 110;
  const inside = new Uint8Array(count);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      let all = true;
      for (let dy = -EDGE; dy <= EDGE && all; dy += 2) for (let dx = -EDGE; dx <= EDGE && all; dx += 2) all = solid(x + dx, y + dy);
      inside[y * width + x] = all ? 1 : 0;
    }

  const color = new Float32Array(count * 3);
  const alpha = new Float32Array(count);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      // The small star's tips are too fine to have an inside, but it is plain white.
      const star = x > 720 && y < 292;
      let own = star ? [255, 255, 255] : null;
      if (!star && inside[i]) {
        for (let c = 0; c < 3; c++) color[i * 3 + c] = pixels[i * 4 + c];
        alpha[i] = 1;
        continue;
      }
      if (away[i] < 6) continue;
      if (!own) {
        let nearest = REACH * REACH + 1;
        for (let dy = -REACH; dy <= REACH; dy++)
          for (let dx = -REACH; dx <= REACH; dx++) {
            const d = dx * dx + dy * dy;
            const j = i + dy * width + dx;
            if (d >= nearest || x + dx < 0 || x + dx >= width || y + dy < 0 || y + dy >= height || !inside[j]) continue;
            nearest = d;
            own = [pixels[j * 4], pixels[j * 4 + 1], pixels[j * 4 + 2]];
          }
      }
      if (!own) continue;
      let along = 0;
      let length = 0;
      for (let c = 0; c < 3; c++) {
        along += (pixels[i * 4 + c] - GROUND[c]) * (own[c] - GROUND[c]);
        length += (own[c] - GROUND[c]) ** 2;
      }
      alpha[i] = Math.min(1, Math.max(0, (along / length - 0.04) / 0.92));
      color.set(own, i * 3);
    }
  return { width, height, color, alpha };
}

/**
 * Draws the N around the middle of a square picture, `scale` times the artwork's size
 * (1 = as large as on NOVA's own tile). Each pixel is the average of the piece of artwork
 * under it, so small sizes stay smooth.
 */
function draw(mark, { size, scale, tile = false, mono = false }) {
  const out = Buffer.alloc(size * size * 4);
  const from = (v) => (v - size / 2) / scale + mark.width / 2;
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) {
      const [x0, x1, y0, y1] = [from(x), from(x + 1), from(y), from(y + 1)];
      const sum = [0, 0, 0];
      let covered = 0;
      let area = 0;
      for (let sy = Math.floor(y0); sy < y1; sy++)
        for (let sx = Math.floor(x0); sx < x1; sx++) {
          const part = (Math.min(x1, sx + 1) - Math.max(x0, sx)) * (Math.min(y1, sy + 1) - Math.max(y0, sy));
          area += part;
          if (sx < 0 || sy < 0 || sx >= mark.width || sy >= mark.height) continue;
          const i = sy * mark.width + sx;
          const a = mark.alpha[i] * part;
          if (!a) continue;
          covered += a;
          for (let c = 0; c < 3; c++) sum[c] += mark.color[i * 3 + c] * a;
        }
      const alpha = covered / area;
      const o = (y * size + x) * 4;
      for (let c = 0; c < 3; c++) {
        const own = mono ? 255 : covered ? sum[c] / covered : 0;
        out[o + c] = Math.round(tile ? own * alpha + GROUND[c] * (1 - alpha) : covered ? own : 0);
      }
      out[o + 3] = tile ? 255 : Math.round(alpha * 255);
    }
  return encode(size, out);
}

const mark = cutOut(decode(readFileSync(SOURCE)));
mkdirSync(OUT, { recursive: true });
const save = (name, options) => {
  writeFileSync(new URL(name, OUT), draw(mark, options));
  console.log(`assets/${name}`);
};

// The whole tile (iOS and the store): they round the corners themselves.
save("icon.png", { size: 1024, scale: 1, tile: true });
// Android's adaptive icon is 108 dp, of which a launcher shows 72 and never cuts into the
// middle circle of 66. At this size the N's outermost corners end inside that circle.
save("adaptive-icon.png", { size: 1024, scale: 0.55 });
// The same in one colour for Android 13's themed icons: the launcher paints it.
save("monochrome-icon.png", { size: 1024, scale: 0.55, mono: true });
// The first picture while the app starts: 288 dp at four pixels each, the middle circle of 192 is seen.
save("splash-icon.png", { size: 1152, scale: 0.6 });
// The status bar: 24 dp, white on nothing, as Android wants it.
save("notification-icon.png", { size: 96, scale: 0.112, mono: true });
