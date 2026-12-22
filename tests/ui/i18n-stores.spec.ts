// 英文界面里由 stores / utils / composables 给出的文字：状态舱结果、文件表、更新预告、账号权限、贮藏。
// 组件里的标签属于别的区域，定位按钮时中英文都认。
import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

type Page = import("@playwright/test").Page;
const bothSizes = async (page: Page, root: string) => {
  for (const size of [{ width: 1280, height: 800 }, { width: 960, height: 600 }]) {
    await page.setViewportSize(size);
    // The status bar measures itself again after the window changes size.
    await expect(() => expectNoTruncation(page, root)).toPass({ timeout: 3000 });
  }
  await page.setViewportSize({ width: 1280, height: 800 });
};

test("UI-250 英文更新：状态舱里的结果是英文，两个尺寸没有截断", async ({ openScenario }) => {
  const page = await openScenario("workspace", { lang: "en" });
  await page.getByRole("button", { name: /^(更新|Update)$/ }).click();
  await page.getByRole("button", { name: /^(更新到|Update to) r\d+$/ }).click();
  await expect(page.getByText(/Updated to r\d+/).first()).toBeVisible();
  await bothSizes(page, ".pod");
});

test("UI-251 英文文件表：列名和类型是英文，两个尺寸没有截断", async ({ openScenario }) => {
  const page = await openScenario("files", { lang: "en" });
  for (const head of ["Status", "Rev", "Author", "Changed"]) await expect(page.getByText(head, { exact: true }).first()).toBeVisible();
  await expect(page.getByText("Folder", { exact: true }).first()).toBeVisible();
  // 窄窗口里状态和表头不能被列宽切掉
  await page.setViewportSize({ width: 960, height: 600 });
  const cut = await page.evaluate(() => [...document.querySelectorAll<HTMLElement>("*")].filter((e) => /^(Status|Rev|Author|Changed|Unversioned|Modified)$/.test(e.textContent?.trim() ?? "") && !e.children.length && e.scrollWidth > e.clientWidth + 1 && e.clientWidth > 0).map((e) => e.textContent));
  expect(cut).toEqual([]);
});

test("UI-252 英文账号与权限：分组和权限说法是英文", async ({ openScenario }) => {
  const page = await openScenario("srv-people", { lang: "en" });
  await page.locator(".c-roster").getByRole("button", { name: /lin\.zy/ }).click();
  await expect(page.getByText("Differs by folder").first()).toBeVisible();
  await expect(page.getByText("Read/write").first()).toBeVisible();
});

test("UI-253 英文更新前预告：每个文件的说法和结果是英文，两个尺寸没有截断", async ({ openScenario }) => {
  const page = await openScenario("upf-sheet", { lang: "en" });
  const row = (name: string) => page.locator(".upf-r").filter({ hasText: name });
  await expect(page.locator(".upf-s.local")).toContainText("Keep local");
  await bothSizes(page, ".upf-s.local");
  await row("SettlementFeeCalculator.java").getByRole("button", { name: /^(以本地为准|Keep local)$/ }).click();
  await row("application-prod.yml").getByRole("button", { name: /^(以服务器为准|Take server)$/ }).click();
  await page.getByRole("button", { name: /^(更新到|Update to) r4829$/ }).click();
  await expect(page.getByText(/Keep local: 1.*Take server: 1/).first()).toBeVisible();
});

test("UI-254 英文贮藏：贮藏后的提示是英文，单复数正确", async ({ openScenario }) => {
  const page = await openScenario("st-dialog", { lang: "en" });
  await page.getByRole("button", { name: /^(贮藏 9 个文件|Stash 9 files)$/ }).click();
  await expect(page.getByText(/Stashed 9 files as/)).toBeVisible();
  await expect(page.getByText(/Get them back from/)).toBeVisible();
  await bothSizes(page, ".pod");
});
