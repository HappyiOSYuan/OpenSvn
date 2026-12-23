import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

const card = (page: Page, name: string) => page.locator(".wcs .wc-row:not(.rb-sec .wc-row)").filter({ has: page.locator(".wc-n", { hasText: name }) });
const menu = (page: Page) => page.locator(".ctx-menu");
const item = (page: Page, label: string) => menu(page).getByRole("menuitem", { name: label });
const row = (page: Page, name: string) => page.locator(`.hk-reg [data-hook="${name}"], .hk-reg [data-file="${name}"]`);
const openScript = async (page: Page, name: string) => {
  await row(page, name).click();
  await page.locator(".hk-ph").getByRole("button", { name: "编辑脚本" }).click();
};
const editor = (page: Page, name: string) => page.getByRole("textbox", { name: `${name} 脚本内容` });

const FIRST = "电商结算中心";
const SECOND = "会员积分服务";

test("UI-279 从列表移除：不问确认、说明文件没动、能撤销；移除当前的换到下一个", async ({ openScenario }) => {
  const page = await openScenario("ws");
  await card(page, FIRST).click({ button: "right" });
  await item(page, "从列表移除").click();
  await expect(page.getByText(`已从列表移除 ${FIRST}`)).toBeVisible();
  await expect(page.getByText("电脑上的文件没有动")).toBeVisible();
  await expect(card(page, FIRST)).toHaveCount(0);
  await expect(card(page, SECOND)).toHaveAttribute("aria-current", "true");
  await page.getByRole("button", { name: "撤销" }).click();
  await expect(card(page, FIRST)).toHaveAttribute("aria-current", "true");
});

test("UI-280 列表移空后到欢迎页，撤销能回来", async ({ openScenario }) => {
  const page = await openScenario("ws");
  const n = await page.locator(".wcs .wc-row:not(.rb-sec .wc-row)").count();
  for (let i = 0; i < n; i++) {
    await page.locator(".wcs .wc-row:not(.rb-sec .wc-row)").first().click({ button: "right" });
    await item(page, "从列表移除").click();
    await expect(page.locator(".wcs .wc-row:not(.rb-sec .wc-row)")).toHaveCount(n - i - 1);
  }
  await expect(page).toHaveURL(/#\/welcome/);
  await page.getByRole("button", { name: "撤销" }).click();
  await expect(page).toHaveURL(/#\/workspace/);
  await expect(page.locator(".wcs .wc-row:not(.rb-sec .wc-row)")).toHaveCount(1);
});

test("UI-281 移到废纸篓：列出未提交的改动，取消不动，确认后从列表消失", async ({ openScenario }) => {
  const page = await openScenario("ws");
  await card(page, FIRST).click({ button: "right" });
  await item(page, "移到废纸篓…").click();
  const dlg = page.getByRole("alertdialog", { name: `把 ${FIRST} 移到废纸篓？` });
  await expect(dlg.getByText(/未提交的改动 [1-9]\d* 项，未纳入版本控制的文件 [1-9]\d* 项/)).toBeVisible();
  await expect(dlg.getByText("这些改动没有提交，会一起移走")).toBeVisible();
  await expect(dlg.getByText("服务器上的仓库不受影响。")).toBeVisible();
  await page.setViewportSize({ width: 960, height: 600 });
  await expect(dlg.getByRole("button", { name: "移到废纸篓" })).toBeInViewport();
  await dlg.getByRole("button", { name: "取消" }).click();
  await expect(card(page, FIRST)).toHaveCount(1);
  await card(page, FIRST).click({ button: "right" });
  await item(page, "移到废纸篓…").click();
  await dlg.getByRole("button", { name: "移到废纸篓" }).click();
  await expect(card(page, FIRST)).toHaveCount(0);
  await expect(page.getByText(`已把 ${FIRST} 移到废纸篓`)).toBeVisible();
});

test("UI-282 移不走：列表不变，写明原因", async ({ openScenario }) => {
  const page = await openScenario("wc-trash-fail");
  await card(page, SECOND).click({ button: "right" });
  await item(page, "移到废纸篓…").click();
  const dlg = page.getByRole("alertdialog");
  await dlg.getByRole("button", { name: "移到废纸篓" }).click();
  await expect(dlg.getByRole("alert")).toContainText("废纸篓拒绝了这个文件夹");
  await dlg.getByRole("button", { name: "取消" }).click();
  await expect(card(page, SECOND)).toHaveCount(1);
});

test("UI-283 右键菜单：文件夹不在了只能从列表移除", async ({ openScenario }) => {
  const page = await openScenario("wc-trash-missing");
  await card(page, SECOND).click({ button: "right" });
  await expect(item(page, "移到废纸篓…")).toBeDisabled();
  await expect(item(page, "从列表移除")).toBeEnabled();
});

test("UI-284 右键不是当前的工作副本修改服务器地址：改的是它，当前的不变", async ({ openScenario }) => {
  const page = await openScenario("ws");
  await card(page, SECOND).click({ button: "right" });
  await item(page, "修改服务器地址…").click();
  const dlg = page.getByRole("dialog", { name: "修改服务器地址" });
  await expect(dlg.locator(".rl-old")).toContainText("member-points");
  await dlg.getByRole("textbox").fill("svn://repo.example.com/commerce/member-points/branches/release-3.9");
  await expect(dlg.locator(".mg-cmd")).toContainText("member-points");
  await dlg.getByRole("button", { name: /^改为新地址/ }).click();
  await expect(page.getByText("已改为新地址")).toBeVisible();
  await expect(card(page, FIRST)).toHaveAttribute("aria-current", "true");
});

test("UI-285 书签修改地址：撞上别的仓库不保存，说明只改书签", async ({ openScenario }) => {
  const page = await openScenario("rb-browse");
  await page.locator(".rb-sec").getByText("member-points", { exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "修改地址…" }).click();
  const dlg = page.getByRole("dialog", { name: "修改地址" });
  await expect(dlg.getByText("这里只改书签", { exact: false })).toBeVisible();
  await dlg.getByRole("textbox").fill("svn://repo.internal/other-repo");
  await dlg.getByRole("button", { name: "保存" }).click();
  await expect(dlg.getByText("这个地址上是另一个仓库", { exact: false })).toBeVisible();
  await dlg.getByRole("textbox").fill("svn://repo.example.com/commerce/member-points");
  await dlg.getByRole("button", { name: "保存" }).click();
  await expect(dlg).toHaveCount(0);
  await expect(page.getByText("已修改书签 member-points 的地址")).toBeVisible();
});

test("UI-286 start-commit 拒绝就写 start-commit，不写成 pre-commit", async ({ openScenario }) => {
  const page = await openScenario("ci-rej-start");
  const dlg = page.getByRole("alertdialog", { name: "服务器的提交检查拒绝了这次提交" });
  await expect(dlg.getByText("提交检查（start-commit 钩子）")).toBeVisible();
  await expect(dlg.getByText("服务器的 start-commit 钩子拒绝了提交", { exact: false })).toBeVisible();
  await expect(dlg).not.toContainText("pre-commit");
  await expect(dlg.getByRole("button", { name: "去修这个钩子" })).toHaveCount(0);
});

test("UI-287 脚本自己坏了：说明不是提交的问题，去修这个钩子，一次换掉全部示例", async ({ openScenario }) => {
  const page = await openScenario("ci-rej-fault");
  const dlg = page.getByRole("alertdialog", { name: "服务器的提交检查拒绝了这次提交" });
  await expect(dlg.getByText("这不是你的提交有问题", { exact: false }).first()).toContainText("commit-allower.pl");
  await expect(dlg.getByRole("button", { name: "去修这个钩子" })).toBeVisible();
  await page.setViewportSize({ width: 960, height: 600 });
  await expect(dlg.getByRole("button", { name: "去修这个钩子" })).toBeInViewport();
  await page.setViewportSize({ width: 1280, height: 800 });
  await dlg.getByRole("button", { name: "去修这个钩子" }).click();
  await expect(page).toHaveURL(/#\/server\/local\/repo\/team-docs/);
  await expect(editor(page, "start-commit")).toBeVisible();
  const bar = page.locator(".hk-sample");
  await expect(bar.locator(".hk-sample-r")).toHaveCount(6);
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  await bar.getByRole("button", { name: "换成能用的脚本" }).click();
  await expect(bar).toHaveCount(0);
  await expect(row(page, "start-commit").getByRole("switch")).toHaveAttribute("aria-checked", "true");
  await expect(editor(page, "start-commit")).toHaveValue(/exit 0/);
});

test("UI-288 启用原样示例要先确认", async ({ openScenario }) => {
  const page = await openScenario("srv-hook-sample");
  const sw = row(page, "start-commit").getByRole("switch");
  await page.locator('[data-sample="start-commit"]').getByRole("button", { name: "停用 start-commit" }).click();
  await expect(sw).toHaveAttribute("aria-checked", "false");
  await sw.click();
  const ask = page.getByRole("dialog", { name: "start-commit 还是原样的 SVN 示例" });
  await expect(ask).toContainText("启用后会拒绝所有提交");
  await ask.getByRole("button", { name: "取消" }).click();
  await expect(sw).toHaveAttribute("aria-checked", "false");
  await sw.click();
  await ask.getByRole("button", { name: "仍然启用" }).click();
  await expect(sw).toHaveAttribute("aria-checked", "true");
});

test("UI-289 新建钩子给放行的脚本；SVN 示例只能看", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "start-commit");
  await page.getByRole("button", { name: "参考 SVN 示例" }).click();
  await expect(editor(page, "start-commit.tmpl")).toHaveAttribute("readonly", "");
  await expect(page.getByRole("button", { name: /以此创建/ })).toHaveCount(0);
  await openScript(page, "start-commit");
  await page.locator(".hk-pane").getByRole("button", { name: "创建", exact: true }).click();
  await expect(editor(page, "start-commit")).toHaveValue(/直接放行[\s\S]*exit 0/);
  await page.locator(".hk-ph").getByRole("button", { name: "应用改动", exact: true }).click();
  await page.getByRole("dialog", { name: "保存 start-commit？" }).getByRole("button", { name: "确认保存" }).click();
  await expect(row(page, "start-commit").getByRole("switch")).toHaveAttribute("aria-checked", "true");
});

test("UI-290 把原样示例贴进新钩子保存，要先确认", async ({ openScenario }) => {
  const page = await openScenario("srv-hook");
  await openScript(page, "start-commit");
  await page.locator(".hk-pane").getByRole("button", { name: "创建", exact: true }).click();
  await editor(page, "start-commit").fill('#!/bin/sh\n# start-commit 示例（SVN 自带）\nREPOS="$1"\nexit 0\n');
  await page.locator(".hk-ph").getByRole("button", { name: "应用改动", exact: true }).click();
  const ask = page.getByRole("dialog", { name: "start-commit 还是原样的 SVN 示例" });
  await expect(ask).toBeVisible();
  await ask.getByRole("button", { name: "仍然启用" }).click();
  await expect(page.getByRole("dialog", { name: "保存 start-commit？" })).toBeVisible();
  await page.getByRole("dialog", { name: "保存 start-commit？" }).getByRole("button", { name: "取消" }).click();
  // Unsaved text keeps the window from closing, the harness's close included.
  await page.getByRole("button", { name: "放弃改动" }).click();
});
