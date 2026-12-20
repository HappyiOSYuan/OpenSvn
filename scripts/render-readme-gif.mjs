// Renders docs/images/logo.gif from the README animation page (120 frames at 25 fps, 960x360, looping).
// Run: node scripts/render-readme-gif.mjs [path/to/readme-anim/index.html]
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const page0 = path.resolve(process.argv[2] || path.join(root, "DesignMockups/app-icon-v2/readme-anim/index.html"));
const PW = process.env.PLAYWRIGHT_PATH || "/Users/yuanning/Documents/ScreenRecording/node_modules/@playwright/test";
const { chromium } = createRequire(import.meta.url)(PW);

const tmp = mkdtempSync(path.join(os.tmpdir(), "opensvn-gif-"));
const browser = await chromium.launch({ channel: "chrome" }).catch(() => chromium.launch());
const page = await browser.newPage({ viewport: { width: 960, height: 360 }, deviceScaleFactor: 1 });
const FRAMES = 120;
for (let i = 0; i < FRAMES; i++) {
  await page.goto(`${pathToFileURL(page0).href}?t=${(i * 0.04).toFixed(2)}`);
  await page.screenshot({ path: path.join(tmp, `f${String(i).padStart(3, "0")}.png`) });
}
await browser.close();

const out = path.join(root, "docs/images/logo.gif");
mkdirSync(path.dirname(out), { recursive: true });
const palette = path.join(tmp, "palette.png");
const input = ["-framerate", "25", "-i", path.join(tmp, "f%03d.png")];
execFileSync("ffmpeg", ["-y", ...input, "-vf", "palettegen=max_colors=96:stats_mode=full", palette], { stdio: "ignore" });
execFileSync(
  "ffmpeg",
  ["-y", ...input, "-i", palette, "-lavfi", "paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle", "-loop", "0", out],
  { stdio: "ignore" },
);
rmSync(tmp, { recursive: true, force: true });
console.log("wrote", out);
