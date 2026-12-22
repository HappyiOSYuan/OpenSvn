import { test, expect } from "./fixtures";

const app = (page: import("@playwright/test").Page) => page.locator(".app");

test("UI-46 侧栏收起：快捷键和按钮都可用，选择会记住，页面不变成紧凑布局", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await expect(app(page)).not.toHaveClass(/side-rail/);
  await page.keyboard.press("ControlOrMeta+Backslash");
  await expect(app(page)).toHaveClass(/side-rail/);
  await expect(app(page)).not.toHaveClass(/small/);
  await expect(page.locator(".side")).toHaveCSS("width", "60px");
  await expect(page.locator(".c-inspector")).toBeVisible();
  await page.reload();
  await expect(app(page)).toHaveClass(/side-rail/);
  await page.getByRole("button", { name: /^展开侧栏/ }).click();
  await expect(app(page)).not.toHaveClass(/side-rail/);
});

test("UI-47 侧栏：窄窗口下固定收起，按钮禁用并说明原因，不改保存的选择", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await page.setViewportSize({ width: 960, height: 600 });
  await expect(app(page)).toHaveClass(/side-rail/);
  const btn = page.getByRole("button", { name: /窗口窄于 1100px 时侧栏保持收起/ });
  await expect(btn).toBeDisabled();
  await page.keyboard.press("ControlOrMeta+Backslash");
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(app(page)).not.toHaveClass(/side-rail/);
});
