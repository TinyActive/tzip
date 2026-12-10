// Builds every logo-derived asset from the two source images in logo/, with no external dependencies.
//   logo/Logo_v.png  square mark (black outer background)  -> application / file-type / Explorer-menu icons
//   logo/Logo.png    wide logo (white outer background)    -> in-app logo, README banner, installer images
// Usage: node scripts/make-logo.mjs
// Outputs:
//   crates/archive-desktop/app-icon.png, crates/archive-desktop/icons/*  (png, ico, icns, Square*Logo, StoreLogo)
//   crates/archive-desktop/windows/*.bmp                                  (NSIS header/sidebar, WiX banner/dialog)
//   apps/desktop-ui/public/{logo-wide,logo,favicon}.png, logo/Logo_banner.png
import { deflateSync, inflateSync } from "node:zlib";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const P = (...p) => resolve(root, ...p);
const ICONS = P("crates/archive-desktop/icons");
const WINDOWS = P("crates/archive-desktop/windows");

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

// Makes the outer background (connected to the image border) transparent. The anti-aliased fringe is the
// artwork colour over the background colour, so its alpha is recovered from its brightness.
//   dark : black background, white artwork edge     light: white background, black artwork edge
function removeBackground({ w, h, px }, mode) {
  const dark = mode === "dark";
  const isBg = (p) => (dark ? luma(px, p * 4) < 40 : luma(px, p * 4) > 235);
  const outside = new Uint8Array(w * h);
  const stack = [];
  const push = (x, y) => {
    const p = y * w + x;
    if (!outside[p] && isBg(p)) { outside[p] = 1; stack.push(p); }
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
    const l = luma(px, i);
    const a = Math.min(1, (dark ? l : 255 - l) / 225);
    out[i] = out[i + 1] = out[i + 2] = dark ? 255 : 0;
    out[i + 3] = Math.round(a * 255);
  }
  return { w, h, px: out };
}

function bbox({ w, h, px }) {
  let x0 = w, y0 = h, x1 = -1, y1 = -1;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++)
      if (px[(y * w + x) * 4 + 3] > 8) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); }
  return { x0, y0, w: x1 + 1 - x0, h: y1 + 1 - y0 };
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

const crop = (img, bb) => ({ img, bb });
const full = (img) => crop(img, { x0: 0, y0: 0, w: img.w, h: img.h });
const scaled = ({ img, bb }, dw, dh) => resample(img, bb.x0, bb.y0, bb.w, bb.h, dw, dh);

function blit(dst, src, ox, oy) {
  for (let y = 0; y < src.h; y++) {
    const dy = y + oy;
    if (dy < 0 || dy >= dst.h) continue;
    for (let x = 0; x < src.w; x++) {
      const dx = x + ox;
      if (dx < 0 || dx >= dst.w) continue;
      const s = (y * src.w + x) * 4, d = (dy * dst.w + dx) * 4;
      const a = src.px[s + 3] / 255;
      for (let c = 0; c < 3; c++) dst.px[d + c] = Math.round(src.px[s + c] * a + dst.px[d + c] * (1 - a));
      dst.px[d + 3] = 255;
    }
  }
}

const blank = (w, h, fill = [255, 255, 255, 0]) => {
  const px = Buffer.alloc(w * h * 4);
  for (let i = 0; i < w * h; i++) px.set(fill, i * 4);
  return { w, h, px };
};

// Opaque white canvas with the artwork fitted into the box (bx, by, bw, bh) and centred (anchor "r" right-aligns).
function onWhite(w, h, art, [bx, by, bw, bh], anchor = "c") {
  const k = Math.min(bw / art.bb.w, bh / art.bb.h);
  const dw = Math.round(art.bb.w * k), dh = Math.round(art.bb.h * k);
  const canvas = blank(w, h, [255, 255, 255, 255]);
  blit(canvas, scaled(art, dw, dh), bx + (anchor === "r" ? bw - dw : Math.round((bw - dw) / 2)), by + Math.round((bh - dh) / 2));
  return canvas;
}

function bmp({ w, h, px }) {
  const stride = Math.ceil((w * 3) / 4) * 4;
  const data = Buffer.alloc(stride * h);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const s = (y * w + x) * 4, d = (h - 1 - y) * stride + x * 3;
      data[d] = px[s + 2]; data[d + 1] = px[s + 1]; data[d + 2] = px[s];
    }
  const head = Buffer.alloc(54);
  head.write("BM", 0);
  head.writeUInt32LE(54 + data.length, 2);
  head.writeUInt32LE(54, 10);
  head.writeUInt32LE(40, 14);
  head.writeInt32LE(w, 18);
  head.writeInt32LE(h, 22);
  head.writeUInt16LE(1, 26);
  head.writeUInt16LE(24, 28);
  head.writeUInt32LE(data.length, 34);
  head.writeInt32LE(2835, 38);
  head.writeInt32LE(2835, 42);
  return Buffer.concat([head, data]);
}

// ICO: 256 px frame as PNG, smaller frames as classic 32-bit DIB (understood by every resource compiler).
function dibFrame({ w, h, px }) {
  const head = Buffer.alloc(40);
  head.writeUInt32LE(40, 0);
  head.writeInt32LE(w, 4);
  head.writeInt32LE(h * 2, 8);
  head.writeUInt16LE(1, 12);
  head.writeUInt16LE(32, 14);
  const bits = Buffer.alloc(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      const s = (y * w + x) * 4, d = ((h - 1 - y) * w + x) * 4;
      bits[d] = px[s + 2]; bits[d + 1] = px[s + 1]; bits[d + 2] = px[s]; bits[d + 3] = px[s + 3];
    }
  const mask = Buffer.alloc(Math.ceil(w / 32) * 4 * h);
  return Buffer.concat([head, bits, mask]);
}

function ico(frames) {
  const head = Buffer.alloc(6 + 16 * frames.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(frames.length, 4);
  let offset = head.length;
  const blobs = frames.map((f, i) => {
    const data = f.w >= 256 ? encodePng(f) : dibFrame(f);
    const o = 6 + 16 * i;
    head[o] = f.w >= 256 ? 0 : f.w; head[o + 1] = f.h >= 256 ? 0 : f.h;
    head.writeUInt16LE(1, o + 4);
    head.writeUInt16LE(32, o + 6);
    head.writeUInt32LE(data.length, o + 8);
    head.writeUInt32LE(offset, o + 12);
    offset += data.length;
    return data;
  });
  return Buffer.concat([head, ...blobs]);
}

function icns(entries) {
  const parts = entries.map(([type, img]) => {
    const png = encodePng(img);
    const head = Buffer.alloc(8);
    head.write(type, 0, "latin1");
    head.writeUInt32BE(png.length + 8, 4);
    return Buffer.concat([head, png]);
  });
  const total = 8 + parts.reduce((n, p) => n + p.length, 0);
  const head = Buffer.alloc(8);
  head.write("icns", 0, "latin1");
  head.writeUInt32BE(total, 4);
  return Buffer.concat([head, ...parts]);
}

function roundedPlate(art, contentW, pad, radius) {
  const ch = Math.round((contentW * art.bb.h) / art.bb.w);
  const w = contentW + 2 * pad, h = ch + 2 * pad;
  const canvas = blank(w, h, [255, 255, 255, 255]);
  blit(canvas, scaled(art, contentW, ch), pad, pad);
  const SS = 4;
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) {
      let hit = 0;
      for (let sy = 0; sy < SS; sy++)
        for (let sx = 0; sx < SS; sx++) {
          const fx = x + (sx + 0.5) / SS, fy = y + (sy + 0.5) / SS;
          const cx = Math.min(Math.max(fx, radius), w - radius), cy = Math.min(Math.max(fy, radius), h - radius);
          if ((fx - cx) ** 2 + (fy - cy) ** 2 <= radius * radius) hit++;
        }
      canvas.px[(y * w + x) * 4 + 3] = Math.round((hit / (SS * SS)) * 255);
    }
  return canvas;
}

function write(path, data) {
  mkdirSync(dirname(path), { recursive: true });
  const buf = Buffer.isBuffer(data) ? data : encodePng(data);
  writeFileSync(path, buf);
  console.log("wrote", path.replace(root, "").replace(/^[\\/]/, ""), buf.length, "bytes");
}

// ---- square mark: application, file-type and Explorer-menu icons -------------------------------------------
const squareSrc = removeBackground(decodePng(readFileSync(P("logo/Logo_v.png"))), "dark");
const tile = crop(squareSrc, bbox(squareSrc));

// The artwork is slightly wider than tall; it is stretched to a true square so it fills the icon like other apps.
function square(size, margin = 0) {
  const inner = Math.max(1, Math.round(size * (1 - 2 * margin)));
  const canvas = blank(size, size, [0, 0, 0, 0]);
  const o = Math.round((size - inner) / 2);
  const art = scaled(tile, inner, inner);
  for (let y = 0; y < inner; y++) art.px.copy(canvas.px, ((y + o) * size + o) * 4, y * inner * 4, (y + 1) * inner * 4);
  return canvas;
}

write(P("crates/archive-desktop/app-icon.png"), square(1024, 0.02));
for (const [name, size] of [["32x32", 32], ["64x64", 64], ["128x128", 128], ["128x128@2x", 256], ["icon", 512]]) {
  write(`${ICONS}/${name}.png`, square(size, size >= 128 ? 0.02 : 0));
}
for (const s of [30, 44, 71, 89, 107, 142, 150, 284, 310]) write(`${ICONS}/Square${s}x${s}Logo.png`, square(s, 0.02));
write(`${ICONS}/StoreLogo.png`, square(50, 0.02));
// Small frames use no margin so the mark stays readable at 16-32 px (Explorer menus, taskbar, title bar).
write(`${ICONS}/icon.ico`, ico([16, 20, 24, 32, 40, 48, 64, 128, 256].map((s) => square(s, s <= 32 ? 0 : 0.02))));
// macOS draws app icons inside an 824/1024 safe area.
write(
  `${ICONS}/icon.icns`,
  icns([
    ["icp4", square(16, 0.06)], ["icp5", square(32, 0.06)], ["icp6", square(64, 0.06)],
    ["ic07", square(128, 0.08)], ["ic08", square(256, 0.08)], ["ic09", square(512, 0.08)], ["ic10", square(1024, 0.08)],
    ["ic11", square(32, 0.06)], ["ic12", square(64, 0.06)], ["ic13", square(256, 0.08)], ["ic14", square(512, 0.08)],
  ]),
);
write(P("apps/desktop-ui/public/logo.png"), square(256, 0.02));
write(P("apps/desktop-ui/public/favicon.png"), square(64, 0));

// ---- wide logo: in-app logo, README banner, installer images ----------------------------------------------
const wideSrc = removeBackground(decodePng(readFileSync(P("logo/Logo.png"))), "light");
const wide = crop(wideSrc, bbox(wideSrc));
const wideW = 640;
write(P("apps/desktop-ui/public/logo-wide.png"), scaled(wide, wideW, Math.round((wideW * wide.bb.h) / wide.bb.w)));
write(P("logo/Logo_banner.png"), roundedPlate(wide, 640, 56, 44));
write(`${WINDOWS}/nsis-header.bmp`, bmp(onWhite(150, 57, wide, [6, 6, 138, 45])));
write(`${WINDOWS}/nsis-sidebar.bmp`, bmp(onWhite(164, 314, wide, [12, 100, 140, 114])));
write(`${WINDOWS}/wix-banner.bmp`, bmp(onWhite(493, 58, wide, [16, 6, 461, 46], "r")));
write(`${WINDOWS}/wix-dialog.bmp`, bmp(onWhite(493, 312, wide, [12, 100, 140, 112])));
