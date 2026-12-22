import type { Page } from "@playwright/test";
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

// login-repo: repo_info / repo_log / repo_props / repo_list each want the login and answer at 100 / 300 / 1500 / 200 ms.
const LATE_MS = 2000;

async function openRepoLogin(openScenario: (name: string) => Promise<Page>) {
  const page = await openScenario("login-repo");
  const dialog = page.getByRole("dialog", { name: "需要登录" });
  await expect(dialog).toBeVisible();
  return {
    page,
    dialog,
    user: dialog.locator("#auth-user"),
    pwd: dialog.locator("#auth-pass"),
    submit: dialog.getByRole("button", { name: "登录", exact: true }),
  };
}

async function expectRepoLoaded(page: Page) {
  await expect(page.locator('.rb-r[title="trunk/src"]')).toBeVisible();
  await expect(page.getByText("svn:ignore")).toBeVisible();
  await page.getByRole("button", { name: "历史", exact: true }).last().click();
  await expect(page.getByText("生产环境结算批量从 500 调到 800").first()).toBeVisible();
}

test("UI-19 并发请求只弹一次登录框，晚到的请求不清掉输入", async ({ openScenario }) => {
  const { page, dialog, user, pwd, submit } = await openRepoLogin(openScenario);
  await user.fill("linzhiyuan");
  await pwd.fill("demo-password");
  await page.waitForTimeout(LATE_MS);
  await expect(user).toHaveValue("linzhiyuan");
  await expect(pwd).toHaveValue("demo-password");
  await submit.click();
  await expect(dialog).toHaveCount(0);
  await page.waitForTimeout(LATE_MS);
  await expect(dialog).toHaveCount(0);
  await expectRepoLoaded(page);
});

test("UI-20 并发请求用了同一个错密码：只重弹一次", async ({ openScenario }) => {
  const { page, dialog, user, pwd, submit } = await openRepoLogin(openScenario);
  await user.fill("linzhiyuan");
  await pwd.fill("wrong-password");
  await page.waitForTimeout(LATE_MS);
  await submit.click();
  await expect(dialog.getByText("用户名或密码错误")).toBeVisible();
  await expect(user).toHaveValue("linzhiyuan");
  await expect(pwd).toHaveValue("");
  await pwd.fill("demo-password");
  await page.waitForTimeout(LATE_MS);
  await expect(pwd).toHaveValue("demo-password");
  await submit.click();
  await page.waitForTimeout(LATE_MS);
  await expect(dialog).toHaveCount(0);
  await expectRepoLoaded(page);
});

test("UI-21 取消登录后不再弹出，之后的新操作可以再弹", async ({ openScenario }) => {
  const { page, dialog } = await openRepoLogin(openScenario);
  await dialog.getByRole("button", { name: "取消" }).click();
  await page.waitForTimeout(LATE_MS);
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("没能读取这个目录")).toBeVisible();
  const inspector = page.getByRole("region", { name: "检查栏" });
  await expect(inspector.getByText("没能读取", { exact: true })).toBeVisible();
  await expect(inspector.getByText("0 个目录")).toHaveCount(0);
  await page.getByRole("button", { name: "重试" }).first().click();
  await expect(dialog).toBeVisible();
});
