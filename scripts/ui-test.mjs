// UI tests: builds the demo (mock) app into dist-uitest/ and drives it in Electron with Playwright.
//   npm run ui-test                 build + run all      -- --no-build   reuse dist-uitest/
//   npm run ui-test -- -g 提交      extra arguments go to `playwright test`
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const noBuild = args.includes("--no-build");
const rest = args.filter((a) => a !== "--no-build");

const dist = path.join(root, "dist-uitest");
if (!noBuild || !existsSync(path.join(dist, "index.html"))) {
  await build({ root, mode: "mock", logLevel: "error", build: { outDir: dist, emptyOutDir: true } });
}

const cli = path.join(root, "node_modules/@playwright/test/cli.js");
const child = spawn(process.execPath, [cli, "test", "-c", "tests/ui/playwright.config.ts", ...rest], {
  cwd: root,
  stdio: "inherit",
  env: { ...process.env, UITEST_DIST: dist },
});
child.on("exit", (code) => process.exit(code ?? 1));
