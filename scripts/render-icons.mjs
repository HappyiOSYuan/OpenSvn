// Renders build/icon-src/*.svg into build/icons/icon.icns, icon.ico and icon.png (transparent background).
// Needs Playwright chromium from the sibling ScreenRecording project (no dependency added here) and macOS iconutil.
// Run: node scripts/render-icons.mjs
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const src = path.join(root, "build/icon-src");
const out = path.join(root, "build/icons");
const PW = process.env.PLAYWRIGHT_PATH || "/Users/yuanning/Documents/ScreenRecording/node_modules/@playwright/test";
const { chromium } = createRequire(import.meta.url)(PW);

const svgText = (n) => readFileSync(path.join(src, `icon-${n}.svg`), "utf8");
// Prefer the system Chrome (no browser download needed); fall back to the bundled chromium.
const browser = await chromium.launch({ channel: "chrome" }).catch(() => chromium.launch());
const page = await browser.newPage({ deviceScaleFactor: 1 });

/** Render icon-<variant>.svg at size px square, transparent. */
async function render(variant, size) {
  await page.setViewportSize({ width: size, height: size });
  const svg = svgText(variant).replace(/<svg([^>]*?)\swidth="[^"]*"/, "<svg$1").replace(/<svg([^>]*?)\sheight="[^"]*"/, "<svg$1");
  await page.setContent(
    `<html><body style="margin:0;background:transparent"><div style="width:${size}px;height:${size}px">${svg.replace("<svg", `<svg style="width:${size}px;height:${size}px;display:block"`)}</div></body></html>`,
  );
  return await page.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: size, height: size } });
}

// Which hand-tuned draft feeds each pixel size.
const variantFor = (px) => ({ 16: "16", 24: "24", 32: "32", 48: "48" })[px] ?? "1024";

mkdirSync(out, { recursive: true });

// png (1024)
writeFileSync(path.join(out, "icon.png"), await render("1024", 1024));

// icns
const set = path.join(out, "icon.iconset");
rmSync(set, { recursive: true, force: true });
mkdirSync(set);
const iconset = [
  ["icon_16x16.png", 16, "16"],
  ["icon_16x16@2x.png", 32, "32"],
  ["icon_32x32.png", 32, "32"],
  ["icon_32x32@2x.png", 64, "1024"],
  ["icon_128x128.png", 128, "1024"],
  ["icon_128x128@2x.png", 256, "1024"],
  ["icon_256x256.png", 256, "1024"],
  ["icon_256x256@2x.png", 512, "1024"],
  ["icon_512x512.png", 512, "1024"],
  ["icon_512x512@2x.png", 1024, "1024"],
];
for (const [name, px, v] of iconset) writeFileSync(path.join(set, name), await render(v, px));
execFileSync("iconutil", ["-c", "icns", set, "-o", path.join(out, "icon.icns")]);
rmSync(set, { recursive: true, force: true });

// ico: PNG-compressed entries in an ICO container
const sizes = [16, 24, 32, 48, 64, 128, 256];
const pngs = [];
for (const px of sizes) pngs.push([px, await render(variantFor(px), px)]);
const head = Buffer.alloc(6);
head.writeUInt16LE(1, 2);
head.writeUInt16LE(pngs.length, 4);
const dir = Buffer.alloc(16 * pngs.length);
let offset = 6 + dir.length;
pngs.forEach(([px, buf], i) => {
  const o = i * 16;
  dir.writeUInt8(px === 256 ? 0 : px, o);
  dir.writeUInt8(px === 256 ? 0 : px, o + 1);
  dir.writeUInt16LE(1, o + 4);
  dir.writeUInt16LE(32, o + 6);
  dir.writeUInt32LE(buf.length, o + 8);
  dir.writeUInt32LE(offset, o + 12);
  offset += buf.length;
});
writeFileSync(path.join(out, "icon.ico"), Buffer.concat([head, dir, ...pngs.map(([, b]) => b)]));

// in-app logo (settings > about)
writeFileSync(path.join(root, "src/assets/app-icon.png"), await render("1024", 256));

await browser.close();
console.log("icons written to", out);
