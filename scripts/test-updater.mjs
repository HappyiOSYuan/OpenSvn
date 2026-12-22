// Unit tests of electron/updateLogic.ts, electron/closeIntent.ts electron/openTemp.ts (with src/utils/openCopy.ts) electron/notifyLogic.ts, electron/langFirstRun.ts and electron/menu.ts and electron/download.ts (node --test). Run: npm run test:updater
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const tests = ["updateLogic.test.ts", "closeIntent.test.ts", "openTemp.test.ts", "notifyLogic.test.ts", "langFirstRun.test.ts", "menu.test.ts", "download.test.ts"].map((f) => fileURLToPath(new URL(`../electron/${f}`, import.meta.url)));
const r = spawnSync(process.execPath, ["--test", ...tests], { stdio: "inherit" });
process.exit(r.status ?? 1);
