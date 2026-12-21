import { test, expect } from "./fixtures";

test("UI-01 提交成功：勾选文件、填说明、提交后出现成功状态且文件离开待提交列表", async ({ openScenario }) => {
  const page = await openScenario("commit");
  await page.getByRole("checkbox", { name: "全选可提交项" }).click(); // 先全部取消
  const row = page.locator(".cm-tr.file").filter({ hasText: "ClearingRuleService.java" });
  await row.getByRole("checkbox").click();
  await expect(row.getByRole("checkbox")).toHaveAttribute("aria-checked", "true");
  await page.locator("textarea.cm-ta").fill("修正清算规则的费率取整");
  await page.getByRole("button", { name: "提交 1 个文件" }).click();
  await expect(page.getByText(/已提交 r\d+/).first()).toBeVisible();
  await expect(page.locator(".cm-tr.file").filter({ hasText: "ClearingRuleService.java" })).toHaveCount(0);
});

test("UI-02 提交过期被拒：提示文件版本过旧并给出先更新的入口", async ({ openScenario }) => {
  const page = await openScenario("commit-out-of-date");
  await page.getByRole("button", { name: /^提交 \d+ 个文件$/ }).click();
  await expect(page.getByText("提交失败，文件版本过旧，请先更新再提交")).toBeVisible();
  await expect(page.getByRole("button", { name: "更新" }).first()).toBeVisible();
});
