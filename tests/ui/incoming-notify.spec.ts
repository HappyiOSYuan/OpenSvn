import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures";

// 演示数据跑的是真的通知规则（electron/notifyLogic.ts）；window.__nc 扮演服务器和系统通知。
type Opts = { count?: number; files?: string[]; own?: boolean };
const commit = (page: Page, wc: number, author = "陈思琪", message = "修正对账金额精度", opts: Opts = {}) =>
  page.evaluate(([w, a, m, o]) => window.__nc!.commit(w as number, a as string, m as string, o as Opts), [wc, author, message, opts] as const);
const poll = (page: Page) => page.evaluate(() => window.__nc!.poll());
const sent = (page: Page) => page.evaluate(() => window.__nc!.sent.map((n) => [n.title, n.body]));
const background = (page: Page) => page.evaluate(() => void (window.__nc!.foreground = false));
const cards = (page: Page) => page.locator(".nc-card");

async function enable(page: Page, patch: object = {}) {
  await page.evaluate((p) => window.opensvn!.notify!.setPrefs({ enabled: true, ...p }), patch);
}

test("UI-160 默认关闭：不查服务器、不提醒；首次开启不补旧提交；前台轻提示只出一次", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await commit(page, 0);
  await poll(page);
  expect(await page.evaluate(() => window.__nc!.asked)).toBe(0);
  await enable(page);
  await poll(page);
  await expect(cards(page)).toHaveCount(0);
  const rev = await commit(page, 0);
  await poll(page);
  await expect(cards(page)).toHaveCount(1);
  await expect(cards(page)).toContainText("电商结算中心");
  await expect(cards(page)).toContainText("1 个新提交");
  await expect(cards(page)).toContainText(`r${rev}`);
  await cards(page).getByRole("button", { name: "忽略提醒" }).click();
  await poll(page);
  await expect(cards(page)).toHaveCount(0);
});

test("UI-161 自己的提交不提醒：账号名和本应用提交的版本号", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await enable(page);
  await commit(page, 0, "林致远");
  await commit(page, 0, "别名", "本应用提交的", { own: true });
  await poll(page);
  await expect(cards(page)).toHaveCount(0);
  await commit(page, 0, "周明浩");
  await poll(page);
  await expect(cards(page)).toContainText("1 个新提交");
});

test("UI-162 同一仓库 137 个合并为一张；空说明显示无提交说明；后台发一条系统通知", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await enable(page);
  await commit(page, 0, "周明浩", "", { count: 137 });
  await poll(page);
  await expect(cards(page)).toHaveCount(1);
  await expect(cards(page)).toContainText("137 个新提交");
  await expect(cards(page)).toContainText("无提交说明");
  await expect(cards(page)).toContainText("显示最新一条");
  await background(page);
  await commit(page, 1, "赵文静", "", { count: 2 });
  await poll(page);
  const notes = await sent(page);
  expect(notes).toHaveLength(1);
  expect(notes[0][0]).toBe("会员积分服务 有 2 个新提交");
  expect(notes[0][1]).toMatch(/^最新由 赵文静 提交 r\d+（无提交说明）$/);
});

test("UI-163 只提醒改到我也改过的文件", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await enable(page, { only_overlap: true });
  await commit(page, 0, "陈思琪", "无关", { files: ["no/such/file.txt"] });
  await poll(page);
  await expect(cards(page)).toHaveCount(0);
  const changed = await page.locator("[data-path]").first().getAttribute("data-path");
  const file = changed ?? "";
  await commit(page, 0, "陈思琪", "改到同一个文件", { files: [file] });
  await poll(page);
  await expect(cards(page).locator(".nc-overlap")).toContainText(`涉及你改过的 ${file.split("/").pop()}`);
});

test("UI-164 5 个工作副本：主卡加汇总条，展开、全部忽略；系统通知前 3 个加一条汇总", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await enable(page);
  for (const i of [0, 1, 2, 3]) await commit(page, i);
  await poll(page);
  await expect(cards(page)).toHaveCount(1);
  await expect(page.locator(".nc-fold")).toContainText("另外 3 个工作副本，共 3 个新提交");
  await page.locator(".nc-fold").getByRole("button", { name: "展开" }).click();
  await expect(page.locator(".nc-fold-item")).toHaveCount(3);
  await page.locator(".nc-fold").getByRole("button", { name: "全部忽略" }).click();
  await expect(cards(page)).toHaveCount(0);
  await background(page);
  for (const i of [0, 1, 2, 3]) await commit(page, i);
  await poll(page);
  const notes = await sent(page);
  expect(notes).toHaveLength(4);
  expect(notes[3][0]).toBe("另有 1 个工作副本也有新提交");
});

test("UI-165 8 秒后收起，悬停时不收", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await enable(page);
  await page.clock.install();
  await commit(page, 0);
  await poll(page);
  await cards(page).hover();
  await page.clock.runFor(20_000);
  await expect(cards(page)).toHaveCount(1);
  await page.mouse.move(5, 400);
  await page.clock.runFor(9_000);
  await expect(cards(page)).toHaveCount(0);
});

test("UI-166 点系统通知：切到那个工作副本的历史页并定位最新一条", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await enable(page);
  await background(page);
  await commit(page, 1, "赵文静", "积分过期提醒");
  const rev = await commit(page, 1, "赵文静", "积分过期提醒补测试");
  await poll(page);
  await page.evaluate(() => window.__nc!.click(0));
  await expect(page).toHaveURL(/history/);
  await expect(page.locator(`.h2-lg.inc[data-rev="${rev}"]`)).toHaveClass(/sel/);
});

test("UI-167 设置：开关、勾选工作副本、测试通知", async ({ openScenario }) => {
  const page = await openScenario("settings");
  const sec = page.locator("#st-notify");
  await expect(sec.locator(".nt-list")).toHaveCount(0);
  await sec.getByRole("group", { name: "开启新提交通知" }).getByRole("button", { name: "开" }).click();
  await expect(sec).toContainText("已开启 4 / 4 个");
  await sec.getByRole("checkbox", { name: /会员积分服务/ }).click();
  await expect(sec).toContainText("已开启 3 / 4 个");
  await commit(page, 1);
  await poll(page);
  await expect(cards(page)).toHaveCount(0);
  await sec.getByRole("button", { name: "发送测试通知" }).click();
  expect((await sent(page))[0][1]).toBe("这是一条测试通知");
  await expect(sec.getByRole("button", { name: "打开系统设置" })).toBeVisible();
});

test("UI-168 侧栏右键开关：总开关关着时一起打开", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  const row = page.locator(".wc", { hasText: "会员积分服务" }).first();
  await row.click({ button: "right" });
  const item = page.getByRole("menuitemradio", { name: /新提交通知/ });
  await expect(item).toContainText("通知总开关未开启，点击将同时开启");
  await expect(item).toHaveAttribute("aria-checked", "false");
  await item.click();
  await expect(page.getByText("已开启「会员积分服务」的新提交通知")).toBeVisible();
  await row.click({ button: "right" });
  await expect(item).toHaveAttribute("aria-checked", "true");
  await item.click();
  await expect(page.getByText("已关闭「会员积分服务」的新提交通知")).toBeVisible();
});

/** 汇总条的字没有被省略号截掉；两位数的副本数、三位数的条数也放得下。 */
async function foldFits(page: Page) {
  const text = page.locator(".nc-fold-t");
  const cut = () => text.evaluate((el) => el.scrollWidth > el.clientWidth);
  expect(await cut()).toBe(false);
  await text.evaluate((el) => (el.textContent = "另外 88 个工作副本，共 888 个新提交"));
  expect(await cut()).toBe(false);
}

test("UI-170 历史页：服务器上的新提交不在「已在本地」里重复，标题版本号对", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  const rev = await commit(page, 0);
  await page.evaluate(() => (location.hash = "#/history"));
  await expect(page.locator(`.h2-lg.inc[data-rev="${rev}"]`)).toBeVisible();
  await expect(page.locator(`.h2-lg[data-rev="${rev}"]`)).toHaveCount(1);
  await expect(page.locator(".h2-inc-h2")).toHaveText("已在本地（r4821 及更早）");
  // 键盘从上面分区最后一条往下，到本地第一条。
  await page.locator(".h2-lg.inc").last().click();
  await page.keyboard.press("ArrowDown");
  await expect(page.locator('.h2-lg[data-rev="4821"]')).toHaveClass(/sel/);
  await page.keyboard.press("ArrowUp");
  await expect(page.locator(".h2-lg.inc").last()).toHaveClass(/sel/);
  // Shift 连选跨两个分区，不多不少。
  await page.locator(".h2-lg.inc").first().locator(".cbx").click();
  await page.locator('.h2-lg[data-rev="4821"] .cbx').click({ modifiers: ["Shift"] });
  const inc = await page.locator(".h2-lg.inc").count();
  await expect(page.locator(".h2-lg.picked")).toHaveCount(inc + 1);
});

test("UI-171 历史页第一页全是新提交：往下加载到本地版本", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await commit(page, 0, "陈思琪", "批量提交", { count: 130 });
  await page.evaluate(() => (location.hash = "#/history"));
  await expect(page.locator(".h2-lg.inc").first()).toBeVisible();
  await page.locator(".h2-lg.inc").first().hover();
  await expect(async () => {
    await page.mouse.wheel(0, -200);
    await page.mouse.wheel(0, 100_000);
    await expect(page.locator('.h2-lg[data-rev="4821"]')).toHaveCount(1, { timeout: 500 });
  }).toPass();
  await expect(page.locator(".h2-inc-h2")).toHaveText("已在本地（r4821 及更早）");
});

test("UI-169 960×600：轻提示和设置里的按钮都在窗口内", async ({ openScenario }) => {
  const page = await openScenario("workspace");
  await page.setViewportSize({ width: 960, height: 600 });
  await enable(page);
  for (const i of [0, 1, 2, 3]) await commit(page, i, "陈思琪", "很长的提交说明".repeat(30), { files: ["a.txt"] });
  await poll(page);
  await foldFits(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await poll(page);
  await page.locator(".nc-fold-t").evaluate((el) => (el.textContent = "另外 88 个工作副本，共 888 个新提交"));
  await foldFits(page);
  await page.setViewportSize({ width: 960, height: 600 });
  await page.locator(".nc-fold").getByRole("button", { name: "展开" }).click();
  for (const b of await page.locator(".nc-stack button").all()) {
    await b.scrollIntoViewIfNeeded();
    await expect(b).toBeInViewport({ ratio: 1 });
  }
});
