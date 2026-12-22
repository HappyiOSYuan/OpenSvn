import { test, expect } from "./fixtures";

const row = (page: import("@playwright/test").Page, repo: string) => page.locator(`.vf-tbl tr[data-repo="${repo}"]`);

test("UI-39 仓库检查：开始检查，看到进度，完成后显示完好", async ({ openScenario }) => {
  const page = await openScenario("srv-verify");
  await row(page, "settle-sandbox").getByRole("button", { name: "开始检查" }).click();
  await expect(row(page, "settle-sandbox")).toContainText("正在检查");
  await expect(row(page, "settle-sandbox")).toContainText(/完好（r0 至 r\d+）/);
});

test("UI-40 仓库检查：多个版本出错时写清楚，展开看原文", async ({ openScenario }) => {
  const page = await openScenario("srv-verify");
  const bad = row(page, "web-portal");
  await expect(bad).toContainText("发现问题（r3918、r3920、r3921 等 5 个版本出错）");
  await bad.getByRole("button", { name: /发现问题/ }).click();
  await expect(page.locator(".verify-err-box")).toContainText("checksum mismatch");
  await expect(page.locator(".verify-err-box")).toContainText("r4001");
});

test("UI-41 仓库检查：离开页面后状态舱还在，取消后不算失败", async ({ openScenario }) => {
  const page = await openScenario("srv-verify-slow");
  await row(page, "settle-sandbox").getByRole("button", { name: "开始检查" }).click();
  await expect(row(page, "settle-sandbox")).toContainText("正在检查");
  const pod = page.locator(".pod");
  await expect(pod.getByText("正在检查 settle-sandbox")).toHaveCount(0);
  await page.getByRole("button", { name: "账号与权限" }).click();
  await expect(pod).toContainText("正在检查 settle-sandbox");
  await expect(pod).toContainText(/r\d+ \/ r\d+/);
  await pod.getByRole("button", { name: "查看" }).click();
  await expect(row(page, "settle-sandbox")).toContainText("正在检查");
  await row(page, "settle-sandbox").getByRole("button", { name: "取消" }).click();
  await expect(row(page, "settle-sandbox")).toContainText("从没检查过");
  await expect(pod).toContainText("已取消检查 settle-sandbox");
  await expect(page.getByText("没能检查")).toHaveCount(0);
});

test("UI-42 仓库检查：切换节点再回来，进行中的检查状态还对", async ({ openScenario }) => {
  const page = await openScenario("srv-verify-slow");
  await row(page, "settle-sandbox").getByRole("button", { name: "开始检查" }).click();
  await page.getByRole("button", { name: /运营内网/ }).click();
  await expect(page.locator(".pod")).toContainText("正在检查 settle-sandbox");
  await page.getByRole("button", { name: /这台电脑/ }).click();
  await page.getByRole("button", { name: "仓库检查（正在检查）" }).click();
  await expect(row(page, "settle-sandbox")).toContainText("正在检查");
});

test("UI-43 检查未校验仓库：逐个排队，可以停止排队", async ({ openScenario }) => {
  const page = await openScenario("srv-verify-slow");
  await page.getByRole("button", { name: "检查未校验仓库" }).click();
  await expect(page.locator(".vf-tbl tr.run")).toHaveCount(1);
  await expect(page.locator(".vf-tbl").getByText("排队中").first()).toBeVisible();
  await page.getByRole("button", { name: /停止排队/ }).click();
  await expect(page.locator(".vf-tbl").getByText("排队中")).toHaveCount(0);
  await expect(page.locator(".vf-tbl tr.run")).toHaveCount(1);
});

test("UI-44 同一仓库和它的备份一次只能查一个；概况页能保存仓库备注", async ({ openScenario }) => {
  const page = await openScenario("srv-verify-slow");
  await row(page, "team-docs").getByRole("button", { name: "概况" }).click();
  await page.getByRole("button", { name: "编辑仓库 team-docs 的备注" }).click();
  const input = page.getByRole("textbox", { name: "仓库 team-docs 的备注" });
  await input.fill("文档仓库");
  await input.press("Enter");
  await expect(page.getByRole("button", { name: "编辑仓库 team-docs 的备注" })).toContainText("文档仓库");
  await page.getByRole("button", { name: "备份", exact: true }).click();
  await page.getByRole("button", { name: "检查备份" }).first().click();
  await expect(page.locator(".tbl tr.run")).toHaveCount(1);
  await expect(page.getByRole("button", { name: "检查备份" }).first()).toBeDisabled();
  await page.getByRole("button", { name: "概况", exact: true }).click();
  await expect(page.getByRole("button", { name: "重新检查" })).toBeDisabled();
  await expect(page.locator(".vc")).toContainText("一份备份正在检查");
  await expect(page.locator(".pod")).toContainText("正在检查 team-docs 的备份");
});

test("UI-45 仓库检查：结果没能保存时说出来", async ({ openScenario }) => {
  const page = await openScenario("srv-verify");
  await row(page, "customer-help-center").getByRole("button", { name: "开始检查" }).click();
  await expect(page.locator(".pod")).toContainText("结果没能保存");
  await expect(row(page, "customer-help-center")).toContainText("完好");
});
