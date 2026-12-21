import { test, expect } from "./fixtures";

test("UI-10 贮藏：贮藏改动后文件离开变更列表，贮藏列表里多出一条", async ({ openScenario }) => {
  const page = await openScenario("st-dialog");
  await expect(page.getByText("ClearingRuleService.java").first()).toBeVisible();
  await page.getByRole("button", { name: "贮藏 9 个文件" }).click();
  await expect(page.getByText(/已贮藏 9 个文件/)).toBeVisible();
  await expect(page.getByText("ClearingRuleService.java")).toHaveCount(0);
  await page.getByRole("button", { name: "查看贮藏" }).click();
  // 「联调用的本地配置」是场景预置的旧贮藏；新的这条以假数据时钟的时间（12月16日 15:30）出现
  await expect(page.getByRole("button", { name: /^12月16日 15:30/ })).toBeVisible();
});

test("UI-11 恢复贮藏：从贮藏列表取回一条，文件回到变更列表", async ({ openScenario }) => {
  const page = await openScenario("st-dialog");
  await page.getByRole("button", { name: "贮藏 9 个文件" }).click();
  await expect(page.getByText("ClearingRuleService.java")).toHaveCount(0);
  await page.getByRole("button", { name: "查看贮藏" }).click();
  await page.getByRole("button", { name: /取回并删除/ }).click();
  await expect(page.getByText(/已取回 9 个文件/)).toBeVisible();
  await expect(page.getByText("ClearingRuleService.java").first()).toBeVisible();
});
