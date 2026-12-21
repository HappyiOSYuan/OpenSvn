import { test, expect } from "./fixtures";

test("UI-15 仓库浏览器新建目录：写名称和提交说明后，目录出现在列表里", async ({ openScenario }) => {
  const page = await openScenario("rb-browse");
  await page.getByRole("button", { name: "新建目录" }).click();
  await page.getByRole("textbox", { name: "新目录名称" }).fill("report");
  await page.keyboard.press("Enter");
  await page.getByRole("dialog", { name: "提交说明" }).getByRole("button", { name: "提交" }).click();
  await expect(page.getByText(/已新建目录 report/)).toBeVisible();
  await expect(page.locator(".rb-r").filter({ hasText: "report" })).toBeVisible();
});

test("UI-15 仓库浏览器新建目录：目录名重复时给出错误说明", async ({ openScenario }) => {
  const page = await openScenario("rb-browse");
  await page.getByRole("button", { name: "新建目录" }).click();
  await page.getByRole("textbox", { name: "新目录名称" }).fill("assets");
  await page.keyboard.press("Enter");
  await expect(page.getByText("这一层已经有叫 assets 的目录")).toBeVisible();
});
