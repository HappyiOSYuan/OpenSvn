// Screenshot regression check: builds the demo (mock) app, opens each scenario of
// tests/visual/scenarios.json in a hidden Electron window and compares the pixels with the baseline.
//   npm run visual:update   write the baseline to tests/visual/baseline/
//   npm run visual          compare; differences land in tests/visual/report/index.html
//   -- --only a,b           only the named scenarios      -- --no-build   reuse dist-visual/
//   VISUAL_FRAME_RATE=1        offscreen frames per second (default 10); a low value imitates a slow CI machine
// Differences fail the run (exit code 1) after the report is written; screenshots use a frozen clock (?visual=1, src/mock/visualClock.ts).
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync, rmSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import electronPath from "electron";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const update = args.includes("--update");
const onlyArg = args.find((a) => a.startsWith("--only="))?.slice(7) ?? (args.includes("--only") ? args[args.indexOf("--only") + 1] : "");
const only = new Set(onlyArg ? onlyArg.split(",") : []);

const spec = JSON.parse(readFileSync(path.join(root, "tests/visual/scenarios.json"), "utf8"));
const shots = [];
for (const s of spec.scenarios) {
  if (only.size && !only.has(s.name)) continue;
  const [width, height] = s.size ?? [1280, 800];
  for (const theme of s.themes ?? ["light", "dark"]) shots.push({ name: s.name, theme, width, height, file: `${s.name}.${theme}.${width}x${height}.png` });
}
if (!shots.length) {
  console.error("no scenario matches --only");
  process.exit(1);
}

const dist = path.join(root, "dist-visual");
if (!args.includes("--no-build") || !existsSync(path.join(dist, "index.html"))) {
  await build({ root, mode: "mock", logLevel: "error", build: { outDir: dist, emptyOutDir: true } });
}

const dir = (n) => path.join(root, "tests/visual", n);
const config = {
  dist,
  mode: update ? "update" : "compare",
  shots,
  baselineDir: dir("baseline"),
  currentDir: dir("current"),
  reportDir: dir("report"),
  threshold: Number(process.env.VISUAL_THRESHOLD ?? 0.0002),
};
if (update) {
  // A partial update (--only) keeps the other baselines.
  if (!only.size) rmSync(config.baselineDir, { recursive: true, force: true });
}
else {
  rmSync(config.currentDir, { recursive: true, force: true });
  rmSync(config.reportDir, { recursive: true, force: true });
}
mkdirSync(update ? config.baselineDir : config.currentDir, { recursive: true });
const configFile = path.join(root, "dist-visual/config.json");
writeFileSync(configFile, JSON.stringify(config));

const child = spawn(String(electronPath), [path.join(root, "scripts/visual-runner.mjs"), configFile], { stdio: "inherit", env: { ...process.env, ELECTRON_ENABLE_LOGGING: "" } });
child.on("exit", (code) => process.exit(code ?? 1));
