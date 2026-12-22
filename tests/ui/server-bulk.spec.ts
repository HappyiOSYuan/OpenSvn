import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

const dlgOf = (page: Page) => page.getByRole("dialog", { name: "批量导入用户" });
const copyDlg = (page: Page) => page.getByRole("dialog", { name: "将 team-docs 的权限复制到其他仓库" });

async function openImport(page: Page) {
  await page.getByRole("button", { name: "批量导入…" }).click();
  return dlgOf(page);
}
async function checkList(page: Page, text: string) {
  const dlg = await openImport(page);
  await dlg.getByRole("textbox", { name: "名单内容" }).fill(text);
  await dlg.getByRole("button", { name: "下一步：逐行核对" }).click();
  return dlg;
}
/** What the page hands to the save dialog, and the answers it gives the main process about closing. */
async function spy(page: Page) {
  await page.evaluate(() => {
    const w = window as any;
    w.__saved = null;
    w.__answers = [];
    w.opensvn.saveTextFile = async (o: unknown) => ((w.__saved = o), "/tmp/x");
    w.opensvn.closeAnswer = (p: boolean) => w.__answers.push(p);
  });
}
const tryQuit = (page: Page) => page.evaluate(() => !window.dispatchEvent(new Event("beforeunload", { cancelable: true })));
/** Passwords neither copied nor saved keep the window open (by design): drop them before the test ends. */
async function discard(page: Page) {
  await page.keyboard.press("Escape");
  await dlgOf(page).getByRole("button", { name: "确认不保存直接关闭" }).click();
  await expect(dlgOf(page)).toBeHidden();
}
const LIST = "用户名\t密码\t组\t备注\t工号\nli.an\t\tdev ops-new\t清算研发\t001\nzhang.bo\tInit#2028Hm4v\tqa-new\t商户端\t002\nzhang wei\t\tdev\t\t003";

test("UI-95 批量导入：粘贴、核对、跳过无效行、导入、密码清单", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  const dlg = await checkList(page, LIST);
  await expect(dlg).toContainText("将新建 2 个组");
  await expect(dlg).toContainText("这些列没有用上：工号");
  await expect(dlg).toContainText("kms-key-rotation");
  await expect(dlg).not.toContainText("Init#2028Hm4v");
  const go = dlg.getByRole("button", { name: "导入 2 位新账号" });
  await expect(go).toBeDisabled();
  await dlg.getByRole("checkbox", { name: /跳过这 1 行无效数据/ }).check();
  await go.click();
  await expect(dlg).toContainText("只显示这一次");
  await expect(dlg.locator("td.secret")).toHaveCount(2);
  await expect(dlg.locator("td.secret").nth(1)).toHaveText("Init#2028Hm4v");
  await expect(dlg).toContainText("忽略重复和无效 1 行");
  await expect(page.locator(".c-roster .pu", { hasText: "li.an" })).toHaveCount(1);
  await discard(page);
});

test("UI-96 批量导入：密码没复制没保存时，Esc、点遮罩、退出都要再确认", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await spy(page);
  const dlg = await checkList(page, "用户名\nli.an");
  await dlg.getByRole("button", { name: "导入 1 位新账号" }).click();
  await expect(dlg.locator("td.secret")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(dlg).toContainText("确定要直接关闭吗");
  await page.keyboard.press("Escape");
  await expect(dlg).toBeVisible();
  await dlg.getByRole("button", { name: "继续查看密码" }).click();
  await page.mouse.click(8, 300);
  await expect(dlg).toContainText("确定要直接关闭吗");
  await dlg.getByRole("button", { name: "继续查看密码" }).click();
  expect(await tryQuit(page)).toBe(true);
  await dlg.getByRole("button", { name: "继续查看密码" }).click();
  expect(await page.evaluate(() => (window as any).__answers)).toEqual([false]);
  expect(await tryQuit(page)).toBe(true);
  await dlg.getByRole("button", { name: "确认不保存直接关闭" }).click();
  await expect(dlg).toBeHidden();
  expect(await page.evaluate(() => (window as any).__answers)).toEqual([false, true]);
  expect(await tryQuit(page)).toBe(false);
  // Nothing is left over in a new round.
  await openImport(page);
  await expect(dlg.getByRole("textbox", { name: "名单内容" })).toHaveValue("");
});

test("UI-97 批量导入：已存在的账号只补组和备注", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  const dlg = await checkList(page, "用户名,组,备注\nlin.zy,ci extra,对账\nwang.lei,dev,");
  await expect(dlg.getByRole("button", { name: "导入 0 位新账号" })).toBeDisabled();
  await expect(dlg).toContainText("没有可导入的内容");
  await expect(dlg).toContainText("已停用");
  await expect(dlg).not.toContainText("将新建");
  await dlg.getByRole("button", { name: "只补上组和备注（不改密码）" }).click();
  await expect(dlg).toContainText("将新建 1 个组");
  await expect(dlg).toContainText("补上 @ci、@extra、备注");
  await dlg.getByRole("button", { name: "新增 0 位并补充 1 位" }).click();
  await expect(dlg).toContainText("没有新建账号");
  await expect(dlg).toContainText("已补组和备注 1 位");
  await dlg.getByRole("button", { name: "完成" }).click();
  await expect(dlg).toBeHidden();
});

test("UI-98 批量导入：预览后文件被别人改过，重新核对后导入，已填内容不丢", async ({ openScenario }) => {
  const page = await openScenario("srv-people", { bulk: "changed" });
  const dlg = await checkList(page, "li.an\n中 文");
  await dlg.getByRole("checkbox", { name: /跳过这 1 行/ }).check();
  await dlg.getByRole("button", { name: "导入 1 位新账号" }).click();
  await expect(dlg).toContainText("被别人改过");
  await expect(dlg.getByRole("checkbox", { name: /跳过这 1 行/ })).toBeChecked();
  await dlg.getByRole("button", { name: "导入 1 位新账号" }).click();
  await expect(dlg.locator("td.secret")).toHaveCount(1);
  await discard(page);
});

test("UI-99 批量导入：没有无效行直接能导入；CSV 带 BOM、防公式，密码原样", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await spy(page);
  const dlg = await checkList(page, '用户名,密码,备注\nli.an,ab"c,=SUM(1)');
  await dlg.getByRole("button", { name: "导入 1 位新账号" }).click();
  await dlg.getByRole("button", { name: "保存为文件（CSV）…" }).click();
  await expect(dlg).toContainText("已复制或保存");
  const saved = await page.evaluate(() => (window as any).__saved);
  expect(saved.defaultName).toMatch(/\.csv$/);
  expect(saved.text.startsWith("\ufeff用户名,密码,")).toBe(true);
  expect(saved.text).toContain('li.an,"ab""c",名单自带,,\'=SUM(1)');
  await dlg.getByRole("button", { name: "完成" }).click();
  await expect(dlg).toBeHidden();
});

test("UI-100 批量导入：以 = 开头的密码改存 TXT，一字不改", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  await spy(page);
  const dlg = await checkList(page, "用户名\t密码\nli.an\t=1+1pw");
  await dlg.getByRole("button", { name: "导入 1 位新账号" }).click();
  await dlg.getByRole("button", { name: "保存为文件（TXT）…" }).click();
  const saved = await page.evaluate(() => (window as any).__saved);
  expect(saved.defaultName).toMatch(/\.txt$/);
  expect(saved.text).toContain("li.an\t=1+1pw\t");
});

test("UI-101 批量导入：读 GBK 的 CSV，不认 Excel 工作簿", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  const dlg = await openImport(page);
  await dlg.getByRole("button", { name: "选择 CSV / 文本文件" }).click();
  const input = dlg.locator('input[type="file"]');
  await input.setInputFiles({ name: "book.xlsx", mimeType: "application/octet-stream", buffer: Buffer.from("PK\u0003\u0004zzzz") });
  await expect(dlg).toContainText("这是 Excel 工作簿");
  // "用户名,备注\nli.an,测试" in GBK.
  const gbk = Buffer.from("d3c3bba7c3fb2cb1b8d7a20d0a6c692e616e2cb2e2cad4", "hex");
  await input.setInputFiles({ name: "new.csv", mimeType: "text/csv", buffer: gbk });
  await expect(dlg).toContainText("按 GBK 编码读取");
  await dlg.getByRole("button", { name: "下一步：逐行核对" }).click();
  await expect(dlg.locator(".wiz-tbl tbody")).toContainText("测试");
});

test("UI-102 批量导入：2000 行分批显示，超出上限时说清楚", async ({ openScenario }) => {
  const page = await openScenario("srv-people");
  const dlg = await openImport(page);
  const box = dlg.getByRole("textbox", { name: "名单内容" });
  const lines = (n: number) => Array.from({ length: n }, (_, i) => `u${i}`).join("\n");
  await box.fill(lines(2002));
  await expect(dlg.getByRole("alert")).toContainText("一次最多 2000 个用户");
  await expect(dlg.getByRole("button", { name: "下一步：逐行核对" })).toBeDisabled();
  await box.fill(lines(2000));
  await dlg.getByRole("button", { name: "下一步：逐行核对" }).click();
  await expect(dlg.locator(".wiz-tbl tbody tr")).toHaveCount(100);
  await dlg.getByRole("button", { name: /再显示一些/ }).click();
  await expect(dlg.locator(".wiz-tbl tbody tr")).toHaveCount(300);
  await dlg.getByRole("textbox", { name: "搜索名单" }).fill("u1999");
  await expect(dlg.locator(".wiz-tbl tbody tr")).toHaveCount(1);
  await expect(dlg.getByRole("textbox", { name: "搜索名单" })).toBeFocused();
});

async function openCopy(page: Page) {
  await page.getByRole("button", { name: "复制到其他仓库…" }).click();
  return copyDlg(page);
}

test("UI-103 复制权限：合并到两个仓库，逐条看变化和差异原文后保存", async ({ openScenario }) => {
  const page = await openScenario("srv-acl", { bulk: "rules" });
  const dlg = await openCopy(page);
  await expect(dlg.getByRole("button", { name: "先选目标仓库" })).toBeDisabled();
  await dlg.getByRole("checkbox", { name: /settle-sandbox/ }).check();
  await dlg.getByRole("checkbox", { name: /design-assets/ }).check();
  await expect(dlg.getByRole("radio", { name: /把来源规则加进去/ })).toBeChecked();
  await dlg.getByRole("button", { name: "以来源仓库为准" }).click();
  await dlg.getByRole("button", { name: "下一步：核对变化" }).click();
  await expect(dlg).toContainText("注释会丢掉");
  const first = dlg.locator('[data-repo="settle-sandbox"]');
  await expect(first).toContainText("修改 1");
  await expect(first).toContainText("这个仓库里没有这些目录：/trunk");
  await dlg.getByRole("button", { name: "authz 文件差异" }).click();
  await expect(dlg.locator(".wiz-diff")).toContainText("[design-assets:/trunk]");
  await dlg.getByRole("button", { name: "确认保存" }).click();
  await expect(dlg).toBeHidden();
  await expect(page.getByText("已把 team-docs 的权限复制到 2 个仓库")).toBeVisible();
});

test("UI-104 复制权限：来源没有规则时替换，要勾选确认清空", async ({ openScenario }) => {
  const page = await openScenario("srv-acl", { bulk: "norules" });
  const dlg = await openCopy(page);
  await dlg.getByRole("checkbox", { name: /settle-sandbox/ }).check();
  await dlg.getByRole("radio", { name: /完全换成来源的规则/ }).check();
  const next = dlg.getByRole("button", { name: "下一步：核对变化" });
  await expect(next).toBeDisabled();
  await dlg.getByRole("checkbox", { name: /我知道这会清空/ }).check();
  await next.click();
  await expect(dlg.locator('[data-repo="settle-sandbox"]')).toContainText("删除 1");
  await dlg.getByRole("button", { name: "确认保存" }).click();
  await expect(dlg).toBeHidden();
});

test("UI-105 复制权限：被拦后去掉那个仓库再保存", async ({ openScenario }) => {
  const page = await openScenario("srv-acl", { bulk: "locked" });
  const dlg = await openCopy(page);
  await dlg.getByRole("button", { name: "全选可用" }).click();
  await dlg.getByRole("button", { name: "下一步：核对变化" }).click();
  await expect(dlg).toContainText("没有任何账号能写入");
  await expect(dlg.getByRole("button", { name: "确认保存" })).toBeDisabled();
  await dlg.getByRole("button", { name: "去掉这 1 个再看" }).click();
  await expect(dlg.getByRole("button", { name: "确认保存" })).toBeEnabled();
  await dlg.getByRole("button", { name: "确认保存" }).click();
  await expect(dlg).toBeHidden();
});

test("UI-106 复制权限：没使用权限文件的仓库能选，但标明不会生效", async ({ openScenario }) => {
  const page = await openScenario("srv-acl", { bulk: "rules" });
  const dlg = await openCopy(page);
  await expect(dlg.locator(".pick", { hasText: "sandbox-mock-bank" })).toContainText("未使用此权限文件");
  await dlg.getByRole("button", { name: "全选可用" }).click();
  await expect(dlg.getByRole("checkbox", { name: /sandbox-mock-bank/ })).not.toBeChecked();
  await dlg.getByRole("button", { name: "清空" }).click();
  await dlg.getByRole("checkbox", { name: /sandbox-mock-bank/ }).check();
  await dlg.getByRole("button", { name: "下一步：核对变化" }).click();
  await expect(dlg.locator('[data-repo="sandbox-mock-bank"]')).toContainText("复制过去的规则不会生效");
});

test("UI-107 复制权限：预览后被别人改过，重新核对且选择不丢", async ({ openScenario }) => {
  const page = await openScenario("srv-acl", { bulk: "changed" });
  const dlg = await openCopy(page);
  await dlg.getByRole("checkbox", { name: /design-assets/ }).check();
  await dlg.getByRole("button", { name: "下一步：核对变化" }).click();
  await dlg.getByRole("button", { name: "确认保存" }).click();
  await expect(dlg).toContainText("被别人改过");
  await dlg.getByRole("button", { name: "上一步" }).click();
  await expect(dlg.getByRole("checkbox", { name: /design-assets/ })).toBeChecked();
});

test("UI-108 复制权限：权限表有没保存的改动时先处理", async ({ openScenario }) => {
  const page = await openScenario("srv-acl-dirty");
  const dlg = await openCopy(page);
  await dlg.getByRole("checkbox", { name: /design-assets/ }).check();
  await expect(dlg).toContainText("改动还没保存");
  await expect(dlg.getByRole("button", { name: "下一步：核对变化" })).toBeDisabled();
  await dlg.getByRole("button", { name: "放弃改动" }).click();
  await expect(dlg.getByRole("button", { name: "下一步：核对变化" })).toBeEnabled();
});
