import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

// ?prompt=1：演示数据里这个版本还没弹过，设置在刷新后保留。
const PROMPT = (update: string) => ({ update, prompt: "1" });
const dialog = (page: Page) => page.locator(".upd-dlg");
const label = (page: Page) => page.locator("[data-au-row]");
const au = (page: Page, id: string) => page.evaluate((s) => window.__au!(s), id);
/** 比弹窗的 600ms 安静期长：过了这么久还没弹，就是不会弹。 */
const settle = (page: Page) => page.waitForTimeout(1200);

type Pod = { task(o: object): string; clear(id: string): void };
const pod = (page: Page, fn: "task" | "clear") =>
  page.evaluate((f) => {
    type Root = { __vue_app__: { config: { globalProperties: { $pinia: { _s: Map<string, unknown> } } } } };
    const p = (document.querySelector("#app") as unknown as Root).__vue_app__.config.globalProperties.$pinia._s.get("pod") as Pod;
    if (f === "task") p.task({ id: "t-busy", title: "正在合并", wcPath: null });
    else p.clear("t-busy");
  }, fn);

test("UI-150 新版本下载好才弹，只弹一次，刷新后也记得", async ({ openScenario }) => {
  const page = await openScenario("workspace", PROMPT("pan-dl"));
  await expect(label(page)).toBeVisible();
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
  await au(page, "pan-ready");
  await expect(dialog(page)).toContainText("已准备好更新");
  await expect(dialog(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
  await au(page, "pan-ready");
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
  await page.reload();
  await au(page, "pan-ready");
  await expect(label(page)).toBeVisible();
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
});

test("UI-151 稍后、点遮罩：弹窗关闭，侧栏标签还在，点它能再打开", async ({ openScenario }) => {
  const page = await openScenario("workspace", PROMPT("pan-ready"));
  await dialog(page).getByRole("button", { name: "稍后", exact: true }).click();
  await expect(dialog(page)).toHaveCount(0);
  await label(page).click();
  await expect(dialog(page).getByRole("button", { name: "更新并重启" })).toBeFocused();
  await page.mouse.click(8, 400);
  await expect(dialog(page)).toHaveCount(0);
  await expect(label(page)).toBeVisible();
});

test("UI-152 30 秒内敲过字或输入法组字中不弹；只是光标停在输入框不算", async ({ openScenario }) => {
  const page = await openScenario("commit", PROMPT("pan-dl"));
  // 时间由测试拨动，不真的等 30 秒。
  await page.clock.install();
  const box = page.locator("textarea").first();
  await box.click();
  await page.keyboard.type("fix");
  await au(page, "pan-ready");
  await page.clock.runFor(20_000);
  await expect(dialog(page)).toHaveCount(0);
  await box.dispatchEvent("compositionstart");
  await page.clock.runFor(20_000);
  await expect(dialog(page)).toHaveCount(0);
  await box.dispatchEvent("compositionend");
  await page.clock.runFor(29_000);
  await expect(dialog(page)).toHaveCount(0);
  await expect(box).toBeFocused();
  await page.clock.runFor(3_000);
  await expect(dialog(page)).toBeVisible();
});

test("UI-153 有任务在跑或有菜单打开时延后，结束后再弹", async ({ openScenario }) => {
  const page = await openScenario("workspace", PROMPT("pan-dl"));
  await pod(page, "task");
  await au(page, "pan-ready");
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
  await page.locator(".side .wc").first().click({ button: "right" });
  await pod(page, "clear");
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toBeVisible();
});

test("UI-154 跳过这个版本：不再弹，标签也收起", async ({ openScenario }) => {
  const page = await openScenario("workspace", { ...PROMPT("pan-avail") });
  await dialog(page).getByRole("button", { name: "跳过这个版本" }).click();
  await expect(dialog(page)).toHaveCount(0);
  await expect(label(page)).toHaveCount(0);
  await page.reload();
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
});

test("UI-155 设置里关掉弹窗提醒：有新版本只显示侧栏标签", async ({ openScenario }) => {
  const page = await openScenario("settings", PROMPT("set-idle"));
  await page.getByRole("group", { name: "发现新版本时弹出提醒" }).getByText("关", { exact: true }).click();
  await expect(page.getByText("不会主动弹出提醒窗口")).toBeVisible();
  await au(page, "pan-ready");
  await expect(label(page)).toBeVisible();
  await settle(page);
  await expect(dialog(page)).toHaveCount(0);
});

test("UI-156 960×600：各状态按钮和长发布说明都不被切掉", async ({ openScenario }) => {
  const page = await openScenario("workspace", PROMPT("pan-ready"));
  await page.setViewportSize({ width: 960, height: 600 });
  await expect(dialog(page)).toBeVisible();
  for (const state of ["pan-ready", "pan-dl", "fail-net", "fail-dmg"]) {
    await au(page, state);
    const card = (await dialog(page).boundingBox())!;
    expect(card.y).toBeGreaterThanOrEqual(0);
    expect(card.y + card.height).toBeLessThanOrEqual(600);
    for (const b of await dialog(page).locator(".upd-btns button").all()) {
      const r = (await b.boundingBox())!;
      expect(r.y + r.height).toBeLessThanOrEqual(card.y + card.height);
      expect(r.x + r.width).toBeLessThanOrEqual(card.x + card.width);
    }
  }
});

test("UI-157 右键菜单按窗口高度限制：放得下就全显示；放不下时可滚动且不关闭", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.setViewportSize({ width: 960, height: 600 });
  const row = page.locator(".side .wc").first();
  const menu = page.locator(".menu-pop.cm");
  const inside = async (height: number) => {
    const r = (await menu.boundingBox())!;
    expect(r.y).toBeGreaterThanOrEqual(0);
    expect(r.y + r.height).toBeLessThanOrEqual(height);
  };
  await row.click({ button: "right" });
  await inside(600);
  expect(await menu.evaluate((el) => el.scrollHeight - el.clientHeight)).toBe(0);
  await expect(menu.locator(".cm-more")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 960, height: 180 });
  // 窗口尺寸事件晚到会把刚打开的菜单关掉。
  await page.waitForTimeout(500);
  // 这么矮的窗口里侧栏行被挤住了，直接发右键事件。
  await row.dispatchEvent("contextmenu", { clientX: 30, clientY: 150 });
  await inside(180);
  await expect(menu.locator(".cm-more")).toBeVisible();
  await menu.evaluate((el) => (el.scrollTop = el.scrollHeight));
  await expect(menu.locator(".cm-more")).toHaveCount(0);
  await expect(menu).toBeVisible();
});

test("UI-158 960×600：改动列表的右键菜单不再限高 300px，末尾几项不用滚动", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.setViewportSize({ width: 960, height: 600 });
  await page.waitForTimeout(500);
  await page.getByRole("option", { name: /ClearingRuleService\.java/ }).click({ button: "right" });
  const menu = page.locator(".ws-menu");
  await expect(menu).toBeVisible();
  const m = await menu.evaluate((el: HTMLElement) => ({ top: el.offsetTop, h: el.offsetHeight, hidden: el.scrollHeight - el.clientHeight }));
  expect(m.h).toBeGreaterThan(300);
  expect(m.top).toBeGreaterThanOrEqual(0);
  expect(m.top + m.h).toBeLessThanOrEqual(600);
  await expect(menu.locator(".cm-more")).toHaveCount(m.hidden > 4 ? 1 : 0);
});
