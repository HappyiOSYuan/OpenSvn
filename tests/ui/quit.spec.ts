// 退出走真实的主进程（electron/main.ts）：停后端之后应用必须真的退出，后端在或不在都一样。
import { test, expect, _electron } from "@playwright/test";
import { build } from "esbuild";
import { chmodSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

let dir = "";

test.beforeAll(async () => {
  dir = realpathSync(mkdtempSync(path.join(os.tmpdir(), "opensvn-quit-")));
  for (const name of ["main", "preload"])
    await build({ bundle: true, platform: "node", format: "cjs", external: ["electron"], logLevel: "error", entryPoints: [path.join(root, `electron/${name}.ts`)], outfile: path.join(dir, `app/${name}.cjs`) });
});

test.afterAll(() => {
  if (dir) rmSync(dir, { recursive: true, force: true });
});

/** Start the app with `core` as its backend, ask it to quit, and wait for the process to end. */
async function quits(core: string) {
  const app = await _electron.launch({
    args: [path.join(dir, "app/main.cjs"), `--user-data-dir=${path.join(dir, "data")}`],
    env: { ...process.env, OPENSVN_URL: "data:text/html,<title>quit</title>", OPENSVN_CORE: core },
  });
  const proc = app.process();
  await app.firstWindow();
  const exited = new Promise<boolean>((resolve) => proc.once("exit", () => resolve(true)));
  await app.evaluate(({ app: a }) => void setTimeout(() => a.quit(), 0));
  const ok = await Promise.race([exited, new Promise<boolean>((resolve) => setTimeout(() => resolve(false), 8000))]);
  if (!ok) proc.kill("SIGKILL");
  expect(ok, "应用没有退出").toBe(true);
}

test("UI-77 后端不存在时（没装上或已经崩溃）退出应用，几秒内进程结束", async () => {
  await quits(path.join(dir, "no-core"));
});

test("UI-77 后端在运行时退出应用，进程同样结束", async () => {
  test.skip(process.platform === "win32", "假后端是 sh 脚本");
  // Like the real one: runs until its standard input closes.
  const core = path.join(dir, "fake-core");
  writeFileSync(core, "#!/bin/sh\nexec cat >/dev/null\n");
  chmodSync(core, 0o755);
  await quits(core);
});
