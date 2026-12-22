import { test, expect } from "./fixtures";

test("UI-13 切换分支：在干净的工作副本上确认切换，显示已切换到目标分支", async ({ openScenario }) => {
  const page = await openScenario("sw-confirm-clean");
  await page.getByRole("button", { name: "切换到 coupon-stacking" }).click();
  await expect(page.getByText(/已切换到.*coupon-stacking/).first()).toBeVisible();
});

test("UI-14 合并：选来源、执行合并，出现合并完成的结果", async ({ openScenario }) => {
  const page = await openScenario("mg-panel");
  await page.locator(".seg").getByRole("button", { name: "全部未合并的" }).click();
  await page.getByRole("button", { name: "预览改动" }).click();
  await page.getByRole("button", { name: /^合并 5 个版本$/ }).click();
  await expect(page.getByText("已合并 5 个版本")).toBeVisible();
  await expect(page.getByText("CouponService.java").first()).toBeVisible();
});

test("UI-78 合并：「只挑几个」在左并默认选中，只勾最新一个；切到「全部未合并的」后列表正确", async ({ openScenario }) => {
  const page = await openScenario("mg-panel");
  const list = page.getByLabel("可以合并的版本");
  const seg = page.locator(".seg").filter({ hasText: "只挑几个" }).getByRole("button");
  await expect(seg).toHaveText(["只挑几个", "全部未合并的"]);
  const [pick, all] = [seg.nth(0), seg.nth(1)];
  await expect(pick).toHaveAttribute("aria-pressed", "true");
  await expect(all).toHaveAttribute("aria-pressed", "false");
  await expect(list.getByRole("checkbox")).toHaveCount(5);
  await expect(list.getByRole("checkbox", { checked: true })).toHaveCount(1);
  await expect(page.getByText("已选 1 / 5")).toBeVisible();

  await all.click();
  await expect(all).toHaveAttribute("aria-pressed", "true");
  await expect(list.getByRole("checkbox")).toHaveCount(0);
  await expect(page.getByText("5 个版本", { exact: true })).toBeVisible();

  // 直接点合并：只合并勾选的那 1 个。
  await pick.click();
  await page.getByRole("button", { name: /^合并 1 个版本$/ }).click();
  await expect(page.getByText("已合并 1 个版本")).toBeVisible();
});
