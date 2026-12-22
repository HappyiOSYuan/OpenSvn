import { test, expect } from "./fixtures";

test("UI-33 账号与权限：按目录不同的仓库展开子目录，右栏写出来源", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await page.locator(".c-roster").getByRole("button", { name: /lin\.zy/ }).click();
  const mixed = page.locator('[data-group="mixed"]');
  await expect(mixed.locator('[data-repo="team-docs"]')).toBeVisible();
  await mixed.getByRole("button", { name: "展开 team-docs 的子目录" }).click();
  await mixed.locator('[data-path="/trunk/finance"]').click();
  const src = page.locator(".insp-src");
  await expect(src).toContainText("[team-docs:/trunk/finance]");
  await expect(src).toContainText("lin.zy = r");
  await expect(src).toContainText("仅 team-docs 仓库生效");
});

test("UI-34 账号与权限：停用账号时列出 SASL 仓库，停用后标出状态，再恢复", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await page.locator(".c-roster").getByRole("button", { name: /lin\.zy/ }).click();
  await page.getByRole("button", { name: "停用账号" }).click();
  const dlg = page.getByRole("dialog", { name: "停用账号 lin.zy？" });
  await expect(dlg).toContainText("使用 SASL 登录，停用对它们无效");
  await expect(dlg).toContainText("kms-key-rotation");
  await dlg.getByRole("button", { name: "确认停用" }).click();
  const row = page.locator(".c-roster .pu", { hasText: "lin.zy" });
  await expect(row).toContainText("已停用");
  await expect(row.locator("b")).not.toHaveCSS("text-decoration-line", "line-through");
  await page.getByRole("button", { name: "恢复账号" }).click();
  await page.getByRole("dialog", { name: "恢复账号 lin.zy？" }).getByRole("button", { name: "确认恢复" }).click();
  await expect(row).not.toContainText("已停用");
});

test("UI-35 账号与权限：停用最后一个可写账号被拦，写出仓库名", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await page.getByRole("button", { name: "停用账号" }).click();
  await page.getByRole("button", { name: "确认停用" }).click();
  const note = page.getByRole("alert");
  await expect(note).toContainText("不能停用此账号");
  await expect(note).toContainText("settle-sandbox、enterprise-settlement-reconciliation-v2x");
  await expect(page.locator(".c-roster .pu", { hasText: "zhou.mh" })).not.toContainText("已停用");
});

test("UI-36 账号与权限：未使用权限文件的仓库单独一组，按 svnserve.conf 写实际情况", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  const group = page.locator('[data-group="conf"]');
  await expect(group).toContainText("未使用此权限文件");
  await expect(group.locator('[data-repo="customer-help-center"]')).toContainText("匿名可读，登录后只读");
  await group.locator('[data-repo="sandbox-mock-bank"]').click();
  await expect(page.locator(".insp-src")).toContainText("auth-access = write");
  await expect(page.getByRole("button", { name: "查看 sandbox-mock-bank 访问设置" })).toBeVisible();
});

test("UI-37 备注：账号备注用 Enter 保存、Esc 放弃；能按备注搜到账号", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await page.getByRole("button", { name: "编辑账号 zhou.mh 的备注" }).click();
  const input = page.getByRole("textbox", { name: "账号 zhou.mh 的备注" });
  await input.fill("值班手机 8021");
  await input.press("Enter");
  await expect(page.locator(".c-inspector .note-inline-btn")).toContainText("值班手机 8021");
  await page.getByRole("button", { name: "编辑账号 zhou.mh 的备注" }).click();
  await input.fill("不要这句");
  await input.press("Escape");
  await expect(page.locator(".c-inspector .note-inline-btn")).toContainText("值班手机 8021");
  await page.getByRole("textbox", { name: "搜索账号、组或备注" }).fill("8021");
  await expect(page.locator(".c-roster .pu")).toHaveCount(1);
});

test("UI-38 账号与权限：跳到权限表时带上仓库和账号；停用账号在那里也看得出", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await page.locator(".c-roster").getByRole("button", { name: /xu\.jn/ }).click();
  await page.locator('[data-repo="team-docs"]').click();
  await page.getByRole("button", { name: "跳到 team-docs 权限表" }).click();
  await expect(page.locator(".ppl .pu.cur")).toContainText("xu.jn");
  await expect(page.locator(".ppl .pu", { hasText: "wang.lei" })).toContainText("已停用");
});
