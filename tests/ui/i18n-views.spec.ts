import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

type Page = import("@playwright/test").Page;
const sizes = [
  { width: 1280, height: 800 },
  { width: 960, height: 600 },
];
async function fits(page: Page, root = "body") {
  for (const size of sizes) {
    await page.setViewportSize(size);
    // The page reflows after a resize (narrow layouts are chosen in script): wait until it has settled.
    await expect(() => expectNoTruncation(page, root)).toPass({ timeout: 5_000 });
  }
}
const en = { lang: "en" };

test("UI-210 英文工作区和提交页：两个尺寸都没有截断", async ({ openScenario }) => {
  const page = await openScenario("workspace", en);
  await expect(page.getByRole("tab", { name: /^Changes/ })).toBeVisible();
  await fits(page);
  await page.getByRole("tab", { name: /^All files/ }).click();
  await expect(page.getByText("Changed only")).toBeVisible();
  await fits(page);
  await page.goto(page.url().replace(/#.*$/, "#/commit"));
  await expect(page.getByPlaceholder("What changed, and why")).toBeVisible();
  await fits(page);
});

test("UI-211 英文工作区：还原确认没有截断，确认文字带后果", async ({ openScenario }) => {
  const page = await openScenario("tm-revert-confirm", en);
  const dlg = page.locator(".dlg");
  await expect(dlg).toContainText("Uncommitted changes will be lost");
  await fits(page, ".dlg");
});

test("UI-212 英文历史、仓库、命令记录页：两个尺寸都没有截断", async ({ openScenario }) => {
  const page = await openScenario("history-diff", en);
  await expect(page.getByPlaceholder("Search message, author, path or revision")).toBeVisible();
  await fits(page);
  await page.goto(page.url().replace(/#.*$/, "#/log"));
  await expect(page.locator("h1")).toHaveText("Command log");
  await fits(page);
});

test("UI-213 英文仓库浏览页：两个尺寸都没有截断", async ({ openScenario }) => {
  const page = await openScenario("rb-rev-pop", en);
  await expect(page.getByText("Last changed").first()).toBeVisible();
  // The revision popover of this scenario is placed for the first window size: close it before resizing.
  await page.keyboard.press("Escape");
  await fits(page);
});

test("UI-214 英文冲突页：两个尺寸都没有截断", async ({ openScenario }) => {
  const page = await openScenario("conflict-text", en);
  await expect(page.getByText("Conflicted files")).toBeVisible();
  await fits(page);
});

test("UI-215 英文服务端页：概况、账号、检查没有截断", async ({ openScenario }) => {
  const page = await openScenario("srv-people", en);
  await expect(page.locator("h1")).toContainText("Accounts and permissions");
  await fits(page);
  await page.goto(page.url().replace(/\/people$/, "/verify"));
  await expect(page.locator("h1")).toContainText("Repository checks");
  await fits(page);
  await page.goto(page.url().replace(/\/verify$/, ""));
  await expect(page.getByText("svnserve is running")).toBeVisible();
  await fits(page);
});

test("UI-216 英文欢迎页和安装向导：两个尺寸都没有截断", async ({ openScenario }) => {
  const page = await openScenario("setup-brew", en);
  await expect(page.getByText("svn not found").first()).toBeVisible();
  await fits(page);
  await page.goto(page.url().replace(/#.*$/, "#/welcome"));
  await expect(page.getByText("Check out your first repository to this computer")).toBeVisible();
  await fits(page);
});

test("UI-217 英文单复数：提交 1 个和 2 个文件", async ({ openScenario }) => {
  const page = await openScenario("commit", en);
  const all = page.getByRole("checkbox", { name: "Select all committable" });
  await expect(page.getByRole("button", { name: "Commit 4 files" })).toBeVisible();
  await all.click();
  await expect(all).toHaveAttribute("aria-checked", "false");
  const files = page.locator('.cm-tr.file [role="checkbox"]');
  await files.first().click();
  await expect(page.getByRole("button", { name: "Commit 1 file", exact: true })).toBeVisible();
  await files.nth(1).click();
  await expect(page.getByRole("button", { name: "Commit 2 files" })).toBeVisible();
});
