import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync, accessSync, constants, readFileSync, existsSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { test } from "node:test";
import {
  appBundleFromExe,
  buildInstallScript,
  checkReplaceLocation,
  compareSemver,
  isNewer,
  mergeUpdatePrefs,
  mergeUpdateYmls,
  parseUpdateYml,
  pickMacZip,
  plistString,
  serializeUpdateYml,
  sha512File,
  shQuote,
  trashName,
} from "./updateLogic.ts";

const ARM = `version: 2.7.0
files:
  - url: OpenSvn-2.7.0-mac-arm64.zip
    sha512: AAAA==
    size: 100
    blockMapSize: 9
  - url: OpenSvn-2.7.0-mac-arm64.dmg
    sha512: BBBB==
    size: 120
path: OpenSvn-2.7.0-mac-arm64.zip
sha512: AAAA==
releaseDate: '2026-12-21T09:00:00.000Z'
`;
const X64 = ARM.replaceAll("arm64", "x64").replace("AAAA", "CCCC").replace("BBBB", "DDDD").replace("2026-12-21T09:00:00", "2026-12-21T09:05:00");

test("semver compare", () => {
  assert.equal(compareSemver("2.6.1", "2.6.1"), 0);
  assert.equal(compareSemver("2.6.10", "2.6.9"), 1);
  assert.equal(compareSemver("v2.7.0", "2.6.99"), 1);
  assert.equal(compareSemver("3.0.0", "2.99.99"), 1);
  assert.equal(compareSemver("2.7.0-beta.1", "2.7.0"), -1);
  assert.equal(compareSemver("2.7.0-beta.2", "2.7.0-beta.10"), -1);
  assert.equal(compareSemver("2.7.0-alpha", "2.7.0-1"), 1);
  assert.equal(compareSemver("nope", "2.7.0"), null);
  assert.equal(isNewer("2.7.0", "2.6.1"), true);
  assert.equal(isNewer("2.6.1", "2.6.1"), false);
  assert.equal(isNewer("garbage", "2.6.1"), false);
});

test("yml parse, merge, serialize", () => {
  const a = parseUpdateYml(ARM);
  assert.equal(a.version, "2.7.0");
  assert.equal(a.files.length, 2);
  assert.deepEqual(a.files[0], { url: "OpenSvn-2.7.0-mac-arm64.zip", sha512: "AAAA==", size: 100 });
  assert.equal(a.releaseDate, "2026-12-21T09:00:00.000Z");
  const merged = mergeUpdateYmls([a, parseUpdateYml(X64)]);
  assert.equal(merged.files.length, 4);
  assert.equal(pickMacZip(merged, "arm64")?.sha512, "AAAA==");
  assert.equal(pickMacZip(merged, "x64")?.sha512, "CCCC==");
  assert.equal(pickMacZip(merged, "ia32"), null);
  assert.equal(merged.releaseDate, "2026-12-21T09:05:00.000Z");
  const again = parseUpdateYml(serializeUpdateYml(merged));
  assert.deepEqual(again.files, merged.files);
  assert.equal(again.version, "2.7.0");
  assert.throws(() => mergeUpdateYmls([a, parseUpdateYml(X64.replace("version: 2.7.0", "version: 2.7.1"))]));
  assert.throws(() => parseUpdateYml("files:\n"));
});

test("yml with only path/sha512 (windows)", () => {
  const y = parseUpdateYml("version: 2.7.0\nfiles:\n  - url: OpenSvn-2.7.0-win-x64.exe\n    sha512: ZZ==\n    size: 5\npath: OpenSvn-2.7.0-win-x64.exe\nsha512: ZZ==\n");
  assert.equal(y.files[0].url, "OpenSvn-2.7.0-win-x64.exe");
});

test("sha512 matches electron-builder's base64", async () => {
  const dir = mkdtempSync(path.join(os.tmpdir(), "upd-sha-"));
  try {
    const f = path.join(dir, "x.zip");
    writeFileSync(f, "hello 你好");
    assert.equal(await sha512File(f), createHash("sha512").update("hello 你好").digest("base64"));
    writeFileSync(f, "hellp 你好");
    assert.notEqual(await sha512File(f), createHash("sha512").update("hello 你好").digest("base64"));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("location check", () => {
  const w = () => true;
  assert.equal(appBundleFromExe("/Applications/OpenSvn.app/Contents/MacOS/OpenSvn"), "/Applications/OpenSvn.app");
  assert.equal(appBundleFromExe("/usr/bin/node"), null);
  assert.equal(checkReplaceLocation("/Applications/OpenSvn.app", w).ok, true);
  assert.equal(checkReplaceLocation("/Volumes/OpenSvn 2.7.0/OpenSvn.app", w).ok, false);
  assert.equal(checkReplaceLocation("/private/var/folders/x/AppTranslocation/ABC/d/OpenSvn.app", w).ok, false);
  assert.equal(checkReplaceLocation(null, w).ok, false);
  assert.equal(checkReplaceLocation("/Applications/OpenSvn.app", () => false).ok, false);
  // a real read-only folder
  const dir = mkdtempSync(path.join(os.tmpdir(), "upd-loc-"));
  const can = (d: string) => {
    try {
      accessSync(d, constants.W_OK);
      return true;
    } catch {
      return false;
    }
  };
  try {
    mkdirSync(path.join(dir, "ro"));
    chmodSync(path.join(dir, "ro"), 0o555);
    assert.equal(checkReplaceLocation(path.join(dir, "ro", "OpenSvn.app"), can).ok, process.getuid?.() === 0);
    assert.equal(checkReplaceLocation(path.join(dir, "OpenSvn.app"), can).ok, true);
  } finally {
    chmodSync(path.join(dir, "ro"), 0o755);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("plist and trash names", () => {
  const xml = "<dict><key>CFBundleIdentifier</key>\n\t<string>com.opensvn.app</string><key>CFBundleShortVersionString</key><string>2.7.0</string></dict>";
  assert.equal(plistString(xml, "CFBundleIdentifier"), "com.opensvn.app");
  assert.equal(plistString(xml, "CFBundleShortVersionString"), "2.7.0");
  assert.equal(plistString(xml, "Nope"), null);
  assert.equal(trashName("2.6.1", () => false), "OpenSvn 2.6.1.app");
  assert.equal(trashName("2.6.1", (n) => n === "OpenSvn 2.6.1.app", new Date(2026, 11, 21, 9, 5, 7)), "OpenSvn 2.6.1 20261221-090507.app");
});

test("install script quoting and a real swap with spaces and Chinese in paths", () => {
  assert.equal(shQuote("it's"), `'it'\\''s'`);
  const root = mkdtempSync(path.join(os.tmpdir(), "upd-script-"));
  try {
    const apps = path.join(root, "应用 程序 'x'");
    const oldApp = path.join(apps, "OpenSvn.app");
    const newApp = path.join(root, "新的 下载", "unpacked", "OpenSvn.app");
    const trash = path.join(root, "废纸篓 dir", "OpenSvn 1.0.0.app");
    mkdirSync(path.join(oldApp, "Contents"), { recursive: true });
    mkdirSync(path.join(newApp, "Contents"), { recursive: true });
    writeFileSync(path.join(oldApp, "Contents", "v"), "old");
    writeFileSync(path.join(newApp, "Contents", "v"), "new");
    const script = path.join(root, "install.sh");
    const log = path.join(root, "install.log");
    writeFileSync(script, buildInstallScript({ pid: 999999, oldApp, newApp, trashApp: trash, relaunch: false, openArgs: [], logFile: log }), { mode: 0o700 });
    execFileSync("/bin/sh", [script]);
    assert.equal(readFileSync(path.join(oldApp, "Contents", "v"), "utf8"), "new");
    assert.equal(readFileSync(path.join(trash, "Contents", "v"), "utf8"), "old");
    assert.equal(existsSync(newApp), false);
    assert.match(readFileSync(log, "utf8"), /updated/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("install script leaves the old app when the new one is missing", () => {
  const root = mkdtempSync(path.join(os.tmpdir(), "upd-script2-"));
  try {
    const oldApp = path.join(root, "OpenSvn.app");
    mkdirSync(path.join(oldApp, "Contents"), { recursive: true });
    writeFileSync(path.join(oldApp, "Contents", "v"), "old");
    const script = path.join(root, "install.sh");
    writeFileSync(script, buildInstallScript({ pid: 999999, oldApp, newApp: path.join(root, "nope.app"), trashApp: path.join(root, "t", "OpenSvn.app"), relaunch: false, openArgs: [], logFile: path.join(root, "l") }));
    assert.throws(() => execFileSync("/bin/sh", [script], { stdio: "ignore" }));
    assert.equal(readFileSync(path.join(oldApp, "Contents", "v"), "utf8"), "old");
    assert.equal(existsSync(path.join(root, "OpenSvn.app.opensvn-new")), false);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("update prefs: popup settings are read back; missing or wrong-typed values keep the base", () => {
  const base = { update_auto_check: true, update_auto_download: true, update_install_on_quit: true, update_skipped_version: "", update_popup_prompt: true, update_prompted_version: "" };
  assert.deepEqual(mergeUpdatePrefs(base, { update_auto_check: false }), { ...base, update_auto_check: false });
  assert.deepEqual(mergeUpdatePrefs(base, { update_popup_prompt: false, update_prompted_version: "2.10.0" }), { ...base, update_popup_prompt: false, update_prompted_version: "2.10.0" });
  assert.deepEqual(mergeUpdatePrefs(base, { update_popup_prompt: "no", update_prompted_version: 3, extra: 1 }), base);
  assert.deepEqual(mergeUpdatePrefs(base, null), base);
});
