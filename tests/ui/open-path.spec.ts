// 「用默认程序打开」走真实的主进程（electron/main.ts）；shell.openPath 和确认框换成记录用的假函数，不会打开任何外部程序。
import { test, expect, _electron, type ElectronApplication, type Page } from "@playwright/test";
import { build } from "esbuild";
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync, readFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

let dir = "";
let wc = "";
let app: ElectronApplication;
let page: Page;

type Seen = { opened: string[]; asked: { message: string; detail?: string; buttons?: string[]; defaultId?: number; cancelId?: number }[]; answer: number };
const seen = () => app.evaluate(() => (globalThis as unknown as { seen: Seen }).seen);
const answer = (n: number) => app.evaluate((_e, v) => void ((globalThis as unknown as { seen: Seen }).seen.answer = v), n);
const open = (target: string) => page.evaluate((p) => (window as unknown as { opensvn: { openPath(t: string): Promise<string | null> } }).opensvn.openPath(p), target);
const file = (name: string, mode = 0o644) => {
  const p = path.join(wc, name);
  writeFileSync(p, "x\n");
  chmodSync(p, mode);
  return p;
};

test.beforeAll(async () => {
  dir = realpathSync(mkdtempSync(path.join(os.tmpdir(), "opensvn-openpath-")));
  wc = path.join(dir, "wc");
  mkdirSync(path.join(wc, "Tool.app"), { recursive: true });
  // Chinese whatever the language of the machine: the assertions are in Chinese.
  mkdirSync(path.join(dir, "data"), { recursive: true });
  writeFileSync(path.join(dir, "data/lang.json"), JSON.stringify({ language: "zh" }));
  for (const name of ["main", "preload"])
    await build({ bundle: true, platform: "node", format: "cjs", external: ["electron"], logLevel: "error", entryPoints: [path.join(root, `electron/${name}.ts`)], outfile: path.join(dir, `app/${name}.cjs`) });
  app = await _electron.launch({
    args: [path.join(dir, "app/main.cjs"), `--user-data-dir=${path.join(dir, "data")}`],
    env: { ...process.env, OPENSVN_URL: "data:text/html,<title>open-path</title>", OPENSVN_CORE: path.join(dir, "no-core") },
  });
  page = await app.firstWindow();
  await app.evaluate(({ shell, dialog }) => {
    const s: Seen = { opened: [], asked: [], answer: 0 };
    (globalThis as unknown as { seen: Seen }).seen = s;
    shell.openPath = async (p: string) => {
      s.opened.push(p);
      return "";
    };
    dialog.showMessageBox = (async (...args: unknown[]) => {
      s.asked.push(args[args.length - 1] as Seen["asked"][number]);
      return { response: s.answer, checkboxChecked: false };
    }) as typeof dialog.showMessageBox;
  });
});

test.afterAll(async () => {
  await app?.close();
  if (dir) rmSync(dir, { recursive: true, force: true });
});

test.beforeEach(() => app.evaluate(() => {
  const s = (globalThis as unknown as { seen: Seen }).seen;
  s.opened = [];
  s.asked = [];
  s.answer = 0;
}));

test("UI-71 工作副本里的普通文件能用默认程序打开，不弹确认框", async () => {
  const doc = file("说明 文档.txt");
  expect(await open(doc)).toBe("");
  expect(await seen()).toMatchObject({ opened: [doc], asked: [] });
});

test("UI-72 目录、.app、相对路径、不存在的文件被拒绝并给出中文原因", async () => {
  for (const target of [wc, path.join(wc, "Tool.app"), "wc/说明.txt", path.join(wc, "没有.txt")]) {
    expect(await open(target), target).toMatch(/[\u4e00-\u9fff]/);
  }
  expect(await seen()).toMatchObject({ opened: [], asked: [] });
});

test("UI-73 脚本和可执行文件先确认：默认取消，取消返回 null，确认后才打开", async () => {
  const targets = [file("deploy.sh"), file("SETUP.EXE"), file("run.command")];
  if (process.platform !== "win32") {
    targets.push(file("runme", 0o755));
    // 名字看着是文本，实际指向脚本：按真实文件判断。
    symlinkSync(targets[0], path.join(wc, "readme.txt"));
    targets.push(path.join(wc, "readme.txt"));
  }
  for (const target of targets) expect(await open(target), target).toBeNull();
  const first = await seen();
  expect(first.opened).toEqual([]);
  expect(first.asked).toHaveLength(targets.length);
  expect(first.asked[0]).toMatchObject({ buttons: ["取消", "仍然打开"], defaultId: 0, cancelId: 0 });
  expect(first.asked[0].detail).toContain("运行");

  await answer(1);
  expect(await open(targets[0])).toBe("");
  expect((await seen()).opened).toEqual([targets[0]]);
});

test("UI-74 废纸篓目录在 macOS 上放行，里面的子目录不放行", async () => {
  test.skip(process.platform !== "darwin", "只有 macOS 有 ~/.Trash");
  const trash = path.join(os.homedir(), ".Trash");
  expect(await open(trash)).toBe("");
  expect(await open(path.dirname(trash))).not.toBe("");
  expect((await seen()).opened).toEqual([realpathSync(trash)]);
});

test("UI-125 临时副本文件夹里的文件打开前设为只读，工作副本里的文件不改", async () => {
  const temp = await app.evaluate(({ app }) => app.getPath("temp"));
  const openDir = path.join(temp, "opensvn-open");
  mkdirSync(openDir, { recursive: true });
  const sub = mkdtempSync(path.join(openDir, "uitest-"));
  try {
    const copy = path.join(sub, "a-r3.txt");
    writeFileSync(copy, "x\n");
    const own = file("own.txt");
    for (const target of [copy, own]) expect(await open(target), target).toBe("");
    expect(statSync(copy).mode & 0o222).toBe(0);
    expect(statSync(own).mode & 0o200).not.toBe(0);
  } finally {
    rmSync(sub, { recursive: true, force: true });
  }
});

test("UI-186 主进程跟着语言设置走：切到 English 后拒绝原因是英文，选择写进 lang.json，切回中文", async () => {
  const set = (lang: string) => page.evaluate((l) => window.opensvn!.lang!.set(l as "en"), lang);
  expect(await set("en")).toEqual({ setting: "en", lang: "en" });
  expect(await open(path.join(wc, "没有.txt"))).toBe("The file does not exist or cannot be read");
  expect(JSON.parse(readFileSync(path.join(dir, "data/lang.json"), "utf8"))).toEqual({ language: "en" });
  await set("zh");
  expect(await open(path.join(wc, "没有.txt"))).toBe("文件不存在或无法读取");
});

test("UI-255 系统打不开时，主进程给出的原因说明可能没有能打开它的程序，跟着语言走", async () => {
  const doc = file("打不开.bin");
  await app.evaluate(({ shell }) => void (shell.openPath = async () => "Failed to open path"));
  expect(await open(doc)).toBe("系统里可能没有能打开它的程序（Failed to open path）");
  await page.evaluate(() => window.opensvn!.lang!.set("en"));
  expect(await open(doc)).toBe("There may be no app on this computer that can open it (Failed to open path)");
  await page.evaluate(() => window.opensvn!.lang!.set("zh"));
});

test("UI-256 macOS 菜单栏跟着语言设置立即变", async () => {
  test.skip(process.platform !== "darwin", "只有 macOS 换菜单");
  const titles = () => app.evaluate(({ Menu }) => Menu.getApplicationMenu()!.items.map((i) => i.label).slice(1));
  expect(await titles()).toEqual(["文件", "编辑", "显示", "窗口", "帮助"]);
  await page.evaluate(() => window.opensvn!.lang!.set("en"));
  expect(await titles()).toEqual(["File", "Edit", "View", "Window", "Help"]);
  await page.evaluate(() => window.opensvn!.lang!.set("zh"));
});
