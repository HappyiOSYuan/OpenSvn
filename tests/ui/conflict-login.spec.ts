import { test, expect } from "./fixtures";

test("UI-05 解决文本冲突：选一侧并保存后，该文件标为已解决、待解决数减一", async ({ openScenario }) => {
  const page = await openScenario("conflict-text");
  const rows = page.locator(".cf-row");
  await expect(page.getByText(/有冲突的文件\s*5/)).toBeVisible();
  await expect(rows.filter({ hasText: "OrderSettlementBatchReconciliationHandler" })).toHaveCount(1);
  await page.getByRole("button", { name: "用我的" }).click();
  await page.getByRole("button", { name: "保存并标记已解决" }).click();
  const done = rows.filter({ hasText: "OrderSettlementBatchReconciliationHandler" });
  await expect(done.getByText("已解决")).toBeVisible();
  await expect(page.getByText(/有冲突的文件\s*4/)).toBeVisible();
});

test("UI-06 登录：错密码有提示，正确密码后继续", async ({ openScenario }) => {
  const page = await openScenario("login");
  const pwd = page.locator("input[type=password]");
  await expect(pwd).toBeVisible();
  await pwd.fill("wrong-password");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(page.getByText("用户名或密码错误")).toBeVisible();
  await pwd.fill("demo-password");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(pwd).toHaveCount(0);
});

const SMOKE: [string, RegExp][] = [
  ["welcome", /把第一个仓库检出到这台电脑/],
  ["setup-checking", /检测 svn/],
  ["history", /历史/],
  ["settings", /svn 环境/],
];
for (const [name, text] of SMOKE) {
  test(`UI-07 冒烟：${name} 场景能打开，主要区域可见`, async ({ openScenario }) => {
    const page = await openScenario(name);
    await expect(page.getByText(text).first()).toBeVisible();
  });
}
