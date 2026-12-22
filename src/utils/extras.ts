// Small helpers shared by the image comparison, timeline, command log, terminal and quick look.
import { platformName } from "../platform";
import { t } from "../i18n/core.ts";

/** File extensions the image comparison takes over from the plain diff. */
const IMAGE_EXT = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "psd", "ai", "tif", "tiff", "sketch", "heic", "heif", "icns", "xcf"]);

export const extName = (name: string) => {
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1).toLowerCase() : "";
};
export const isImageName = (name: string) => IMAGE_EXT.has(extName(name));
export const isSvgName = (name: string) => extName(name) === "svg";
const base = (p: string) => p.slice(Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\")) + 1);
export const baseName = base;

/** A `file://` address of a local path (a `data:` address stays as it is: demo mode). */
export function fileUrl(path: string): string {
  if (path.startsWith("data:") || path.startsWith("blob:")) return path;
  const p = path.replace(/\\/g, "/");
  return encodeURI(`file://${p.startsWith("/") ? "" : "/"}${p}`).replace(/#/g, "%23").replace(/\?/g, "%3F");
}

/** Format names shown to people. */
const FORMAT_NAME: Record<string, string> = { png: "PNG", jpeg: "JPEG", gif: "GIF", webp: "WebP", bmp: "BMP", ico: "ICO", svg: "SVG", psd: "Photoshop", tiff: "TIFF" };
export function formatName(format: string, fileName = ""): string {
  if (FORMAT_NAME[format]) return FORMAT_NAME[format];
  const e = extName(fileName);
  return e ? e.toUpperCase() : t("未知格式");
}

/** The number written as people read sizes: 186 KB, 1.2 MB. */
export function bytesOf(n: number): string {
  if (n >= 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  if (n >= 1024) return `${Math.round(n / 1024)} KB`;
  return `${n} B`;
}

/** macOS (what app_info says; the browser's idea before it has answered). */
export const isMacPlatform = () => (platformName.value || (/Mac/i.test(navigator.platform) ? "macos" : "")) === "macos";
export const metaKeyName = () => (isMacPlatform() ? "⌘" : "Ctrl");

/** A plain copy of a reactive value: what `window.opensvn.invoke` can clone. */
export function plain<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}
