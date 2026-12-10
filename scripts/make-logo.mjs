// Turns logo/Logo_v.png (black outer background) into transparent PNGs used by the app, with no external dependencies.
// Usage: node scripts/make-logo.mjs
// Outputs: logo/Logo_v_transparent.png, crates/archive-desktop/app-icon.png (1024), apps/desktop-ui/public/{logo,favicon}.png
// Afterwards run `tauri icon app-icon.png` inside crates/archive-desktop to regenerate crates/archive-desktop/icons.
import { deflateSync, inflateSync } from "node:zlib";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SRC = resolve(root, "logo/Logo_v.png");
const DARK = 40; // luma below this is treated as outer background
const ICON_SIZE = 1024;
const ICON_MARGIN = 0.03;

function crc32(buf) {
  let crc = 0xffffffff;
  for (let n = 0; n < buf.length; n++) {
    let c = (crc ^ buf[n]) & 0xff;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crc = (crc >>> 8) ^ c;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}

function decodePng(buf) {
  let pos = 8;
  let w = 0, h = 0, ct = 0;
  const idat = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const type = buf.toString("latin1", pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (type === "IHDR") {
      w = data.readUInt32BE(0); h = data.readUInt32BE(4); ct = data[9];
      if (data[8] !== 8 || data[12] !== 0 || (ct !== 2 && ct !== 6)) throw new Error("only 8-bit non-interlaced RGB/RGBA PNG is supported");
    } else if (type === "IDAT") idat.push(data);
    pos += 12 + len;
  }
  const bpp = ct === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = w * bpp;
  const out = Buffer.alloc(w * h * 4);
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)];
    const line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? line[i - bpp] : 0;
      const b = prev[i];
      const c = i >= bpp ? prev[i - bpp] : 0;
      let v = line[i];
      if (f === 1) v += a;
      else if (f === 2) v += b;
      else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) {
        const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      line[i] = v & 0xff;
    }
    for (let x = 0; x < w; x++) {
      const o = (y * w + x) * 4;
      out[o] = line[x * bpp]; out[o + 1] = line[x * bpp + 1]; out[o + 2] = line[x * bpp + 2];
      out[o + 3] = bpp === 4 ? line[x * bpp + 3] : 255;
    }
    prev = line;
  }
  return { w, h, px: out };
}

function encodePng({ w, h, px }) {
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) px.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const luma = (px, i) => (px[i] * 299 + px[i + 1] * 587 + px[i + 2] * 114) / 1000;

function removeBackground({ w, h, px }) {
  const outside = new Uint8Array(w * h);
  const stack = [];
  const push = (x, y) => {
    const p = y * w + x;
    if (!outside[p] && luma(px, p * 4) < DARK) { outside[p] = 1; stack.push(p); }
  };
  for (let x = 0; x < w; x++) { push(x, 0); push(x, h - 1); }
  for (let y = 0; y < h; y++) { push(0, y); push(w - 1, y); }
  while (stack.length) {
    const p = stack.pop();
    const x = p % w, y = (p / w) | 0;
    if (x > 0) push(x - 1, y);
    if (x < w - 1) push(x + 1, y);
    if (y > 0) push(x, y - 1);
    if (y < h - 1) push(x, y + 1);
  }
  // Anti-aliased edge: the fringe is white over black, so alpha is its brightness and the colour is white.
  const band = new Uint8Array(w * h);
  let frontier = [];
  for (let p = 0; p < w * h; p++) if (outside[p]) frontier.push(p);
  for (let step = 0; step < 3; step++) {
    const next = [];
    for (const p of frontier) {
      const x = p % w, y = (p / w) | 0;
      for (let dy = -1; dy <= 1; dy++)
        for (let dx = -1; dx <= 1; dx++) {
          const nx = x + dx, ny = y + dy;
          if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
          const q = ny * w + nx;
          if (!outside[q] && !band[q]) { band[q] = 1; next.push(q); }
        }
    }
    frontier = next;
  }
  const out = Buffer.from(px);
  for (let p = 0; p < w * h; p++) {
    const i = p * 4;
    if (outside[p]) { out[i] = out[i + 1] = out[i + 2] = out[i + 3] = 0; continue; }
    if (!band[p]) continue;
    const a = Math.min(1, luma(px, i) / 235);
    out[i] = out[i + 1] = out[i + 2] = 255;
    out[i + 3] = Math.round(a * 255);
  }
  return { w, h, px: out };
}

function bbox({ w, h, px }) {
  let x0 = w, y0 = h, x1 = -1, y1 = -1;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++)
      if (px[(y * w + x) * 4 + 3] > 8) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); }
  return { x0, y0, x1: x1 + 1, y1: y1 + 1 };
}

// Area-averaged resample of the rectangle (sx, sy, sw, sh) of `img` into a dw x dh image, using premultiplied alpha.
function resample(img, sx, sy, sw, sh, dw, dh) {
  const out = Buffer.alloc(dw * dh * 4);
  const fx = sw / dw, fy = sh / dh;
  for (let y = 0; y < dh; y++)
    for (let x = 0; x < dw; x++) {
      const xa = sx + x * fx, xb = xa + fx, ya = sy + y * fy, yb = ya + fy;
      let r = 0, g = 0, b = 0, a = 0, wt = 0;
      for (let yy = Math.floor(ya); yy < Math.ceil(yb); yy++)
        for (let xx = Math.floor(xa); xx < Math.ceil(xb); xx++) {
          if (xx < 0 || yy < 0 || xx >= img.w || yy >= img.h) continue;
          const cw = (Math.min(xx + 1, xb) - Math.max(xx, xa)) * (Math.min(yy + 1, yb) - Math.max(yy, ya));
          const i = (yy * img.w + xx) * 4;
          const al = img.px[i + 3] / 255;
          r += img.px[i] * al * cw; g += img.px[i + 1] * al * cw; b += img.px[i + 2] * al * cw; a += al * cw; wt += cw;
        }
      const o = (y * dw + x) * 4;
      if (a > 0) { out[o] = Math.round(r / a); out[o + 1] = Math.round(g / a); out[o + 2] = Math.round(b / a); }
      out[o + 3] = wt > 0 ? Math.round((a / wt) * 255) : 0;
    }
  return { w: dw, h: dh, px: out };
}

function write(path, img) {
  mkdirSync(dirname(path), { recursive: true });
  const png = encodePng(img);
  writeFileSync(path, png);
  console.log("wrote", path, `${img.w}x${img.h}`, png.length, "bytes");
}

const transparent = removeBackground(decodePng(readFileSync(SRC)));
const bb = bbox(transparent);
const cw = bb.x1 - bb.x0, ch = bb.y1 - bb.y0;
write(resolve(root, "logo/Logo_v_transparent.png"), resample(transparent, bb.x0, bb.y0, cw, ch, cw, ch));

// Square canvas: keep the aspect ratio, centre the artwork and leave a small margin.
function square(size) {
  const inner = size * (1 - 2 * ICON_MARGIN);
  const k = inner / Math.max(cw, ch);
  const dw = Math.round(cw * k), dh = Math.round(ch * k);
  const art = resample(transparent, bb.x0, bb.y0, cw, ch, dw, dh);
  const px = Buffer.alloc(size * size * 4);
  const ox = Math.round((size - dw) / 2), oy = Math.round((size - dh) / 2);
  for (let y = 0; y < dh; y++) art.px.copy(px, ((y + oy) * size + ox) * 4, y * dw * 4, (y + 1) * dw * 4);
  return { w: size, h: size, px };
}

const icon = square(ICON_SIZE);
write(resolve(root, "crates/archive-desktop/app-icon.png"), icon);
write(resolve(root, "apps/desktop-ui/public/logo.png"), resample(icon, 0, 0, ICON_SIZE, ICON_SIZE, 256, 256));
write(resolve(root, "apps/desktop-ui/public/favicon.png"), resample(icon, 0, 0, ICON_SIZE, ICON_SIZE, 64, 64));
