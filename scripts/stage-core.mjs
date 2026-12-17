// Build the opensvn-core backend in release mode and copy it to build/core-bin/,
// where electron-builder picks it up (extraResources).
//   node scripts/stage-core.mjs                              -> this machine's platform
//   node scripts/stage-core.mjs --target x86_64-apple-darwin -> cross build (target must be installed)
//   node scripts/stage-core.mjs --universal                  -> macOS arm64 + x86_64 merged with lipo
// On macOS the deployment target is MACOSX_DEPLOYMENT_TARGET, default 13.0 (same as the app's minimum).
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

const universal = argv.includes("--universal");
if (universal && target) {
  process.stderr.write("stage-core: --universal and --target cannot be combined\n");
  process.exit(1);
}
const env = { ...process.env, MACOSX_DEPLOYMENT_TARGET: process.env.MACOSX_DEPLOYMENT_TARGET ?? "13.0" };

function cargoBuild(buildTarget) {
  const cargoArgs = ["build", "--release", "--manifest-path", path.join(root, "core", "Cargo.toml")];
  if (buildTarget) cargoArgs.push("--target", buildTarget);
  const build = spawnSync("cargo", cargoArgs, { stdio: "inherit", env, shell: process.platform === "win32" });
  if (build.status !== 0) process.exit(build.status ?? 1);
}

function builtPath(buildTarget, exe) {
  const built = path.join(root, "core", "target", ...(buildTarget ? [buildTarget] : []), "release", exe);
  if (!existsSync(built)) {
    process.stderr.write(`stage-core: ${built} not found\n`);
    process.exit(1);
  }
  return built;
}

const windows = target ? target.includes("windows") : process.platform === "win32";
const exe = windows ? "opensvn-core.exe" : "opensvn-core";
const macTargets = ["aarch64-apple-darwin", "x86_64-apple-darwin"];
let sources;
if (universal) {
  if (process.platform !== "darwin") {
    process.stderr.write("stage-core: --universal only works on macOS\n");
    process.exit(1);
  }
  for (const t of macTargets) cargoBuild(t);
  sources = macTargets.map((t) => builtPath(t, exe));
} else {
  cargoBuild(target);
  sources = [builtPath(target, exe)];
}

const outDir = path.join(root, "build", "core-bin");
rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });
const staged = path.join(outDir, exe);
if (sources.length > 1) {
  const lipo = spawnSync("lipo", ["-create", "-output", staged, ...sources], { stdio: "inherit" });
  if (lipo.status !== 0) process.exit(lipo.status ?? 1);
} else {
  copyFileSync(sources[0], staged);
}
if (!windows) chmodSync(staged, 0o755);
for (const source of sources) process.stdout.write(`stage-core: ${path.relative(root, source)} -> ${path.relative(root, staged)}\n`);
