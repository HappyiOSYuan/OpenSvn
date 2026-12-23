// 退出走真实的主进程（electron/main.ts）：停后端之后应用必须真的退出，后端在或不在都一样。
import { test, expect, _electron, type ElectronApplication, type Page } from "@playwright/test";
import { build } from "esbuild";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

let dir = "";

/** Chinese whatever the language of the machine: the assertions are in Chinese. */
function inChinese(userData: string) {
  mkdirSync(path.join(dir, userData), { recursive: true });
  writeFileSync(path.join(dir, userData, "lang.json"), JSON.stringify({ language: "zh" }));
}

test.beforeAll(async () => {
  dir = realpathSync(mkdtempSync(path.join(os.tmpdir(), "opensvn-quit-")));
  inChinese("data");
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

// ---- quitting while an export, an import or a test run is going on ----
// The real main process and preload with the demo page. The demo page brings its own fake bridge, so
// the real preload is exposed beside it as `shell` and the two close calls are handed over. The
// backend is a script that never answers: a call made to it stays in flight until the app leaves.

type Shell = { invoke(method: string, params: unknown): Promise<unknown>; closeTasks(): unknown; closeAnswer(proceed: boolean): void };

/** After every (re)load of the demo page: wait for it and hand the close calls to the real bridge. */
async function ready(page: Page) {
  await page.waitForFunction(() => document.documentElement.dataset.mockReady === "1");
  await page.evaluate(() => {
    const shell = (window as unknown as { shell: Shell }).shell;
    Object.assign(window.opensvn!, { closeTasks: shell.closeTasks, closeAnswer: shell.closeAnswer });
  });
}

const demo = process.env.UITEST_DIST ?? path.join(root, "dist-uitest");

async function withTask(scenario: string) {
  const appDir = path.join(dir, "demo-app");
  mkdirSync(appDir, { recursive: true });
  copyFileSync(path.join(dir, "app/main.cjs"), path.join(appDir, "main.cjs"));
  writeFileSync(path.join(appDir, "preload.cjs"), readFileSync(path.join(dir, "app/preload.cjs"), "utf8").replace('exposeInMainWorld("opensvn"', 'exposeInMainWorld("shell"'));
  const core = path.join(dir, "silent-core");
  writeFileSync(core, "#!/bin/sh\nexec cat >/dev/null\n");
  chmodSync(core, 0o755);
  const url = `${pathToFileURL(path.join(demo, "index.html"))}?scenario=${scenario}&rm=1`;
  inChinese(`data-${scenario}`);
  const app = await _electron.launch({
    args: [path.join(appDir, "main.cjs"), `--user-data-dir=${path.join(dir, `data-${scenario}`)}`],
    env: { ...process.env, OPENSVN_URL: url, OPENSVN_CORE: core },
  });
  const proc = app.process();
  const exited = new Promise<boolean>((resolve) => proc.once("exit", () => resolve(true)));
  const page = await app.firstWindow();
  await ready(page);
  await page.evaluate(() => void (window as unknown as { shell: Shell }).shell.invoke("repo_load", { node: "local", repo: "billing" }));
  const gone = () => Promise.race([exited, new Promise<boolean>((resolve) => setTimeout(() => resolve(false), 8000))]);
  return { app, proc, page, gone };
}
const quit = (app: ElectronApplication) => app.evaluate(({ app: a }) => void setTimeout(() => a.quit(), 0));
const closeWindow = (app: ElectronApplication) => app.evaluate(({ BrowserWindow }) => void setTimeout(() => BrowserWindow.getAllWindows()[0].close(), 0));
const ASK = "退出会取消正在进行的任务";

test.describe("有任务时退出", () => {
  test.skip(process.platform === "win32", "假后端是 sh 脚本");

  test("UI-93 导入进行中退出先问一次：继续等待则留下，确认后才退出；重新载入页面不问", async () => {
    const { app, proc, page, gone } = await withTask("srv-local");
    try {
      await page.reload();
      await ready(page);
      await expect(page.getByRole("dialog")).toHaveCount(0);

      await quit(app);
      const ask = page.getByRole("dialog", { name: ASK });
      await expect(ask).toContainText("退出会取消导入 billing。未完成的仓库会清理掉。");
      await ask.getByRole("button", { name: "继续等待" }).click();
      await expect(page.getByRole("dialog")).toHaveCount(0);

      await quit(app);
      await ask.getByRole("button", { name: "取消任务并退出" }).click();
      expect(await gone(), "应用没有退出").toBe(true);
    } finally {
      if (proc.exitCode === null) proc.kill("SIGKILL");
    }
  });

  test("UI-93 只关窗口：macOS 上任务继续、不问，没有窗口时退出用系统对话框问；其他系统在页面里问", async () => {
    const { app, proc, page, gone } = await withTask("srv-local");
    try {
      await closeWindow(app);
      if (process.platform !== "darwin") {
        await page.getByRole("dialog", { name: ASK }).getByRole("button", { name: "取消任务并退出" }).click();
      } else {
        await expect.poll(() => app.windows().length).toBe(0);
        // The system dialog cannot be clicked from here: answer "keep waiting", then "quit".
        await app.evaluate(({ dialog }) => {
          const g = globalThis as { asked?: string[]; choice?: number };
          g.asked = [];
          g.choice = 0;
          dialog.showMessageBoxSync = ((o: { detail: string }) => (g.asked!.push(o.detail), g.choice!)) as typeof dialog.showMessageBoxSync;
        });
        await quit(app);
        await expect.poll(() => app.evaluate(() => (globalThis as { asked?: string[] }).asked)).toEqual(["退出会取消导入 billing。未完成的仓库会清理掉。"]);
        await app.evaluate(() => void ((globalThis as { choice?: number }).choice = 1));
        await quit(app);
      }
      expect(await gone(), "应用没有退出").toBe(true);
    } finally {
      if (proc.exitCode === null) proc.kill("SIGKILL");
    }
  });

  test("UI-94 同时有未保存的钩子脚本：先问脚本，再问任务，不连弹也不漏问", async () => {
    const { app, proc, page, gone } = await withTask("srv-hook");
    try {
      await page.locator('.hk-reg [data-hook="pre-lock"]').click();
      await page.locator(".hk-ph").getByRole("button", { name: "编辑脚本" }).click();
      const script = page.getByRole("textbox", { name: "pre-lock 脚本内容" });
      const unsaved = page.getByRole("dialog", { name: "pre-lock 有未保存的改动" });
      const ask = page.getByRole("dialog", { name: ASK });
      for (const last of [false, true]) {
        await script.fill(`#!/bin/sh\n# 改到一半 ${last}\n`);
        await quit(app);
        await expect(unsaved).toBeVisible();
        await expect(page.getByRole("dialog")).toHaveCount(1);
        await unsaved.getByRole("button", { name: "不保存并关闭" }).click();
        await expect(ask).toBeVisible();
        await expect(page.getByRole("dialog")).toHaveCount(1);
        await ask.getByRole("button", { name: last ? "取消任务并退出" : "继续等待" }).click();
      }
      expect(await gone(), "应用没有退出").toBe(true);
    } finally {
      if (proc.exitCode === null) proc.kill("SIGKILL");
    }
  });

  test("UI-114 批量导入的密码还没保存：先问密码，再问任务，不连弹也不漏问", async () => {
    const { app, proc, page, gone } = await withTask("srv-people");
    try {
      await page.getByRole("button", { name: "批量导入…" }).click();
      const dlg = page.getByRole("dialog", { name: "批量导入用户" });
      await dlg.getByRole("textbox", { name: "名单内容" }).fill("用户名\nnew.one\n");
      await dlg.getByRole("button", { name: "下一步：逐行核对" }).click();
      await dlg.getByRole("button", { name: "导入 1 位新账号" }).click();
      await expect(dlg.locator("td.secret")).toHaveCount(1);

      await quit(app);
      await expect(dlg).toContainText("确定要直接关闭吗");
      await expect(page.getByRole("dialog")).toHaveCount(1);
      await dlg.getByRole("button", { name: "确认不保存直接关闭" }).click();
      const ask = page.getByRole("dialog", { name: ASK });
      await expect(ask).toBeVisible();
      await expect(page.getByRole("dialog")).toHaveCount(1);
      await ask.getByRole("button", { name: "取消任务并退出" }).click();
      expect(await gone(), "应用没有退出").toBe(true);
    } finally {
      if (proc.exitCode === null) proc.kill("SIGKILL");
    }
  });
});
