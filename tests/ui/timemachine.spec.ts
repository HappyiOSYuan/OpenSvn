import { test, expect } from "./fixtures";

test("UI-12 时光机恢复：选一个快照恢复后出现恢复完成的结果", async ({ openScenario }) => {
  const page = await openScenario("tm-preview");
  await page.getByRole("button", { name: /^恢复所选/ }).click();
  await expect(page.getByText("将恢复 3 个文件")).toBeVisible();
  await page.getByRole("button", { name: "恢复 3 个文件" }).click();
  await expect(page.getByText("已恢复 14:30 的 3 个文件")).toBeVisible();
  await expect(page.getByText("已恢复", { exact: true }).first()).toBeVisible();
});
