// Build the opensvn-core backend in release mode and copy it to build/core-bin/,
// where electron-builder picks it up (extraResources).
//   node scripts/stage-core.mjs                              -> this machine's platform
//   node scripts/stage-core.mjs --target x86_64-apple-darwin -> cross build (target must be installed)
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const argv = process.argv.slice(2);
const targetIndex = argv.indexOf("--target");
const target = targetIndex >= 0 ? argv[targetIndex + 1] : undefined;
if (targetIndex >= 0 && !target) {
  process.stderr.write("stage-core: --target needs a value\n");
  process.exit(1);
}

const cargoArgs = ["build", "--release", "--manifest-path", path.join(root, "core", "Cargo.toml")];
if (target) cargoArgs.push("--target", target);
const build = spawnSync("cargo", cargoArgs, { stdio: "inherit", shell: process.platform === "win32" });
if (build.status !== 0) process.exit(build.status ?? 1);

const windows = target ? target.includes("windows") : process.platform === "win32";
const exe = windows ? "opensvn-core.exe" : "opensvn-core";
const built = path.join(root, "core", "target", ...(target ? [target] : []), "release", exe);
if (!existsSync(built)) {
  process.stderr.write(`stage-core: ${built} not found\n`);
  process.exit(1);
}

const outDir = path.join(root, "build", "core-bin");
rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });
const staged = path.join(outDir, exe);
copyFileSync(built, staged);
if (!windows) chmodSync(staged, 0o755);
process.stdout.write(`stage-core: ${path.relative(root, built)} -> ${path.relative(root, staged)}\n`);
