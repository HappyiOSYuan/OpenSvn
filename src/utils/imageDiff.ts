import { t } from "../i18n/core.ts";
// The pixel comparison of the image diff view: both pictures are drawn into canvases of the same size,
// compared channel by channel, and the result is one picture: the new image dimmed and gray, with the
// pixels that differ painted in one color. Done in the renderer, nothing is sent anywhere.

export type Align = "c" | "tl" | "fit";

export interface DiffSide {
  img: HTMLImageElement;
  /** The size of the file (its real size, not of the shrunk picture that is shown). */
  w: number;
  h: number;
}

export interface DiffResult {
  canvas: HTMLCanvasElement;
  /** Pixels that differ. */
  count: number;
  total: number;
}

/** A channel counts as different when it is off by more than this (JPEG noise stays below it). */
export const SUBTLE = 16;
const MAX_EDGE = 4096;

export function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error(t("图片无法解码")));
    img.src = src;
  });
}

/** The color of a CSS color string as 0-255 channels (the canvas knows `oklch()`). */
export function rgbOf(css: string, fallback: [number, number, number] = [255, 64, 190]): [number, number, number] {
  try {
    const c = document.createElement("canvas");
    c.width = c.height = 1;
    const g = c.getContext("2d", { willReadFrequently: true });
    if (!g) return fallback;
    g.fillStyle = "#000";
    g.fillStyle = css;
    g.fillRect(0, 0, 1, 1);
    const d = g.getImageData(0, 0, 1, 1).data;
    return [d[0], d[1], d[2]];
  } catch {
    return fallback;
  }
}

/** Where a picture goes on the shared canvas. */
function place(s: DiffSide, cw: number, ch: number, k: number, align: Align) {
  if (align === "fit") return { x: 0, y: 0, w: cw, h: ch };
  const w = Math.max(1, Math.round(s.w * k));
  const h = Math.max(1, Math.round(s.h * k));
  return align === "c" ? { x: Math.round((cw - w) / 2), y: Math.round((ch - h) / 2), w, h } : { x: 0, y: 0, w, h };
}

const tick = () => new Promise<void>((r) => setTimeout(r, 0));

/**
 * Compare `a` (old) with `b` (new). `threshold` is how far a channel may be off and still count as the same
 * (0 = any difference). `cancelled` lets a newer request stop an older one between chunks.
 */
export async function computeDiff(a: DiffSide, b: DiffSide, align: Align, threshold: number, mark: [number, number, number], cancelled: () => boolean): Promise<DiffResult | null> {
  const mw = Math.max(a.w, b.w);
  const mh = Math.max(a.h, b.h);
  const k = Math.min(1, MAX_EDGE / Math.max(mw, mh));
  const cw = Math.max(1, Math.round(mw * k));
  const ch = Math.max(1, Math.round(mh * k));
  const draw = (s: DiffSide) => {
    const c = document.createElement("canvas");
    c.width = cw;
    c.height = ch;
    const g = c.getContext("2d", { willReadFrequently: true });
    if (!g) throw new Error(t("没有画布"));
    const p = place(s, cw, ch, k, align);
    g.imageSmoothingEnabled = true;
    g.drawImage(s.img, p.x, p.y, p.w, p.h);
    return g.getImageData(0, 0, cw, ch);
  };
  const A = draw(a);
  const B = draw(b);
  const out = document.createElement("canvas");
  out.width = cw;
  out.height = ch;
  const og = out.getContext("2d");
  if (!og) throw new Error(t("没有画布"));
  const O = og.createImageData(cw, ch);
  const da = A.data;
  const db = B.data;
  const dst = O.data;
  const n = cw * ch;
  let count = 0;
  const CHUNK = 1_000_000;
  for (let start = 0; start < n; start += CHUNK) {
    const end = Math.min(n, start + CHUNK);
    for (let i = start; i < end; i++) {
      const o = i * 4;
      const aa = da[o + 3];
      const ba = db[o + 3];
      let differs: boolean;
      if (aa <= 1 && ba <= 1) differs = false;
      else {
        const d = Math.max(Math.abs(da[o] - db[o]), Math.abs(da[o + 1] - db[o + 1]), Math.abs(da[o + 2] - db[o + 2]), Math.abs(aa - ba));
        differs = d > threshold;
      }
      if (differs) {
        count++;
        dst[o] = mark[0];
        dst[o + 1] = mark[1];
        dst[o + 2] = mark[2];
        dst[o + 3] = 255;
      } else {
        // The new picture over black, gray and dimmed.
        const al = ba / 255;
        const gray = (0.299 * db[o] + 0.587 * db[o + 1] + 0.114 * db[o + 2]) * al * 0.32;
        dst[o] = dst[o + 1] = dst[o + 2] = gray;
        dst[o + 3] = 255;
      }
    }
    if (cancelled()) return null;
    if (end < n) await tick();
  }
  og.putImageData(O, 0, 0);
  return { canvas: out, count, total: n };
}
