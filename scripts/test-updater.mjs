// Unit tests of electron/updateLogic.ts (node --test). Run: npm run test:updater
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const test = fileURLToPath(new URL("../electron/updateLogic.test.ts", import.meta.url));
const r = spawnSync(process.execPath, ["--test", test], { stdio: "inherit" });
process.exit(r.status ?? 1);
