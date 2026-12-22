// 「用默认程序打开」：假数据里 openPath 只记下收到的路径（window.__opened），不会打开任何外部程序。
import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

type Win = {
  __opened?: string[];
  __exports?: { urlOrPath: string; rev: number | null; dest: string }[];
  opensvn: { openPath(t: string): Promise<string>; invoke(m: string, p?: Record<string, unknown>): Promise<unknown> };
};
const opened = (page: Page) => page.evaluate(() => (window as unknown as Win).__opened ?? []);
const exports = (page: Page) => page.evaluate(() => (window as unknown as Win).__exports ?? []);
const watchExports = (page: Page) =>
  page.evaluate(() => {
    const w = window as unknown as Win;
    const real = w.opensvn.invoke;
    w.__exports = [];
    w.opensvn.invoke = (m, p) => {
      if (m === "svn_export") w.__exports!.push(p as never);
      return real(m, p);
    };
  });
const item = (page: Page) => page.getByRole("menuitem", { name: /用默认程序打开/ });
const tree = (page: Page) => page.getByRole("tree", { name: "全部文件" });
const fileRows = (page: Page) => tree(page).locator('[role="treeitem"]').filter({ hasText: "pom.xml" });
const dirRows = (page: Page) => tree(page).locator('[role="treeitem"][aria-expanded]');
async function allFiles(page: Page) {
  await page.getByRole("tab", { name: /全部文件/ }).click();
  await expect(fileRows(page).first()).toBeVisible();
}

test("UI-115 改动列表右键用默认程序打开工作副本里的原文件", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.locator(".ws-row").filter({ hasText: "RefundQuotaValidator.java" }).click({ button: "right" });
  await item(page).click();
  await expect.poll(() => opened(page)).toHaveLength(1);
  const [p] = await opened(page);
  expect(p).toMatch(/^\/.+\/validator\/RefundQuotaValidator\.java$/);
});

test("UI-116 丢失的文件菜单项禁用并说明原因", async ({ openScenario }) => {
  const page = await openScenario("ws2-missing");
  await page.locator(".ws-row.focus").click({ button: "right" });
  await expect(item(page)).toBeDisabled();
  await expect(item(page)).toContainText("磁盘上没有它");
});

test("UI-117 多选超过 10 个先问，确认后只打开 10 个", async ({ openScenario }) => {
  const page = await openScenario("ws2-500");
  const rows = page.locator(".ws-row");
  await rows.nth(0).click();
  await rows.nth(13).click({ modifiers: ["Shift"] });
  await rows.nth(1).click({ button: "right" });
  await item(page).click();
  const ask = page.getByRole("button", { name: "打开前 10 个" });
  await expect(ask).toBeVisible();
  expect(await opened(page)).toEqual([]);
  await ask.click();
  await expect.poll(() => opened(page)).toHaveLength(10);
});

test("UI-118 全部文件：单击只选中，双击文件打开，双击文件夹仍是展开和收起", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await allFiles(page);
  const dir = dirRows(page).first();
  const was = await dir.getAttribute("aria-expanded");
  await dir.dblclick();
  await expect(dir).toHaveAttribute("aria-expanded", was === "true" ? "false" : "true");
  expect(await opened(page)).toEqual([]);
  const file = fileRows(page).first();
  const rel = (await file.getAttribute("title"))!;
  await file.click();
  expect(await opened(page)).toEqual([]);
  await file.dblclick();
  await expect.poll(() => opened(page)).toHaveLength(1);
  expect((await opened(page))[0].endsWith(`/${rel}`)).toBe(true);
});

test("UI-119 全部文件：键盘打开选中的文件，右键菜单同样可用，文件夹没有这一项", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await allFiles(page);
  await dirRows(page).first().click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: /复制路径/ })).toBeVisible();
  await expect(item(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await fileRows(page).first().click();
  await page.keyboard.press(process.platform === "darwin" ? "Meta+ArrowDown" : "Enter");
  await expect.poll(() => opened(page)).toHaveLength(1);
  await fileRows(page).first().click({ button: "right" });
  await item(page).click();
  await expect.poll(() => opened(page)).toHaveLength(2);
});

test("UI-120 提交页文件列表右键打开工作副本里的原文件", async ({ openScenario }) => {
  const page = await openScenario("commit");
  await page.locator(".cm-tr.file").filter({ hasText: "ClearingRuleService.java" }).click({ button: "right" });
  await item(page).click();
  await expect.poll(() => opened(page)).toHaveLength(1);
  expect((await opened(page))[0]).toMatch(/^\/.+\/ClearingRuleService\.java$/);
});

test("UI-121 历史页打开的是带版本号的临时副本，并说明修改不影响仓库", async ({ openScenario }) => {
  const page = await openScenario("history-diff");
  await page.getByText("结算批次任务增加按渠道并行执行开关").first().click();
  await expect(page.locator(".h2-files .h2-tr")).toHaveCount(14);
  await watchExports(page);
  const modified = page.locator(".h2-files .h2-tr").filter({ has: page.locator('[aria-label="修改"]') }).first();
  await modified.click({ button: "right" });
  await item(page).click();
  await expect(page.getByText("打开的是 r4801 的临时副本，修改它不会影响仓库")).toBeVisible();
  const [e] = await exports(page);
  expect(e.rev).toBe(4801);
  expect(e.urlOrPath).toContain("://");
  expect(e.dest).toMatch(/^\/tmp\/opensvn-open\/[^/]+\/[^/]+-r4801\.[^/]+$/);
  expect(await opened(page)).toEqual([e.dest]);
});

test("UI-122 仓库浏览器：打开文件的临时副本，同一文件两次不会互相覆盖，文件夹没有这一项", async ({ openScenario }) => {
  const page = await openScenario("rb-browse");
  const rows = page.locator(".rb-r[role=treeitem]");
  await watchExports(page);
  await rows.and(page.locator("[aria-expanded]")).first().click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "复制地址" })).toBeVisible();
  await expect(item(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  const file = rows.and(page.locator(":not([aria-expanded])")).first();
  for (const n of [1, 2]) {
    await file.click({ button: "right" });
    await item(page).click();
    await expect.poll(() => opened(page)).toHaveLength(n);
  }
  const [a, b] = await exports(page);
  expect(a.dest).not.toBe(b.dest);
  expect(a.dest).toContain(`-r${a.rev}`);
  await expect(page.getByText(`打开的是 r${a.rev} 的临时副本，修改它不会影响仓库`)).toBeVisible();
});

test("UI-123 系统里没有能打开它的程序时说明原因", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.evaluate(() => void ((window as unknown as Win).opensvn.openPath = async () => "系统里可能没有能打开它的程序（Failed to open path）"));
  await page.locator(".ws-row").filter({ hasText: "RefundQuotaValidator.java" }).click({ button: "right" });
  await item(page).click();
  await expect(page.getByText("没能打开 RefundQuotaValidator.java")).toBeVisible();
  await expect(page.getByText(/系统里可能没有能打开它的程序/)).toBeVisible();
});

test("UI-124 仓库浏览器选中从没展开过的子文件夹，能看到里面有多少内容", async ({ openScenario }) => {
  const page = await openScenario("rb-browse");
  await page.locator(".rb-r[role=treeitem][aria-expanded=false]").first().click();
  await expect(page.getByText(/\d+ 个目录，\d+ 个文件/)).toBeVisible();
});

test("UI-126 脚本类临时副本在确认框点取消后，不提示打开了临时副本", async ({ openScenario }) => {
  const page = await openScenario("rb-browse");
  // 主进程在用户取消时返回 null。
  await page.evaluate(() => {
    const w = window as unknown as Win;
    w.__opened = [];
    w.opensvn.openPath = async (t) => (w.__opened!.push(t), null as unknown as string);
  });
  await page.locator(".rb-r[role=treeitem]:not([aria-expanded])").first().click({ button: "right" });
  await item(page).click();
  await expect.poll(() => opened(page)).toHaveLength(1);
  await page.waitForTimeout(500);
  await expect(page.getByText(/临时副本/)).toHaveCount(0);
  await expect(page.getByText(/没能打开/)).toHaveCount(0);
});

test("UI-127 全部文件：没有改动的文件也能用键盘打开检查条", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await allFiles(page);
  const toggle = page.locator('button[aria-pressed][title*="检查条"]');
  if ((await toggle.getAttribute("aria-pressed")) === "true") await toggle.click();
  await fileRows(page).click();
  await page.keyboard.press(process.platform === "darwin" ? "Meta+o" : "Control+o");
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  expect(await opened(page)).toEqual([]);
});
