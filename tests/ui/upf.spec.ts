import { test, expect } from "./fixtures";

test("UI-16 更新前冲突预告：一个文件以本地为准、另一个以服务器为准，更新后结果里保留了本地的那个", async ({ openScenario }) => {
  const page = await openScenario("upf-sheet");
  const row = (name: string) => page.locator(".upf-r").filter({ hasText: name });
  await row("SettlementFeeCalculator.java").getByRole("button", { name: "以本地为准" }).click();
  await row("application-prod.yml").getByRole("button", { name: "以服务器为准" }).click();
  await page.getByRole("button", { name: "更新到 r4829" }).click();
  await expect(page.getByText(/已更新到 r4829/).first()).toBeVisible();
  await expect(page.getByText(/以本地为准 1 个，以服务器为准 1 个/)).toBeVisible();
  await page.getByRole("button", { name: "查看结果" }).click();
  await expect(page.getByText("保留了你的整个文件").first()).toBeVisible();
  await expect(page.getByText("SettlementFeeCalculator.java").first()).toBeVisible();
});
