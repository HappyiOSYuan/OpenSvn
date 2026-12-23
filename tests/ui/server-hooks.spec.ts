import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";
import { expectNoTruncation } from "./truncation";

const row = (page: Page, name: string) => page.locator(`.hk-reg [data-hook="${name}"], .hk-reg [data-file="${name}"]`);
const card = (page: Page, id: string) => page.locator(`[data-rule="${id}"]`);
const editor = (page: Page, name: string) => page.getByRole("textbox", { name: `${name} 脚本内容` });
const applyBtn = (page: Page) => page.locator(".hk-ph").getByRole("button", { name: "应用改动", exact: true });
const saveBtn = applyBtn;
/** A hook's row shows its form; the script is one click further. */
async function openScript(page: Page, name: string) {
  await row(page, name).click();
  await page.locator(".hk-ph").getByRole("button", { name: "编辑脚本" }).click();
}
async function confirmSave(page: Page, name: string) {
  await saveBtn(page).click();
  await page.getByRole("dialog", { name: `保存 ${name}？` }).getByRole("button", { name: "确认保存" }).click();
}

test("UI-50 停用和启用 pre-commit", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "pre-commit").getByRole("switch").click();
  await row(page, "pre-commit").click();
  await expect(page.getByText("现在所有提交都会直接放行，原有脚本也不执行", { exact: false })).toBeVisible();
  await expect(row(page, "pre-commit").getByRole("switch")).toHaveAttribute("aria-checked", "false");
  await page.getByRole("button", { name: "重新启用" }).click();
  await expect(row(page, "pre-commit").getByRole("switch")).toHaveAttribute("aria-checked", "true");
  await expect(page.getByText("（pre-commit）已停用", { exact: false })).toHaveCount(0);
});

test("UI-51 改脚本并保存", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "pre-lock");
  await editor(page, "pre-lock").fill("#!/bin/sh\necho ok\nexit 0\n");
  await confirmSave(page, "pre-lock");
  await expect(page.getByText("已保存 pre-lock")).toBeVisible();
  await expect(page.locator(".hk-ph .hk-dirty")).toHaveCount(0);
  await row(page, "sync-mirror.sh").click();
  await openScript(page, "pre-lock");
  await expect(editor(page, "pre-lock")).toHaveValue("#!/bin/sh\necho ok\nexit 0\n");
});

test("UI-52 语法错误拦下并停在出错行", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "pre-lock");
  await editor(page, "pre-lock").fill("#!/bin/sh\necho a\nfi\n");
  await expect(page.getByText("语法预检未通过")).toBeVisible();
  await expect(saveBtn(page)).toBeDisabled();
  await page.getByRole("button", { name: "跳到第 3 行" }).click();
  await expect(editor(page, "pre-lock")).toBeFocused();
  await expect(page.locator(".hk-ln-n.err")).toHaveText("3");
  // Unsaved text keeps the window from closing, the harness's close included.
  await page.getByRole("button", { name: "放弃改动" }).click();
});

test("UI-53 文件被别人改过：覆盖或重新载入", async ({ openScenario }) => {
  const page = await openScenario("srv-hook-conflict");
  await openScript(page, "pre-lock");
  await editor(page, "pre-lock").fill("#!/bin/sh\nexit 0\n");
  await confirmSave(page, "pre-lock");
  const dlg = page.getByRole("dialog", { name: "服务器上的 pre-lock 已被别人改过" });
  await expect(dlg).toBeVisible();
  await dlg.getByRole("button", { name: "覆盖" }).click();
  await expect(page.getByText("已保存 pre-lock")).toBeVisible();
  await expect(editor(page, "pre-lock")).toHaveValue("#!/bin/sh\nexit 0\n");
});

test("UI-54 有未保存改动时切换文件、页签、仓库、关闭窗口都被拦", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "pre-lock");
  await editor(page, "pre-lock").fill("#!/bin/sh\n# 改到一半\n");
  const dlg = page.getByRole("dialog", { name: "pre-lock 有未保存的改动" });
  const stay = () => dlg.getByRole("button", { name: "留在当前" }).click();

  await row(page, "sync-mirror.sh").click();
  await stay();
  await page.getByRole("button", { name: "概况", exact: true }).click();
  await stay();
  await page.locator(".side-body").getByText("settle-sandbox").click();
  await stay();
  await page.evaluate(() => window.close());
  await dlg.getByRole("button", { name: "继续编辑" }).click();
  await expect(editor(page, "pre-lock")).toHaveValue("#!/bin/sh\n# 改到一半\n");

  await row(page, "sync-mirror.sh").click();
  await dlg.getByRole("button", { name: "不保存并切换" }).click();
  await expect(editor(page, "sync-mirror.sh")).toBeVisible();
});

test("UI-55 600 行脚本：跳到末尾时行号对齐，窗口不跟着滚动", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "sync-mirror.sh").click();
  const ta = editor(page, "sync-mirror.sh");
  await ta.evaluate((el) => (el.scrollTop = el.scrollHeight));
  const offset = () =>
    page.evaluate(() => {
      const at = (s: string) => [...document.querySelectorAll(s)].pop()!.getBoundingClientRect().top;
      return Math.abs(at(".hk-ln-n") - at(".hk-ln"));
    });
  await expect.poll(offset).toBeLessThan(1);
  expect(await page.evaluate(() => [window.scrollY, document.querySelector(".hk-pane")!.scrollTop])).toEqual([0, 0]);
});

test("UI-56 提交拦截模板：开启、改拒绝文字、保存；全关等于卸载", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "pre-commit").click();
  await card(page, "require_message").getByRole("switch").click();
  await page.getByRole("textbox", { name: "必须写提交说明的拒绝文字" }).fill("请写清楚改了什么。");
  await applyBtn(page).click();
  await expect(page.getByText("已应用改动")).toBeVisible();
  await row(page, "post-lock").click();
  await row(page, "pre-commit").click();
  await card(page, "require_message").locator(".hk-spec-h").click();
  await expect(page.getByRole("textbox", { name: "必须写提交说明的拒绝文字" })).toHaveValue("请写清楚改了什么。");
  await card(page, "require_message").getByRole("switch").click();
  await page.getByRole("button", { name: "应用改动" }).click();
  await page.getByRole("dialog", { name: "卸载提交拦截规则？" }).getByRole("button", { name: "卸载" }).click();
  await expect(page.getByText("提交拦截规则已卸载")).toBeVisible();
});

test("UI-57 单号试一试；转为直接编辑脚本后表单停用，可以恢复", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "pre-commit").click();
  await card(page, "ticket").getByRole("switch").click();
  const t = card(page, "ticket");
  await expect(t.getByText("匹配通过")).toBeVisible();
  await t.getByRole("textbox", { name: "试测用的提交说明" }).fill("修一下");
  await expect(t.getByText("会被拒绝")).toBeVisible();
  await t.getByRole("button", { name: "转为直接编辑脚本" }).click();
  await page.getByRole("dialog", { name: "转为直接编辑脚本？" }).getByRole("button", { name: "应用并打开脚本" }).click();
  const name = "opensvn-commit-rules.sh";
  await editor(page, name).fill("#!/bin/sh\n# 手改\nexit 0\n");
  await confirmSave(page, name);
  await row(page, "pre-commit").click();
  await expect(page.getByText("脚本被手工改过，当前无法按表单解析")).toBeVisible();
  await expect(page.locator(".hk-ph").getByRole("button", { name: "已应用" })).toBeDisabled();
  await expect(card(page, "ticket").getByRole("switch")).toHaveCount(0);
  await page.getByRole("button", { name: "恢复为表单管理" }).click();
  await page.getByRole("dialog", { name: "恢复为表单管理？" }).getByRole("button", { name: "备份并恢复" }).click();
  await expect(card(page, "ticket").getByRole("switch")).toHaveAttribute("aria-checked", "true");
});

test("UI-58 合并检查：安装、自检、卸载仍可用", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "pre-commit").click();
  await card(page, "merge").locator(".hk-spec-h").click();
  await expect(page.getByText("什么时候用")).toBeVisible();
  await page.getByRole("button", { name: "安装钩子…" }).click();
  await page.getByRole("button", { name: "安装并自检" }).click();
  await expect(card(page, "merge").getByText("测试事务：普通账号把分支合并到 /trunk")).toBeVisible();
  await expect(row(page, "opensvn-merge-guard.sh")).toBeVisible();
  await page.getByRole("button", { name: "重新自检" }).click();
  await expect(page.getByText("自检通过", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "卸载", exact: true }).click();
  await page.getByRole("dialog", { name: "卸载「只允许管理员合并」？" }).getByRole("button", { name: "卸载" }).click();
  await expect(page.getByRole("button", { name: "安装钩子…" })).toBeVisible();
});

test("UI-59 旧版合并检查脚本：中文目录拦不住的提示和一键更新", async ({ openScenario }) => {
  const page = await openScenario("srv-hook-outdated");
  await row(page, "pre-commit").click();
  await expect(page.getByText("受保护目录含中文，旧脚本拦不住，请更新")).toBeVisible();
  await page.getByRole("button", { name: "更新脚本" }).click();
  await expect(page.getByText("受保护目录含中文，旧脚本拦不住，请更新")).toHaveCount(0);
  await expect(card(page, "merge").getByText("/发布版本", { exact: true })).toBeVisible();
});

test("UI-60 提交成功信息：开启、插入变量、两种客户端对照、保存", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "post-commit").click();
  await page.getByRole("switch", { name: "提交成功后显示自定义信息" }).click();
  const text = page.getByRole("textbox", { name: "提交成功提示文字" });
  await text.fill("已收到，仓库 ");
  await page.getByRole("button", { name: "{repo} 仓库名" }).click();
  await expect(text).toHaveValue("已收到，仓库 {repo}");
  await expect(page.locator('[data-preview="opensvn"]')).toContainText("已收到，仓库 team-docs");
  await expect(page.locator('[data-preview="other"]')).toContainText("exit code 86");
  await applyBtn(page).click();
  await expect(page.getByText("已应用改动")).toBeVisible();
});

test("UI-61 提交后显示服务器的提示（完成卡和状态舱）", async ({ openScenario }) => {
  const page = await openScenario("commit-server-message");
  await expect(page.locator(".xf-srv")).toContainText("来自服务器的提示");
  await expect(page.locator(".xf-srv")).toContainText("构建流水线已经开始");
  await expect(page.locator(".pod")).toContainText("构建流水线已经开始");
  await expect(page.locator(".pod").getByRole("button", { name: "复制提示" })).toBeVisible();
});

test("UI-62 post-commit 失败显示成警告，写明提交已经成功", async ({ openScenario }) => {
  const page = await openScenario("commit-post-warning");
  await expect(page.locator(".xf-srv.warn")).toContainText("提交已经成功，但提交后钩子报错了");
  await expect(page.locator(".xf-srv.warn")).toContainText("mail server down");
  await expect(page.locator(".pod")).toContainText("提交已经成功");
});

test("UI-63 新建标准钩子：给放行的脚本，保存后才写入", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "start-commit");
  await page.locator(".hk-pane").getByRole("button", { name: "创建", exact: true }).click();
  await expect(row(page, "start-commit")).toContainText("未创建");
  await confirmSave(page, "start-commit");
  await expect(row(page, "start-commit")).not.toContainText("未创建");
});

test("UI-64 从备份回滚", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "pre-lock");
  await page.getByRole("button", { name: "备份与回滚" }).click();
  const dlg = page.getByRole("dialog", { name: "回滚 pre-lock" });
  await dlg.getByRole("button", { name: "回滚到此版本" }).click();
  await expect(dlg).toHaveCount(0);
  await expect(editor(page, "pre-lock")).toHaveValue(/\*\.psd\)/);
});

test("UI-65 有未保存的钩子改动时不能重启更新", async ({ openScenario }) => {
  const page = await openScenario("srv-hook", { update: "pan-ready" });
  await openScript(page, "pre-lock");
  await editor(page, "pre-lock").fill("#!/bin/sh\n# 改到一半\n");
  await page.locator("[data-au-row]").click();
  const panel = page.getByRole("dialog", { name: /已准备好更新/ });
  await expect(panel).toContainText("钩子页有没保存的改动，现在重启会丢掉它们");
  await expect(panel.getByRole("button", { name: "更新并重启" })).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "放弃改动" }).click();
  await page.locator("[data-au-row]").click();
  await expect(panel).not.toContainText("钩子页有没保存的改动");
});

test("UI-272 不点应用直接转换脚本：写明会立即生效，返回设置后值还在、按钮是「已应用」", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await row(page, "pre-commit").click();
  const c = card(page, "require_message");
  await c.getByRole("switch").click();
  await c.getByRole("spinbutton").fill("12");
  await c.getByRole("textbox", { name: "必须写提交说明的拒绝文字" }).fill("说明写清楚一点");
  await c.getByRole("button", { name: "转为直接编辑脚本" }).click();
  const dlg = page.getByRole("dialog", { name: "转为直接编辑脚本？" });
  await expect(dlg).toContainText("你在表单里的改动会先应用到服务器，立即生效。");
  await dlg.getByRole("button", { name: "应用并打开脚本" }).click();
  await expect(editor(page, "opensvn-commit-rules.sh")).toBeVisible();
  await expect(page.getByText("正在使用的提交拦截脚本，改动后点「应用改动」生效")).toBeVisible();
  await page.getByRole("button", { name: "返回设置" }).click();
  const applied = page.locator(".hk-ph").getByRole("button", { name: "已应用" });
  await expect(applied).toBeDisabled();
  await expect(applied).toHaveAttribute("title", "表单里的内容已经应用到服务器");
  await c.locator(".hk-spec-h").click();
  await expect(c.getByRole("spinbutton")).toHaveValue("12");
  await expect(c.getByRole("textbox", { name: "必须写提交说明的拒绝文字" })).toHaveValue("说明写清楚一点");
  await c.getByRole("button", { name: "转为直接编辑脚本" }).click();
  await expect(dlg).not.toContainText("立即生效");
  await expect(dlg.getByRole("button", { name: "转换并打开" })).toBeVisible();
  await dlg.getByRole("button", { name: "取消" }).click();
  await c.getByRole("spinbutton").fill("13");
  await expect(page.locator(".hk-ph").getByRole("button", { name: "应用改动" })).toBeEnabled();
  // 改回原值：又是「已应用」（留着未保存的改动会让窗口拒绝关闭）。
  await c.getByRole("spinbutton").fill("12");
  await expect(applied).toBeDisabled();
});

test("UI-273 英文钩子页与规则脚本页头两个尺寸都不截断", async ({ openScenario }) => {
  const page = await openScenario("srv-hook", { lang: "en" });
  await row(page, "pre-commit").click();
  await card(page, "require_message").getByRole("switch").click();
  await card(page, "require_message").getByRole("button", { name: "Edit script directly" }).click();
  const sizes = [[1280, 800], [960, 600]] as const;
  const check = async () => {
    for (const [width, height] of sizes) {
      await page.setViewportSize({ width, height });
      await expectNoTruncation(page, ".hk-pane");
    }
  };
  await page.getByRole("dialog").getByRole("button", { name: "Apply and open script" }).click();
  await check();
  await page.getByRole("button", { name: "Back to settings" }).click();
  await expect(page.locator(".hk-ph").getByRole("button", { name: "Applied" })).toBeDisabled();
  await check();
});

test("UI-315 只有一个仓库时，中文概览不带 ## 后缀", async ({ openScenario }) => {
  const page = await openScenario("srv-local-one");
  await expect(page.locator(".svc-facts")).toContainText("1 个仓库");
  await expect(page.locator("body")).not.toContainText("##");
});
