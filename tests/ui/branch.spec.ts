import { test, expect } from "./fixtures";

test("UI-13 切换分支：在干净的工作副本上确认切换，显示已切换到目标分支", async ({ openScenario }) => {
  const page = await openScenario("sw-confirm-clean");
  await page.getByRole("button", { name: "切换到 coupon-stacking" }).click();
  await expect(page.getByText(/已切换到.*coupon-stacking/).first()).toBeVisible();
});

test("UI-14 合并：选来源、执行合并，出现合并完成的结果", async ({ openScenario }) => {
  const page = await openScenario("mg-panel");
  await page.getByRole("button", { name: "预览改动" }).click();
  await page.getByRole("button", { name: /^合并 5 个版本$/ }).click();
  await expect(page.getByText("已合并 5 个版本")).toBeVisible();
  await expect(page.getByText("CouponService.java").first()).toBeVisible();
});
