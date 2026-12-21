import { test, expect } from "./fixtures";

test("UI-03 更新：点更新后看到进度，结束后出现已更新的结果", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.getByRole("button", { name: "更新", exact: true }).click();
  await page.getByRole("button", { name: /^更新到 r\d+$/ }).click();
  await expect(page.getByText(/正在更新/).first()).toBeVisible();
  await expect(page.getByText(/已更新到 r\d+/).first()).toBeVisible();
  await expect(page.getByText(/正在更新/)).toHaveCount(0);
});

test("UI-04 还原并能找回：还原改动文件后它离开变更列表，时光机里有快照", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  const file = "RefundQuotaValidator.java";
  await expect(page.getByText(file).first()).toBeVisible();
  await page.getByText(file).first().click();
  await page.getByRole("button", { name: "还原", exact: true }).click();
  await page.getByRole("button", { name: "还原", exact: true }).last().click();
  await expect(page.getByText(file)).toHaveCount(0);
  await page.getByRole("button", { name: "在时光机里看" }).click();
  await expect(page.getByText(/还原 1 个文件/).first()).toBeVisible();
});
