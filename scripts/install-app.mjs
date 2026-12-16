// npm run install-app: build OpenSvn.app, quit the running copy, install it into
// /Applications (replacing the previous build) and open it. macOS only.
// --skip-build reuses the last `npm run dist` output; --no-open leaves it closed.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, renameSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const BUNDLE_ID = "com.opensvn.app";
const APP_NAME = "OpenSvn.app";
const TARGET = path.join("/Applications", APP_NAME);
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = new Set(process.argv.slice(2));

function fail(message) {
  process.stderr.write(`install-app: ${message}\n`);
  process.exit(1);
}

function run(cmd, cmdArgs, opts = {}) {
  const result = spawnSync(cmd, cmdArgs, { cwd: root, encoding: "utf8", ...opts });
  if (result.error) fail(`${cmd} 无法运行：${result.error.message}`);
  return result;
}

function bundleId(app) {
  const plist = path.join(app, "Contents", "Info.plist");
  if (!existsSync(plist)) return null;
  const r = run("/usr/libexec/PlistBuddy", ["-c", "Print CFBundleIdentifier", plist]);
  return r.status === 0 ? r.stdout.trim() : null;
}

function isRunning() {
  const r = run("osascript", ["-e", `application id "${BUNDLE_ID}" is running`]);
  return r.stdout.trim() === "true";
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

if (process.platform !== "darwin") fail("只支持 macOS。");

// 1. Build.
if (!args.has("--skip-build")) {
  const r = run("npm", ["run", "dist"], { stdio: "inherit" });
  if (r.status !== 0) fail("打包失败，已安装的版本没有改动。");
}

// 2. Find the freshly built app (release/mac-arm64 or release/mac).
const releaseDir = path.join(root, "release");
const built = existsSync(releaseDir)
  ? readdirSync(releaseDir)
      .filter((d) => d.startsWith("mac"))
      .map((d) => path.join(releaseDir, d, APP_NAME))
      .find((p) => existsSync(p))
  : undefined;
if (!built) fail("找不到打包结果 release/mac*/OpenSvn.app，先运行 npm run dist。");
if (bundleId(built) !== BUNDLE_ID) fail(`${built} 不是 OpenSvn（应用标识不符）。`);

// Never replace some other app that happens to be called OpenSvn.app.
if (existsSync(TARGET) && bundleId(TARGET) !== BUNDLE_ID) {
  fail(`${TARGET} 已存在但不是本项目的 OpenSvn，没有覆盖。`);
}

// 3. Quit the running copy (it stops its svn backend on the way out).
if (isRunning()) {
  process.stdout.write("正在退出运行中的 OpenSvn…\n");
  run("osascript", ["-e", `tell application id "${BUNDLE_ID}" to quit`]);
  for (let i = 0; i < 40 && isRunning(); i++) await sleep(250);
  if (isRunning()) fail("OpenSvn 10 秒内没有退出（可能有提交或更新正在进行），请手动退出后再运行。");
}

// 4. Copy next to the target first, then swap, so a failed copy leaves the old app intact.
const staging = path.join("/Applications", ".OpenSvn.app.installing");
rmSync(staging, { recursive: true, force: true });
const copy = run("ditto", [built, staging]);
if (copy.status !== 0) {
  rmSync(staging, { recursive: true, force: true });
  fail(`复制到 /Applications 失败：${copy.stderr.trim()}`);
}
rmSync(TARGET, { recursive: true, force: true });
renameSync(staging, TARGET);
process.stdout.write(`已安装到 ${TARGET}\n`);

// 5. Open it.
if (!args.has("--no-open")) run("open", [TARGET]);
