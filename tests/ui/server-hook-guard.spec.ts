// 合并检查在 pre-commit 停用时不能被表单悄悄删掉；读不出来的设置恢复前要说明。
import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

const row = (page: Page, name: string) => page.locator(`.hk-reg [data-hook="${name}"]`);
const head = (page: Page) => page.locator(".hk-ph");
const merge = (page: Page) => page.locator('[data-rule="merge"]');
const sent = (page: Page) => page.evaluate(() => (window as any).__hookSaves as { guard: { admins: string[]; protected: string[] } | null }[]);

const TEXT = {
  zh: { merge: "只允许管理员合并", install: "安装并自检", disable: "停用 pre-commit", off: "已停用", apply: "应用改动", applied: "已应用改动", uninstall: "卸载", ask: "卸载「只允许管理员合并」？", cancel: "取消", save: "保存配置", overview: "总览", restore: "恢复为表单管理", title: "恢复为表单管理？", go: "备份并恢复", guard: "合并检查的名单读不出来，恢复后需要重新设置。", dirs: "目录规则读不出来，恢复后变回默认。", lock: "锁定文件前的设置读不出来，恢复后变回默认。" },
  en: { merge: "Only administrators merge", install: "Install and self-test", disable: "Disable pre-commit", off: "Disabled", apply: "Apply changes", applied: "Changes applied", uninstall: "Uninstall", ask: 'Uninstall "Only administrators merge"?', cancel: "Cancel", save: "Save settings", overview: "Overview", restore: "Use the form again", title: "Go back to the form?", go: "Back up and restore", guard: "Could not read the lists of the merge check: set them up again after restoring.", dirs: "Could not read the folder rules: restoring puts the defaults back.", lock: "Could not read the settings of" },
} as const;

async function install(page: Page, x: (typeof TEXT)["zh" | "en"]) {
  await row(page, "pre-commit").click();
  await merge(page).getByRole("switch", { name: x.merge }).click();
  await page.getByRole("button", { name: x.install }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(merge(page).getByRole("switch", { name: x.merge })).toHaveAttribute("aria-checked", "true");
}

for (const [n, lang] of [["316", "zh"], ["317", "en"]] as const) {
  test(`UI-${n} 停用 pre-commit 后改规则再应用（${lang === "zh" ? "中文" : "英文"}）：合并检查原样带上`, async ({ openScenario }) => {
    const x = TEXT[lang];
    const page = await openScenario("srv-hooks-full", lang === "zh" ? {} : { lang });
    await install(page, x);
    await row(page, "pre-commit").getByRole("switch", { name: x.disable }).click();
    await expect(merge(page).locator(".hk-tag")).toHaveText(x.off);
    // Still installed: the switch asks to uninstall, never to install again over the lists.
    await expect(merge(page).getByRole("switch", { name: x.merge })).toHaveAttribute("aria-checked", "true");
    await merge(page).getByRole("switch", { name: x.merge }).click();
    await page.getByRole("dialog", { name: x.ask }).getByRole("button", { name: x.cancel }).click();
    await page.locator('[data-dir="r1"]').getByRole("switch").click();
    await head(page).getByRole("button", { name: x.apply, exact: true }).click();
    await expect.poll(async () => (await sent(page))?.length ?? 0).toBe(1);
    const guard = (await sent(page))[0].guard;
    expect(guard?.protected).toEqual(["/trunk"]);
    expect(guard?.admins.length).toBeGreaterThan(0);
  });

  test(`UI-${Number(n) + 2} 停用时总览仍列出合并检查（${lang === "zh" ? "中文" : "英文"}）`, async ({ openScenario }) => {
    const x = TEXT[lang];
    const page = await openScenario("srv-hooks-full", lang === "zh" ? {} : { lang });
    await install(page, x);
    await row(page, "pre-commit").getByRole("switch", { name: x.disable }).click();
    await page.locator(".hk-reg").getByText(x.overview, { exact: true }).click();
    await expect(page.locator(".hk-body").getByText(x.merge, { exact: true })).toBeVisible();
  });
}

test("UI-320 卸载合并检查后应用：不会把名单写回去", async ({ openScenario }) => {
  const x = TEXT.zh;
  const page = await openScenario("srv-hooks-full");
  await install(page, x);
  await merge(page).getByRole("switch", { name: x.merge }).click();
  await page.getByRole("dialog", { name: x.ask }).getByRole("button", { name: x.uninstall }).click();
  await expect(merge(page).getByRole("switch", { name: x.merge })).toHaveAttribute("aria-checked", "false");
  await page.locator('[data-dir="r1"]').getByRole("switch").click();
  await head(page).getByRole("button", { name: x.apply, exact: true }).click();
  await expect.poll(async () => (await sent(page))?.length ?? 0).toBe(1);
  expect((await sent(page))[0].guard).toBeNull();
});

for (const [n, lang] of [["321", "zh"], ["322", "en"]] as const) {
  test(`UI-${n} 设置读不出来（${lang === "zh" ? "中文" : "英文"}）：恢复前写明哪一项要重设或变回默认`, async ({ openScenario }) => {
    const x = TEXT[lang];
    const page = await openScenario("srv-hooks-unreadable", lang === "zh" ? {} : { lang });
    const dlg = page.getByRole("dialog", { name: x.title });
    await row(page, "pre-commit").click();
    await page.getByRole("button", { name: x.restore }).click();
    await expect(dlg).toContainText(x.guard);
    await expect(dlg).toContainText(x.dirs);
    await dlg.getByRole("button", { name: x.cancel }).click();
    expect(await sent(page)).toBeUndefined();
    await row(page, "pre-lock").click();
    await page.getByRole("button", { name: x.restore }).click();
    await expect(dlg).toContainText(x.lock);
    await expect(dlg).not.toContainText(x.guard);
    await dlg.getByRole("button", { name: x.go }).click();
    await expect(page.getByRole("button", { name: x.restore })).toHaveCount(0);
  });
}
