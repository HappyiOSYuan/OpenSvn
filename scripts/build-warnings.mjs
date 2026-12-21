// Warning gate for `vite build`: every warning Vite prints is compared with the baseline in
// scripts/warnings-baseline.json; a warning that is not there fails the build.
//   UPDATE_WARNINGS_BASELINE=1 npm run build   rewrite the baseline (only with the user's OK)
// Warnings are reduced to a stable key (paths relative to the project, importer lists dropped),
// so an edit elsewhere does not churn the baseline.
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { createLogger } from "vite";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const baselineFile = path.join(root, "scripts/warnings-baseline.json");
// Vite prints forward slashes on every platform; on Windows `root` has backslashes.
const rootPosix = root.replace(/\\/g, "/");

function keyOf(msg) {
  const text = msg.replace(/\x1b\[[0-9;]*m/g, "").split(rootPosix + "/").join("").replace(/^\[plugin [^\]]+\]\s*/, "").trim();
  const dyn = text.match(/^\(!\) (\S+) is dynamically imported by (.+?) but also statically imported/);
  if (dyn) return `dynamic-import: ${dyn[1]} <- ${dyn[2].split(", ").sort().join(", ")}`;
  if (/Some chunks are larger than/.test(text)) return "chunk-size: a chunk is larger than the limit";
  return text.split("\n")[0];
}

export function warningGate() {
  const seen = new Set();
  const logger = createLogger();
  const warn = logger.warn;
  logger.warn = (msg, opts) => {
    seen.add(keyOf(String(msg)));
    warn(msg, opts);
  };
  logger.warnOnce = logger.warn;

  /** @type {import("vite").Plugin} */
  const plugin = {
    name: "opensvn-warning-gate",
    apply: "build",
    enforce: "post",
    closeBundle() {
      const found = [...seen].sort();
      if (process.env.UPDATE_WARNINGS_BASELINE) {
        writeFileSync(baselineFile, JSON.stringify({ vite: found }, null, 2) + "\n");
        return;
      }
      const base = new Set(existsSync(baselineFile) ? JSON.parse(readFileSync(baselineFile, "utf8")).vite : []);
      const fresh = found.filter((k) => !base.has(k));
      if (fresh.length) {
        throw new Error(
          `New build warnings (not in scripts/warnings-baseline.json):\n  ${fresh.join("\n  ")}\n` +
            "Fix them; change the baseline only with the user's OK (UPDATE_WARNINGS_BASELINE=1 npm run build).",
        );
      }
    },
  };
  return { logger, plugin };
}
